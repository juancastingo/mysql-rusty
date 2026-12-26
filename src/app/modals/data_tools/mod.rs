use super::super::*;

mod backup_restore;
mod csv_import;
mod data_diff;
mod mock_data;
mod schema_diff;
mod sql_dump;

impl MysqlRustyApp {
    fn diff_server_options(&self) -> Vec<(Option<Uuid>, String)> {
        if self.open_workspaces.is_empty() {
            if self.active_session.is_some() {
                vec![(None, "Active Server".to_string())]
            } else {
                Vec::new()
            }
        } else {
            self.open_workspaces
                .iter()
                .map(|ws| (Some(ws.id), ws.title.clone()))
                .collect()
        }
    }

    fn diff_server_label(&self, ws_id: Option<Uuid>) -> String {
        let resolved = ws_id.or_else(|| self.active_workspace_id());
        if let Some(id) = resolved
            && let Some(ws) = self.open_workspaces.iter().find(|w| w.id == id)
        {
            return ws.title.clone();
        }
        "Active Server".to_string()
    }

    fn diff_server_databases(&self, ws_id: Option<Uuid>) -> Vec<String> {
        let resolved = ws_id.or_else(|| self.active_workspace_id());
        if resolved == self.active_workspace_id() {
            return self.databases.clone();
        }
        if let Some(id) = resolved
            && let Some(ws) = self.open_workspaces.iter().find(|w| w.id == id)
        {
            return ws.databases.clone();
        }
        self.databases.clone()
    }

    fn diff_server_active_db(&self, ws_id: Option<Uuid>) -> String {
        let resolved = ws_id.or_else(|| self.active_workspace_id());
        if resolved == self.active_workspace_id() {
            return self.active_database.clone();
        }
        if let Some(id) = resolved
            && let Some(ws) = self.open_workspaces.iter().find(|w| w.id == id)
        {
            return ws.active_database.clone();
        }
        self.active_database.clone()
    }

    pub(crate) fn diff_server_schema(
        &self,
        ws_id: Option<Uuid>,
        db: &str,
    ) -> Option<&DatabaseSchema> {
        let resolved = ws_id.or_else(|| self.active_workspace_id());
        if resolved == self.active_workspace_id() {
            return self.schemas.get(db).map(|s| s.as_ref());
        }
        if let Some(id) = resolved
            && let Some(ws) = self.open_workspaces.iter().find(|w| w.id == id)
        {
            return ws.schemas.get(db).map(|s| s.as_ref());
        }
        None
    }

    fn diff_server_session(&self, ws_id: Option<Uuid>) -> Option<Arc<ActiveSession>> {
        let resolved = ws_id.or_else(|| self.active_workspace_id());
        if resolved == self.active_workspace_id() {
            return self.active_session.clone();
        }
        if let Some(id) = resolved
            && let Some(ws) = self.open_workspaces.iter().find(|w| w.id == id)
        {
            return Some(ws.session.clone());
        }
        None
    }

    pub(crate) fn diff_server_dialect(&self, ws_id: Option<Uuid>) -> crate::dialect::Dialect {
        self.diff_server_session(ws_id)
            .map(|s| s.dialect())
            .or_else(|| self.diff_server_profile(ws_id).map(|p| p.dialect))
            .unwrap_or_default()
    }

    pub(crate) fn diff_included_table_set(
        &self,
        src: &DatabaseSchema,
        tgt: &DatabaseSchema,
    ) -> std::collections::HashSet<String> {
        let mut included = std::collections::HashSet::new();
        for t in &src.tables {
            if !self.diff_excluded_tables.contains(&t.name) {
                included.insert(t.name.clone());
            }
        }
        for t in &tgt.tables {
            if !self.diff_excluded_tables.contains(&t.name) {
                included.insert(t.name.clone());
            }
        }
        included
    }

    pub(crate) fn spawn_load_workspace_schema(&mut self, ws_id: Option<Uuid>, db: String) {
        let Some(session) = self.diff_server_session(ws_id) else {
            return;
        };
        if db.trim().is_empty() {
            return;
        }
        self.diff_loading_schemas = true;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let res = session
                .introspect_database(&db)
                .await
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncEvent::WorkspaceSchemaLoaded {
                ws_id,
                db,
                schema: res,
            });
        });
    }

    fn diff_server_profile(&self, ws_id: Option<Uuid>) -> Option<&ConnectionProfile> {
        let resolved = ws_id.or_else(|| self.active_workspace_id());
        let profile_id = if let Some(id) = resolved
            && let Some(ws) = self.open_workspaces.iter().find(|w| w.id == id)
        {
            Some(ws.profile_id.as_str())
        } else if ws_id.is_none() {
            self.active_profile_id.as_deref()
        } else {
            None
        }?;
        self.config.connections.iter().find(|c| c.id == profile_id)
    }

    pub(crate) fn is_profile_local(prof: Option<&ConnectionProfile>, srv_label: &str) -> bool {
        if let Some(p) = prof {
            let host = p
                .host
                .trim()
                .trim_matches(|c| c == '[' || c == ']')
                .to_ascii_lowercase();
            return p.is_demo
                || p.dialect == crate::dialect::Dialect::Sqlite
                || host == "localhost"
                || host == "127.0.0.1"
                || host == "::1"
                || host.ends_with(".local")
                || p.name.to_ascii_lowercase().contains("local");
        }
        srv_label.to_ascii_lowercase().contains("local")
    }

    #[allow(clippy::too_many_arguments)]
    fn open_db_sync_confirm(
        &mut self,
        title: impl Into<String>,
        src_ws_id: Option<Uuid>,
        src_db: &str,
        tgt_ws_id: Option<Uuid>,
        tgt_db: &str,
        extra_scope: Option<&str>,
        sql: String,
        reload_target_schema: bool,
    ) {
        let tgt_dialect = self.diff_server_dialect(tgt_ws_id);
        let stmts: Vec<String> = crate::sql_reader::SqlStatementReader::with_dialect(
            std::io::Cursor::new(sql.as_bytes()),
            tgt_dialect,
        )
        .filter_map(Result::ok)
        .filter(|s| {
            s.lines().any(|line| {
                let t = line.trim();
                !t.is_empty() && !t.starts_with("--")
            })
        })
        .collect();
        if stmts.is_empty() {
            self.status_banner = "No executable SQL statements to sync.".to_string();
            return;
        }

        let src_srv = self.diff_server_label(src_ws_id);
        let tgt_srv = self.diff_server_label(tgt_ws_id);
        let suffix = extra_scope.map(|s| format!(" ({s})")).unwrap_or_default();
        let source_label = format!("{src_srv} / {src_db}{suffix}");
        let target_label = format!("{tgt_srv} / {tgt_db}{suffix}");

        let tgt_prof = self.diff_server_profile(tgt_ws_id);
        let target_is_prod = tgt_prof.is_some_and(|p| p.environment == Environment::Production);
        let target_is_read_only = tgt_prof.is_some_and(|p| p.read_only);
        let target_is_local = Self::is_profile_local(tgt_prof, &tgt_srv);

        self.db_sync_confirm_checked = false;
        self.db_sync_running = false;
        self.db_sync_progress = None;
        self.pending_db_sync = Some(PendingDbSync {
            title: title.into(),
            source_label,
            target_label,
            target_ws_id: tgt_ws_id,
            target_db: tgt_db.to_string(),
            target_is_prod,
            target_is_read_only,
            target_is_local,
            sql,
            statement_count: stmts.len(),
            reload_target_schema,
        });
    }
}
