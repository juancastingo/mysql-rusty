use crate::config::{ConnectionProfile, SslMode};
use crate::db::{
    CellValue, ColumnInfo, DatabaseSchema, ForeignKeyInfo, IndexInfo, PendingCellEdit, QueryResult,
    SshTunnelGuard, TableSchema, ViewInfo,
};
use crate::dialect::Dialect;
use anyhow::{Context, Result, anyhow};
use deadpool_postgres::{Manager, ManagerConfig, Pool, RecyclingMethod, Runtime};
use rustls::ClientConfig;
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio_postgres::{NoTls, SimpleQueryMessage};
use tokio_postgres_rustls::MakeRustlsConnect;

pub struct PgSessionState {
    pub host: String,
    pub tls_hostname: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub default_db: String,
    pub read_only: bool,
    pub ssl_mode: SslMode,
    pub accept_invalid_certs: bool,
    pub ssl_ca_path: String,
    pub ssl_client_cert_path: String,
    pub ssl_client_key_path: String,
    pub pools: tokio::sync::Mutex<HashMap<String, Pool>>,
    pub _ssh_guard: Option<Arc<Mutex<SshTunnelGuard>>>,
}

#[derive(Debug)]
struct NoCertVerifier;

impl ServerCertVerifier for NoCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Verifies the server certificate chain against the trusted CA store while skipping hostname matching (`SslMode::VerifyCa`).
#[derive(Debug)]
struct CaOnlyVerifier {
    inner: Arc<WebPkiServerVerifier>,
}

impl ServerCertVerifier for CaOnlyVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        match self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        ) {
            Ok(v) => Ok(v),
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::NotValidForName
                | rustls::CertificateError::NotValidForNameContext { .. },
            )) => Ok(ServerCertVerified::assertion()),
            Err(e) => Err(e),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

fn expand_tilde(path: &str) -> String {
    if let Some(stripped) = path.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(stripped).to_string_lossy().into_owned();
    }
    path.to_string()
}

fn build_rustls_connector(pg: &PgSessionState) -> Result<MakeRustlsConnect> {
    let accept_invalid = match pg.ssl_mode {
        SslMode::VerifyCa | SslMode::VerifyIdentity => false,
        _ => pg.accept_invalid_certs,
    };

    let cert_raw = pg.ssl_client_cert_path.trim();
    let key_raw = pg.ssl_client_key_path.trim();
    let client_auth: Option<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> =
        if !cert_raw.is_empty() || !key_raw.is_empty() {
            if cert_raw.is_empty() || key_raw.is_empty() {
                return Err(anyhow!(
                    "Both PostgreSQL client certificate and key paths must be provided"
                ));
            }
            let cert_path = PathBuf::from(expand_tilde(cert_raw));
            let key_path = PathBuf::from(expand_tilde(key_raw));
            let certs = CertificateDer::pem_file_iter(&cert_path)
                .with_context(|| format!("Failed to read client cert: {}", cert_path.display()))?
                .collect::<std::result::Result<Vec<_>, _>>()
                .with_context(|| format!("Invalid PEM in client cert: {}", cert_path.display()))?;
            let key = PrivateKeyDer::from_pem_file(&key_path)
                .with_context(|| format!("Failed to read client key: {}", key_path.display()))?;
            Some((certs, key))
        } else {
            None
        };

    let builder = if accept_invalid {
        ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoCertVerifier))
    } else {
        let mut root_store =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let ca_raw = pg.ssl_ca_path.trim();
        if !ca_raw.is_empty() {
            let ca_path = PathBuf::from(expand_tilde(ca_raw));
            let ca_certs = CertificateDer::pem_file_iter(&ca_path)
                .with_context(|| format!("Failed to read CA cert: {}", ca_path.display()))?
                .collect::<std::result::Result<Vec<_>, _>>()
                .with_context(|| format!("Invalid PEM in CA cert: {}", ca_path.display()))?;
            if ca_certs.is_empty() {
                return Err(anyhow!(
                    "CA certificate file contained no certificates: {}",
                    ca_path.display()
                ));
            }
            for cert in ca_certs {
                root_store.add(cert).context("Failed to add CA cert")?;
            }
        }
        if pg.ssl_mode == SslMode::VerifyCa {
            let webpki = WebPkiServerVerifier::builder(Arc::new(root_store))
                .build()
                .context("Failed to build WebPKI verifier")?;
            ClientConfig::builder()
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(CaOnlyVerifier { inner: webpki }))
        } else {
            ClientConfig::builder().with_root_certificates(root_store)
        }
    };

    let config = match client_auth {
        Some((certs, key)) => builder
            .with_client_auth_cert(certs, key)
            .context("Failed to configure PostgreSQL client TLS identity")?,
        None => builder.with_no_client_auth(),
    };
    Ok(MakeRustlsConnect::new(config))
}

fn is_pg_tls_unsupported_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("does not support ssl")
        || lower.contains("refused tls")
        || lower.contains("server does not support")
        || lower.contains("tls error")
}

impl PgSessionState {
    pub async fn pool_for_db(&self, database: &str) -> Result<Pool> {
        let db_name = if database.trim().is_empty() {
            if self.default_db.trim().is_empty() {
                "postgres"
            } else {
                self.default_db.trim()
            }
        } else {
            database.trim()
        };

        {
            let pools = self.pools.lock().await;
            if let Some(existing) = pools.get(db_name) {
                return Ok(existing.clone());
            }
        }

        let mut pg_cfg = tokio_postgres::Config::new();
        if self.host != self.tls_hostname
            && let Ok(ip) = self.host.parse::<IpAddr>()
        {
            // Keep original hostname for TLS SNI / cert verification while routing over tunnel IP.
            pg_cfg.host(&self.tls_hostname);
            pg_cfg.hostaddr(ip);
        } else {
            pg_cfg.host(&self.host);
        }
        pg_cfg.port(self.port);
        pg_cfg.user(&self.user);
        if !self.password.is_empty() {
            pg_cfg.password(&self.password);
        }
        pg_cfg.dbname(db_name);
        if self.read_only {
            pg_cfg.options("-c default_transaction_read_only=on");
        }

        let build_pool = |use_tls: bool| -> Result<Pool> {
            let mgr_cfg = ManagerConfig {
                recycling_method: RecyclingMethod::Clean,
            };
            let mgr = if !use_tls {
                Manager::from_config(pg_cfg.clone(), NoTls, mgr_cfg)
            } else {
                let tls = build_rustls_connector(self)?;
                Manager::from_config(pg_cfg.clone(), tls, mgr_cfg)
            };
            Pool::builder(mgr)
                .max_size(8)
                .runtime(Runtime::Tokio1)
                .build()
                .context("Failed to build PostgreSQL pool")
        };

        // Build & probe pool WITHOUT holding `self.pools` mutex.
        let candidate = match self.ssl_mode {
            SslMode::Disabled => build_pool(false)?,
            SslMode::Preferred => {
                let tls_pool = build_pool(true)?;
                match tls_pool.get().await {
                    Ok(_) => tls_pool,
                    Err(tls_err) => {
                        let msg = format!("{tls_err:#}");
                        if is_pg_tls_unsupported_error(&msg) {
                            tracing::warn!(
                                error = %msg,
                                "PostgreSQL server does not support TLS under SslMode::Preferred, falling back to NoTls"
                            );
                            build_pool(false)?
                        } else {
                            return Err(anyhow!(tls_err))
                                .context("PostgreSQL TLS connection failed");
                        }
                    }
                }
            }
            SslMode::Required | SslMode::VerifyCa | SslMode::VerifyIdentity => build_pool(true)?,
        };

        let mut pools = self.pools.lock().await;
        let entry = pools
            .entry(db_name.to_string())
            .or_insert_with(|| candidate.clone());
        Ok(entry.clone())
    }

    pub async fn default_client(&self) -> Result<deadpool_postgres::Object> {
        let pool = self.pool_for_db(&self.default_db).await?;
        pool.get()
            .await
            .context("Failed to acquire PostgreSQL connection")
    }
}

pub async fn ping(pg: &PgSessionState) -> Result<()> {
    if let Some(guard) = &pg._ssh_guard {
        let mut locked = guard
            .lock()
            .map_err(|_| anyhow!("SSH tunnel mutex poisoned"))?;
        locked.check_alive()?;
    }
    let client = pg.default_client().await?;
    client.simple_query("SELECT 1").await?;
    Ok(())
}

pub async fn tls_status(pg: &PgSessionState) -> (Option<String>, Option<String>) {
    let Ok(client) = pg.default_client().await else {
        return (None, None);
    };
    let Ok(Some(row)) = client
        .query_opt(
            "SELECT version, cipher FROM pg_stat_ssl WHERE pid = pg_backend_pid() AND ssl",
            &[],
        )
        .await
    else {
        return (None, None);
    };
    let ver = row
        .try_get::<_, Option<String>>(0)
        .ok()
        .flatten()
        .filter(|s| !s.is_empty());
    let cipher = row
        .try_get::<_, Option<String>>(1)
        .ok()
        .flatten()
        .filter(|s| !s.is_empty());
    (ver, cipher)
}

pub async fn connect_postgres(
    profile: &ConnectionProfile,
    connect_host: &str,
    connect_port: u16,
    ssh_guard: Option<Arc<Mutex<SshTunnelGuard>>>,
) -> Result<PgSessionState> {
    let default_db = if profile.default_database.trim().is_empty() {
        "postgres".to_string()
    } else {
        profile.default_database.trim().to_string()
    };
    let state = PgSessionState {
        host: connect_host.to_string(),
        tls_hostname: profile.host.trim().to_string(),
        port: connect_port,
        user: profile.user.clone(),
        password: profile.password.clone(),
        default_db,
        read_only: profile.read_only,
        ssl_mode: profile.ssl_mode.clone(),
        accept_invalid_certs: profile.ssl_accept_invalid_certs,
        ssl_ca_path: profile.ssl_ca_path.clone(),
        ssl_client_cert_path: profile.ssl_client_cert_path.clone(),
        ssl_client_key_path: profile.ssl_client_key_path.clone(),
        pools: tokio::sync::Mutex::new(HashMap::new()),
        _ssh_guard: ssh_guard,
    };
    // Verify connectivity immediately
    let client = state.default_client().await?;
    client.simple_query("SELECT 1").await?;
    Ok(state)
}

pub async fn list_databases(pg: &PgSessionState) -> Result<Vec<String>> {
    let client = pg.default_client().await?;
    let rows = client
        .query(
            "SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY 1",
            &[],
        )
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(r.try_get::<_, String>(0)?);
    }
    Ok(out)
}

pub async fn introspect_database(pg: &PgSessionState, database: &str) -> Result<DatabaseSchema> {
    let pool = pg.pool_for_db(database).await?;
    let client = pool.get().await?;

    let tbl_rows = client
        .query(
            "SELECT n.nspname, c.relname,
                    CASE c.relkind
                        WHEN 'v' THEN 'VIEW'
                        WHEN 'm' THEN 'VIEW'
                        ELSE 'BASE TABLE'
                    END AS table_type
             FROM pg_class c
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f')
               AND n.nspname NOT IN ('pg_catalog', 'information_schema')
               AND n.nspname NOT LIKE 'pg_toast%'
             ORDER BY n.nspname, c.relname",
            &[],
        )
        .await?;

    let col_rows = client
        .query(
            "SELECT n.nspname, c.relname, a.attname,
                    format_type(a.atttypid, a.atttypmod) AS full_type,
                    NOT a.attnotnull AS is_nullable,
                    pg_get_expr(ad.adbin, ad.adrelid) AS default_val,
                    a.attidentity::text,
                    a.attgenerated::text
             FROM pg_attribute a
             JOIN pg_class c ON c.oid = a.attrelid
             JOIN pg_namespace n ON n.oid = c.relnamespace
             LEFT JOIN pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum
             WHERE a.attnum > 0
               AND NOT a.attisdropped
               AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
               AND n.nspname NOT IN ('pg_catalog', 'information_schema')
               AND n.nspname NOT LIKE 'pg_toast%'
             ORDER BY n.nspname, c.relname, a.attnum",
            &[],
        )
        .await?;

    let pk_rows = client
        .query(
            "SELECT n.nspname, c.relname, a.attname
             FROM pg_constraint con
             JOIN pg_class c ON c.oid = con.conrelid
             JOIN pg_namespace n ON n.oid = c.relnamespace
             JOIN unnest(con.conkey) AS k(attnum) ON TRUE
             JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
             WHERE con.contype = 'p'
               AND n.nspname NOT IN ('pg_catalog', 'information_schema')",
            &[],
        )
        .await?;

    let fk_rows = client
        .query(
            "SELECT n.nspname, c.relname, con.conname,
                    a.attname AS col_name,
                    rn.nspname AS ref_schema,
                    rc.relname AS ref_table,
                    ra.attname AS ref_col
             FROM pg_constraint con
             JOIN pg_class c ON c.oid = con.conrelid
             JOIN pg_namespace n ON n.oid = c.relnamespace
             JOIN pg_class rc ON rc.oid = con.confrelid
             JOIN pg_namespace rn ON rn.oid = rc.relnamespace
             JOIN unnest(con.conkey, con.confkey) WITH ORDINALITY AS cols(attnum, ref_attnum, ord) ON TRUE
             JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = cols.attnum
             JOIN pg_attribute ra ON ra.attrelid = rc.oid AND ra.attnum = cols.ref_attnum
             WHERE con.contype = 'f'
               AND n.nspname NOT IN ('pg_catalog', 'information_schema')
             ORDER BY n.nspname, c.relname, con.conname, cols.ord",
            &[],
        )
        .await?;

    let idx_rows = client
        .query(
            "SELECT n.nspname, tc.relname AS table_name, ic.relname AS index_name,
                    a.attname AS col_name, NOT ix.indisunique AS non_unique,
                    am.amname AS index_type
             FROM pg_index ix
             JOIN pg_class tc ON tc.oid = ix.indrelid
             JOIN pg_namespace n ON n.oid = tc.relnamespace
             JOIN pg_class ic ON ic.oid = ix.indexrelid
             JOIN pg_am am ON am.oid = ic.relam
             JOIN unnest(ix.indkey) WITH ORDINALITY AS k(attnum, ord) ON TRUE
             LEFT JOIN pg_attribute a ON a.attrelid = tc.oid AND a.attnum = k.attnum
             WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
               AND n.nspname NOT LIKE 'pg_toast%'
               AND a.attname IS NOT NULL
             ORDER BY n.nspname, tc.relname, ic.relname, k.ord",
            &[],
        )
        .await?;

    let mut pk_map: HashMap<(String, String), Vec<String>> = HashMap::new();
    for r in pk_rows {
        let key = (r.try_get::<_, String>(0)?, r.try_get::<_, String>(1)?);
        pk_map.entry(key).or_default().push(r.try_get(2)?);
    }

    let mut fk_map: HashMap<(String, String), Vec<ForeignKeyInfo>> = HashMap::new();
    for r in fk_rows {
        let key = (r.try_get::<_, String>(0)?, r.try_get::<_, String>(1)?);
        let ref_schema: String = r.try_get(4)?;
        let ref_table: String = r.try_get(5)?;
        let ref_display = if ref_schema == "public" {
            ref_table
        } else {
            format!("{ref_schema}.{ref_table}")
        };
        fk_map.entry(key).or_default().push(ForeignKeyInfo {
            constraint_name: r.try_get(2)?,
            column_name: r.try_get(3)?,
            referenced_table: ref_display,
            referenced_column: r.try_get(6)?,
        });
    }

    let mut idx_map: HashMap<(String, String), Vec<IndexInfo>> = HashMap::new();
    for r in idx_rows {
        let key = (r.try_get::<_, String>(0)?, r.try_get::<_, String>(1)?);
        idx_map.entry(key).or_default().push(IndexInfo {
            index_name: r.try_get(2)?,
            column_name: r.try_get(3)?,
            non_unique: r.try_get(4)?,
            index_type: r.try_get::<_, String>(5)?.to_ascii_uppercase(),
        });
    }

    let mut col_map: HashMap<(String, String), Vec<ColumnInfo>> = HashMap::new();
    for r in col_rows {
        let schema_name: String = r.try_get(0)?;
        let table_name: String = r.try_get(1)?;
        let col_name: String = r.try_get(2)?;
        let is_pk = pk_map
            .get(&(schema_name.clone(), table_name.clone()))
            .is_some_and(|pks| pks.contains(&col_name));
        let is_nullable: bool = r.try_get(4)?;
        let identity: Option<String> = r.try_get(6)?;
        let generated: Option<String> = r.try_get(7)?;
        let extra = if matches!(identity.as_deref(), Some("a") | Some("d")) {
            "identity".to_string()
        } else if generated.as_deref() == Some("s") {
            "STORED GENERATED".to_string()
        } else {
            String::new()
        };
        col_map
            .entry((schema_name, table_name))
            .or_default()
            .push(ColumnInfo {
                name: col_name,
                data_type: r.try_get(3)?,
                is_nullable,
                is_primary_key: is_pk,
                default_value: r.try_get(5)?,
                extra,
            });
    }

    let mut tables = Vec::new();
    let mut views = Vec::new();
    for r in tbl_rows {
        let schema_name: String = r.try_get(0)?;
        let table_name: String = r.try_get(1)?;
        let table_type: String = r.try_get(2)?;
        let display_name = if schema_name == "public" {
            table_name.clone()
        } else {
            format!("{schema_name}.{table_name}")
        };
        if table_type.eq_ignore_ascii_case("VIEW") {
            views.push(ViewInfo {
                name: display_name,
                definition: None,
                definer: String::new(),
                is_updatable: "NO".to_string(),
            });
        } else {
            let key = (schema_name, table_name);
            tables.push(TableSchema {
                name: display_name,
                table_type,
                engine: "PostgreSQL".to_string(),
                approx_rows: 0,
                columns: col_map.remove(&key).unwrap_or_default(),
                foreign_keys: fk_map.remove(&key).unwrap_or_default(),
                indexes: idx_map.remove(&key).unwrap_or_default(),
            });
        }
    }

    Ok(DatabaseSchema {
        name: if database.trim().is_empty() {
            pg.default_db.clone()
        } else {
            database.to_string()
        },
        tables,
        views,
        procedures: Vec::new(),
        functions: Vec::new(),
        triggers: Vec::new(),
        events: Vec::new(),
    })
}

pub async fn execute_query(
    pg: &PgSessionState,
    database: &str,
    sql: &str,
    schema: Option<&DatabaseSchema>,
    max_rows: Option<usize>,
) -> Result<QueryResult> {
    let start = Instant::now();
    let pool = pg.pool_for_db(database).await?;
    let client = pool.get().await?;
    let msgs = client.simple_query(sql).await?;

    let mut columns: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    let mut affected_rows = 0u64;
    let mut truncated = false;
    let mut saw_row_desc_for_current = false;

    for msg in msgs {
        match msg {
            SimpleQueryMessage::RowDescription(desc) => {
                columns = desc.iter().map(|c| c.name().to_string()).collect();
                rows.clear();
                truncated = false;
                saw_row_desc_for_current = true;
            }
            SimpleQueryMessage::Row(row) => {
                if !saw_row_desc_for_current {
                    columns = row.columns().iter().map(|c| c.name().to_string()).collect();
                    saw_row_desc_for_current = true;
                }
                if let Some(limit) = max_rows
                    && rows.len() >= limit
                {
                    truncated = true;
                    continue;
                }
                let mut cells = Vec::with_capacity(columns.len());
                for i in 0..columns.len() {
                    match row.get(i) {
                        None => cells.push(CellValue::Null),
                        Some(s) => cells.push(CellValue::Text(s.to_string())),
                    }
                }
                rows.push(cells);
            }
            SimpleQueryMessage::CommandComplete(n) => {
                affected_rows += n;
                saw_row_desc_for_current = false;
            }
            _ => {}
        }
    }

    let duration_ms = start.elapsed().as_millis().max(1) as u64;
    let (editable_table, primary_key_column) =
        crate::db::detect_editable_table_and_pk(sql, &columns, schema);
    let status_message = if truncated {
        format!(
            "Showing first {} rows (result truncated at max_rows = {})",
            rows.len(),
            rows.len()
        )
    } else if !columns.is_empty() {
        format!("{} rows returned in {duration_ms} ms", rows.len())
    } else {
        format!("{affected_rows} rows affected in {duration_ms} ms")
    };

    Ok(QueryResult {
        result_id: crate::db::next_result_id(),
        sql: sql.to_string(),
        database: database.to_string(),
        columns,
        rows,
        affected_rows,
        last_insert_id: None,
        duration_ms,
        timing: None,
        editable_table,
        primary_key_column,
        truncated,
        status_message,
    })
}

pub async fn apply_cell_edits(
    pg: &PgSessionState,
    database: &str,
    table: &str,
    edits: &[PendingCellEdit],
) -> Result<u64> {
    if pg.read_only {
        return Err(anyhow!(
            "Connection is in Read-Only mode. Inline edits are prohibited."
        ));
    }
    if edits.is_empty() {
        return Ok(0);
    }
    let pool = pg.pool_for_db(database).await?;
    let mut client = pool.get().await?;
    let (schema_name, tbl_name) = if let Some((s, t)) = table.split_once('.') {
        (s.trim().trim_matches('"'), t.trim().trim_matches('"'))
    } else {
        ("public", table.trim().trim_matches('"'))
    };
    let type_rows = client
        .query(
            "SELECT a.attname, format_type(a.atttypid, a.atttypmod)
             FROM pg_attribute a
             JOIN pg_class c ON c.oid = a.attrelid
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE n.nspname = $1 AND c.relname = $2 AND a.attnum > 0 AND NOT a.attisdropped",
            &[&schema_name, &tbl_name],
        )
        .await?;
    let mut col_types: HashMap<String, String> = HashMap::new();
    for r in type_rows {
        let name: String = r.try_get(0)?;
        let ty: String = r.try_get(1)?;
        col_types.insert(name.to_ascii_lowercase(), ty);
    }

    let tx = client.transaction().await?;
    let q_tbl = Dialect::Postgres.quote_table_ref(table);
    let mut total = 0u64;
    for edit in edits {
        let q_col = Dialect::Postgres.quote_ident(&edit.column_name);
        let q_pk = Dialect::Postgres.quote_ident(&edit.pk_column);
        let cast_expr = col_types
            .get(&edit.column_name.to_ascii_lowercase())
            .map(|ty| format!("($1::text)::{ty}"))
            .unwrap_or_else(|| "$1::text".to_string());
        let sql = format!("UPDATE {q_tbl} SET {q_col} = {cast_expr} WHERE {q_pk}::text = $2");
        let new_val: Option<&str> = if edit.new_value.eq_ignore_ascii_case("NULL") {
            None
        } else {
            Some(edit.new_value.as_str())
        };
        let n = tx.execute(&sql, &[&new_val, &edit.pk_value]).await?;
        total += n;
    }
    tx.commit().await?;
    Ok(total)
}

pub async fn apply_row_deletes(
    pg: &PgSessionState,
    database: &str,
    table: &str,
    pk_col: &str,
    pk_values: &[CellValue],
) -> Result<u64> {
    if pg.read_only {
        return Err(anyhow!(
            "Connection is in Read-Only mode. Row deletes are prohibited."
        ));
    }
    if pk_values.is_empty() {
        return Ok(0);
    }
    let pool = pg.pool_for_db(database).await?;
    let mut client = pool.get().await?;
    let tx = client.transaction().await?;
    let q_tbl = Dialect::Postgres.quote_table_ref(table);
    let q_pk = Dialect::Postgres.quote_ident(pk_col);
    let mut total = 0u64;
    for pk_val in pk_values {
        let n = match pk_val {
            CellValue::Null => return Err(anyhow!("Cannot delete row with NULL primary key")),
            CellValue::Bytes(bytes) => {
                let sql = format!("DELETE FROM {q_tbl} WHERE {q_pk} = $1");
                tx.execute(&sql, &[bytes]).await?
            }
            CellValue::Integer(i) => {
                let sql = format!("DELETE FROM {q_tbl} WHERE {q_pk}::text = $1");
                let s = i.to_string();
                tx.execute(&sql, &[&s]).await?
            }
            CellValue::Float(f) => {
                let sql = format!("DELETE FROM {q_tbl} WHERE {q_pk}::text = $1");
                let s = f.to_string();
                tx.execute(&sql, &[&s]).await?
            }
            CellValue::Text(s) => {
                let sql = format!("DELETE FROM {q_tbl} WHERE {q_pk}::text = $1");
                tx.execute(&sql, &[s]).await?
            }
        };
        total += n;
    }
    tx.commit().await?;
    Ok(total)
}

pub async fn list_processes(pg: &PgSessionState) -> Result<QueryResult> {
    execute_query(
        pg,
        &pg.default_db,
        "SELECT pid, usename, datname, state, COALESCE((now() - query_start)::text, '') AS duration, COALESCE(query, '') AS query FROM pg_stat_activity ORDER BY pid",
        None,
        Some(500),
    )
    .await
}

pub async fn kill_query(pg: &PgSessionState, pid: u64) -> Result<()> {
    let client = pg.default_client().await?;
    let pid_i32 = i32::try_from(pid).map_err(|_| anyhow!("Invalid PostgreSQL PID: {pid}"))?;
    let row = client
        .query_one("SELECT pg_cancel_backend($1)", &[&pid_i32])
        .await?;
    let cancelled: bool = row.try_get(0)?;
    if !cancelled {
        return Err(anyhow!(
            "PostgreSQL did not cancel PID {pid_i32} (process may have exited or requires higher privileges)."
        ));
    }
    Ok(())
}

pub async fn server_status_summary(pg: &PgSessionState) -> Result<HashMap<String, String>> {
    let client = pg.default_client().await?;
    let mut map = HashMap::new();
    if let Ok(row) = client
        .query_one(
            "SELECT version(), COALESCE((now() - pg_postmaster_start_time())::text, ''), (SELECT count(*)::text FROM pg_stat_activity)",
            &[],
        )
        .await
    {
        if let Ok(v) = row.try_get::<_, String>(0) {
            map.insert("Version".to_string(), v);
        }
        if let Ok(u) = row.try_get::<_, String>(1) {
            map.insert("Uptime".to_string(), u);
        }
        if let Ok(c) = row.try_get::<_, String>(2) {
            map.insert("Threads_connected".to_string(), c);
        }
    }
    Ok(map)
}

pub async fn list_server_variables(pg: &PgSessionState) -> Result<Vec<(String, String)>> {
    let client = pg.default_client().await?;
    let rows = client.query("SHOW ALL", &[]).await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push((r.try_get::<_, String>(0)?, r.try_get::<_, String>(1)?));
    }
    Ok(out)
}

pub async fn server_version(pg: &PgSessionState) -> Result<String> {
    let client = pg.default_client().await?;
    let row = client.query_one("SHOW server_version", &[]).await?;
    Ok(row.try_get::<_, String>(0)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn it_postgres_connect_and_query_if_env_set() {
        let Ok(url) = std::env::var("SQL_RUSTY_IT_PG_URL")
            .or_else(|_| std::env::var("MYSQL_RUSTY_IT_PG_URL"))
        else {
            return;
        };
        let (client, conn) = tokio_postgres::connect(&url, NoTls).await.unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });
        let rows = client.simple_query("SELECT 1 AS ok").await.unwrap();
        assert!(!rows.is_empty());
    }
}
