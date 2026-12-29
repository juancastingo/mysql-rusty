use crate::db::{
    CellValue, ColumnInfo, DatabaseSchema, ForeignKeyInfo, IndexInfo, PendingCellEdit, QueryResult,
    TableSchema, ViewInfo,
};
use crate::dialect::Dialect;
use anyhow::{Context, Result, anyhow};
use rusqlite::{Connection, InterruptHandle, OpenFlags, types::ValueRef};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn open_sqlite_file(
    path: &Path,
    read_only: bool,
) -> Result<(Arc<Mutex<Connection>>, Arc<InterruptHandle>)> {
    let conn = if read_only {
        Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| {
            format!(
                "Failed to open SQLite database (read-only): {}",
                path.display()
            )
        })?
    } else {
        Connection::open(path)
            .with_context(|| format!("Failed to open SQLite database: {}", path.display()))?
    };
    conn.busy_timeout(Duration::from_secs(5))
        .context("Failed to set SQLite busy_timeout")?;
    if read_only {
        conn.execute_batch("PRAGMA query_only = ON;")
            .context("Failed to enable SQLite query_only pragma")?;
    } else {
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .context("Failed to enable SQLite foreign_keys pragma")?;
    }
    let interrupt = Arc::new(conn.get_interrupt_handle());
    Ok((Arc::new(Mutex::new(conn)), interrupt))
}

pub fn list_databases(conn: &Mutex<Connection>) -> Result<Vec<String>> {
    let guard = conn.lock().map_err(|_| anyhow!("SQLite mutex poisoned"))?;
    let mut stmt = guard.prepare("PRAGMA database_list")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut dbs = Vec::new();
    for r in rows {
        dbs.push(r?);
    }
    if dbs.is_empty() {
        dbs.push("main".to_string());
    }
    Ok(dbs)
}

pub fn introspect_database(conn: &Mutex<Connection>, database: &str) -> Result<DatabaseSchema> {
    let guard = conn.lock().map_err(|_| anyhow!("SQLite mutex poisoned"))?;
    let db_name = if database.trim().is_empty() {
        "main"
    } else {
        database.trim()
    };
    let q_db = Dialect::Sqlite.quote_ident(db_name);

    let mut tbl_stmt = guard.prepare(&format!(
        "SELECT name, sql FROM {q_db}.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name"
    ))?;
    let table_defs: Vec<(String, Option<String>)> = tbl_stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    // Pre-collect single PK columns per table so FK references with NULL `to` column resolve cleanly.
    let mut table_pk_map: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut columns_by_table: Vec<(String, Vec<ColumnInfo>)> = Vec::with_capacity(table_defs.len());

    for (tbl_name, tbl_sql) in &table_defs {
        let q_tbl = Dialect::Sqlite.quote_ident(tbl_name);
        let ddl_upper = tbl_sql.as_deref().unwrap_or("").to_ascii_uppercase();
        let has_autoincrement = ddl_upper.contains("AUTOINCREMENT");

        let mut columns = Vec::new();
        let mut col_stmt = guard.prepare(&format!("PRAGMA {q_db}.table_info({q_tbl})"))?;
        let col_rows = col_stmt.query_map([], |row| {
            let name: String = row.get(1)?;
            let data_type: String = row.get(2)?;
            let notnull: i64 = row.get(3)?;
            let default_value: Option<String> = row.get(4)?;
            let pk: i64 = row.get(5)?;
            Ok((name, data_type, notnull, default_value, pk))
        })?;
        for c in col_rows {
            let (name, data_type, notnull, default_value, pk) = c?;
            let effective_type = if data_type.is_empty() {
                "ANY".to_string()
            } else {
                data_type
            };
            let is_int_pk = pk == 1 && effective_type.eq_ignore_ascii_case("INTEGER");
            let extra = if is_int_pk && has_autoincrement {
                "auto_increment".to_string()
            } else if is_int_pk {
                "integer primary key".to_string()
            } else {
                String::new()
            };
            if pk == 1 {
                table_pk_map.insert(tbl_name.to_ascii_lowercase(), name.clone());
            }
            columns.push(ColumnInfo {
                name,
                data_type: effective_type,
                is_nullable: notnull == 0 && pk == 0,
                is_primary_key: pk > 0,
                default_value,
                extra,
            });
        }
        columns_by_table.push((tbl_name.clone(), columns));
    }

    let mut tables = Vec::with_capacity(columns_by_table.len());
    for (tbl_name, columns) in columns_by_table {
        let q_tbl = Dialect::Sqlite.quote_ident(&tbl_name);

        let mut foreign_keys = Vec::new();
        let mut fk_stmt = guard.prepare(&format!("PRAGMA {q_db}.foreign_key_list({q_tbl})"))?;
        let fk_rows = fk_stmt.query_map([], |row| {
            let id: i64 = row.get(0)?;
            let ref_table: String = row.get(2)?;
            let from_col: String = row.get(3)?;
            let to_col: Option<String> = row.get(4)?;
            let resolved_to = to_col.unwrap_or_else(|| {
                table_pk_map
                    .get(&ref_table.to_ascii_lowercase())
                    .cloned()
                    .unwrap_or_else(|| "id".to_string())
            });
            Ok(ForeignKeyInfo {
                constraint_name: format!("fk_{tbl_name}_{id}"),
                column_name: from_col,
                referenced_table: ref_table,
                referenced_column: resolved_to,
            })
        })?;
        for fk in fk_rows {
            foreign_keys.push(fk?);
        }

        let mut indexes = Vec::new();
        let mut idx_stmt = guard.prepare(&format!("PRAGMA {q_db}.index_list({q_tbl})"))?;
        let idx_list: Vec<(String, i64)> = idx_stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, i64>(2)?))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (idx_name, unique) in idx_list {
            let q_idx = Dialect::Sqlite.quote_ident(&idx_name);
            let mut info_stmt = guard.prepare(&format!("PRAGMA {q_db}.index_info({q_idx})"))?;
            let cols: Vec<String> = info_stmt
                .query_map([], |row| row.get::<_, Option<String>>(2))?
                .filter_map(|r| match r {
                    Ok(Some(col)) => Some(Ok(col)),
                    Ok(None) => None, // Expression index column
                    Err(e) => Some(Err(e)),
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            for col in cols {
                indexes.push(IndexInfo {
                    index_name: idx_name.clone(),
                    column_name: col,
                    non_unique: unique == 0,
                    index_type: "BTREE".to_string(),
                });
            }
        }

        // Read approximate row count from sqlite_stat1 if ANALYZE has been run.
        let approx_rows: u64 = guard
            .query_row(
                &format!(
                    "SELECT CAST(stat AS INTEGER) FROM {q_db}.sqlite_stat1 WHERE tbl = ?1 LIMIT 1"
                ),
                [&tbl_name],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;

        tables.push(TableSchema {
            name: tbl_name,
            table_type: "BASE TABLE".to_string(),
            engine: "SQLite".to_string(),
            approx_rows,
            columns,
            foreign_keys,
            indexes,
        });
    }

    let mut view_stmt = guard.prepare(&format!(
        "SELECT name, sql FROM {q_db}.sqlite_master WHERE type = 'view' ORDER BY name"
    ))?;
    let views: Vec<ViewInfo> = view_stmt
        .query_map([], |row| {
            Ok(ViewInfo {
                name: row.get(0)?,
                definition: row.get(1)?,
                definer: String::new(),
                is_updatable: "NO".to_string(),
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    Ok(DatabaseSchema {
        name: db_name.to_string(),
        tables,
        views,
        procedures: Vec::new(),
        functions: Vec::new(),
        triggers: Vec::new(),
        events: Vec::new(),
    })
}

fn value_ref_to_cell(v: ValueRef<'_>) -> CellValue {
    match v {
        ValueRef::Null => CellValue::Null,
        ValueRef::Integer(i) => CellValue::Integer(i),
        ValueRef::Real(f) => CellValue::Float(f),
        ValueRef::Text(b) => CellValue::Text(String::from_utf8_lossy(b).into_owned()),
        ValueRef::Blob(b) => CellValue::Bytes(b.to_vec()),
    }
}

pub fn execute_query(
    conn: &Mutex<Connection>,
    database: &str,
    sql: &str,
    schema: Option<&DatabaseSchema>,
    max_rows: Option<usize>,
) -> Result<QueryResult> {
    let start = Instant::now();
    let guard = conn.lock().map_err(|_| anyhow!("SQLite mutex poisoned"))?;
    let mut stmt = guard.prepare(sql)?;
    let col_count = stmt.column_count();

    if col_count > 0 {
        let columns: Vec<String> = (0..col_count)
            .map(|i| stmt.column_name(i).unwrap_or("").to_string())
            .collect();
        let mut rows_out = Vec::new();
        let mut truncated = false;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            if let Some(limit) = max_rows
                && rows_out.len() >= limit
            {
                truncated = true;
                break;
            }
            let mut cells = Vec::with_capacity(col_count);
            for i in 0..col_count {
                cells.push(value_ref_to_cell(row.get_ref(i)?));
            }
            rows_out.push(cells);
        }
        let duration_ms = start.elapsed().as_millis().max(1) as u64;
        let row_len = rows_out.len();
        let (editable_table, primary_key_column) =
            crate::db::detect_editable_table_and_pk(sql, &columns, schema);
        Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns,
            rows: rows_out,
            affected_rows: 0,
            last_insert_id: None,
            duration_ms,
            timing: None,
            editable_table,
            primary_key_column,
            truncated,
            status_message: format!("{row_len} rows returned in {duration_ms} ms"),
        })
    } else {
        let affected = stmt.execute([])? as u64;
        let last_id = guard.last_insert_rowid();
        let duration_ms = start.elapsed().as_millis().max(1) as u64;
        Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: Vec::new(),
            rows: Vec::new(),
            affected_rows: affected,
            last_insert_id: if last_id > 0 {
                Some(last_id as u64)
            } else {
                None
            },
            duration_ms,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            truncated: false,
            status_message: format!("{affected} rows affected in {duration_ms} ms"),
        })
    }
}

fn parse_sqlite_typed_value(raw: &str, col_type: Option<&str>) -> rusqlite::types::Value {
    if raw.eq_ignore_ascii_case("NULL") {
        return rusqlite::types::Value::Null;
    }
    let upper = col_type.unwrap_or("").to_ascii_uppercase();
    if upper.contains("INT")
        && let Ok(i) = raw.trim().parse::<i64>()
    {
        return rusqlite::types::Value::Integer(i);
    }
    if (upper.contains("REAL") || upper.contains("FLOA") || upper.contains("DOUB"))
        && let Ok(f) = raw.trim().parse::<f64>()
        && f.is_finite()
    {
        return rusqlite::types::Value::Real(f);
    }
    rusqlite::types::Value::Text(raw.to_string())
}

pub fn apply_cell_edits(
    conn: &Mutex<Connection>,
    table: &str,
    edits: &[PendingCellEdit],
) -> Result<u64> {
    let mut guard = conn.lock().map_err(|_| anyhow!("SQLite mutex poisoned"))?;
    let q_tbl = Dialect::Sqlite.quote_table_ref(table);
    let mut col_types = std::collections::HashMap::new();
    if let Ok(mut stmt) = guard.prepare(&format!("PRAGMA table_info({q_tbl})"))
        && let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(1)?.to_ascii_lowercase(),
                row.get::<_, String>(2)?,
            ))
        })
    {
        for r in rows.flatten() {
            col_types.insert(r.0, r.1);
        }
    }

    let tx = guard.transaction()?;
    let mut total = 0u64;
    for edit in edits {
        let q_col = Dialect::Sqlite.quote_ident(&edit.column_name);
        let q_pk = Dialect::Sqlite.quote_ident(&edit.pk_column);
        let sql = format!("UPDATE {q_tbl} SET {q_col} = ?1 WHERE {q_pk} = ?2");
        let new_val = parse_sqlite_typed_value(
            &edit.new_value,
            col_types
                .get(&edit.column_name.to_ascii_lowercase())
                .map(|s| s.as_str()),
        );
        let pk_val = parse_sqlite_typed_value(
            &edit.pk_value,
            col_types
                .get(&edit.pk_column.to_ascii_lowercase())
                .map(|s| s.as_str()),
        );
        let affected = tx.execute(&sql, rusqlite::params![new_val, pk_val])?;
        total += affected as u64;
    }
    tx.commit()?;
    Ok(total)
}

pub fn apply_row_deletes(
    conn: &Mutex<Connection>,
    table: &str,
    pk_col: &str,
    pk_values: &[CellValue],
) -> Result<u64> {
    if pk_values.is_empty() {
        return Ok(0);
    }
    let mut guard = conn.lock().map_err(|_| anyhow!("SQLite mutex poisoned"))?;
    let tx = guard.transaction()?;
    let q_tbl = Dialect::Sqlite.quote_table_ref(table);
    let q_pk = Dialect::Sqlite.quote_ident(pk_col);
    let sql = format!("DELETE FROM {q_tbl} WHERE {q_pk} = ?1");
    let mut total = 0u64;
    for pk_val in pk_values {
        let param = match pk_val {
            CellValue::Null => return Err(anyhow!("Cannot delete row with NULL primary key")),
            CellValue::Integer(i) => rusqlite::types::Value::Integer(*i),
            CellValue::Float(f) => rusqlite::types::Value::Real(*f),
            CellValue::Text(s) => rusqlite::types::Value::Text(s.clone()),
            CellValue::Bytes(b) => rusqlite::types::Value::Blob(b.clone()),
        };
        let affected = tx.execute(&sql, rusqlite::params![param])?;
        total += affected as u64;
    }
    tx.commit()?;
    Ok(total)
}

pub fn show_create(conn: &Mutex<Connection>, kind: &str, name: &str) -> Result<String> {
    let guard = conn.lock().map_err(|_| anyhow!("SQLite mutex poisoned"))?;
    let kind_lower = kind.to_ascii_lowercase();
    let sql: String = guard
        .query_row(
            "SELECT COALESCE(sql, '') FROM sqlite_master WHERE lower(type) = ?1 AND name = ?2",
            rusqlite::params![kind_lower, name],
            |row| row.get(0),
        )
        .with_context(|| format!("Object {kind} '{name}' not found in SQLite"))?;
    Ok(sql)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sqlite_introspection_types_and_roundtrip() {
        let raw = Connection::open_in_memory().unwrap();
        raw.execute_batch(
            "
            PRAGMA foreign_keys = ON;
            CREATE TABLE users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                score REAL
            );
            CREATE INDEX idx_users_name ON users(name);
            CREATE TABLE orders (
                id INTEGER PRIMARY KEY,
                user_id INTEGER NOT NULL REFERENCES users(id),
                payload BLOB
            );
            INSERT INTO users (name, score) VALUES ('Alice', 99.5);
            ",
        )
        .unwrap();
        let conn = Arc::new(Mutex::new(raw));

        let dbs = list_databases(&conn).unwrap();
        assert!(dbs.contains(&"main".to_string()));

        let schema = introspect_database(&conn, "main").unwrap();
        assert_eq!(schema.tables.len(), 2);
        let users = schema.tables.iter().find(|t| t.name == "users").unwrap();
        assert!(
            users
                .columns
                .iter()
                .any(|c| c.name == "id" && c.is_primary_key)
        );
        assert!(
            users
                .indexes
                .iter()
                .any(|i| i.index_name == "idx_users_name")
        );

        let orders = schema.tables.iter().find(|t| t.name == "orders").unwrap();
        assert_eq!(orders.foreign_keys.len(), 1);
        assert_eq!(orders.foreign_keys[0].referenced_table, "users");

        // Insert, select, update roundtrip
        let ins = execute_query(
            &conn,
            "main",
            "INSERT INTO orders (id, user_id, payload) VALUES (10, 1, X'DEADBEEF')",
            None,
            None,
        )
        .unwrap();
        assert_eq!(ins.affected_rows, 1);

        let sel = execute_query(
            &conn,
            "main",
            "SELECT id, name, score FROM users",
            None,
            Some(10),
        )
        .unwrap();
        assert_eq!(sel.rows.len(), 1);
        assert_eq!(sel.rows[0][0], CellValue::Integer(1));
        assert_eq!(sel.rows[0][1], CellValue::Text("Alice".to_string()));

        let updated = apply_cell_edits(
            &conn,
            "users",
            &[PendingCellEdit {
                row_idx: 0,
                col_idx: 1,
                column_name: "name".to_string(),
                pk_column: "id".to_string(),
                pk_value: "1".to_string(),
                new_value: "Alicia".to_string(),
            }],
        )
        .unwrap();
        assert_eq!(updated, 1);

        let ddl = show_create(&conn, "TABLE", "users").unwrap();
        assert!(ddl.contains("CREATE TABLE users"));
    }

    #[test]
    fn test_sqlite_introspection_handles_expression_index() {
        let raw = Connection::open_in_memory().unwrap();
        raw.execute_batch(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT);
             CREATE INDEX idx_users_lower_name ON users(lower(name));",
        )
        .unwrap();
        let conn = Arc::new(Mutex::new(raw));
        let schema = introspect_database(&conn, "main").unwrap();
        assert!(schema.tables.iter().any(|t| t.name == "users"));
    }
}
