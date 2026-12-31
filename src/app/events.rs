use super::*;

impl SqlRustyApp {
    pub(crate) fn process_async_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AsyncEvent::Connected {
                    profile_id,
                    session,
                    databases,
                    initial_schema,
                } => {
                    self.connecting_profile_ids.remove(&profile_id);
                    if let Some(existing_idx) = self
                        .open_workspaces
                        .iter()
                        .position(|ws| ws.profile_id == profile_id)
                    {
                        self.switch_to_workspace(Some(existing_idx));
                        continue;
                    }
                    self.save_active_workspace_snapshot();
                    self.reset_transient_session_state();

                    let (conn_title, env_color) = self
                        .config
                        .connections
                        .iter()
                        .find(|c| c.id == profile_id)
                        .map(|c| (c.name.clone(), c.environment.color_rgb()))
                        .unwrap_or_else(|| ("Connection".to_string(), (56, 189, 248)));

                    let mut schemas_map: HashMap<String, Arc<DatabaseSchema>> = HashMap::new();
                    let active_db = if let Some(schema) = initial_schema {
                        let name = schema.name.clone();
                        schemas_map.insert(name.clone(), Arc::new(schema));
                        name
                    } else {
                        databases.first().cloned().unwrap_or_default()
                    };

                    let dialect = session.dialect();
                    let fallback_list_sql = match dialect {
                        crate::dialect::Dialect::MySql => "SHOW TABLES;".to_string(),
                        crate::dialect::Dialect::Postgres => {
                            "SELECT tablename FROM pg_tables WHERE schemaname = 'public';"
                                .to_string()
                        }
                        crate::dialect::Dialect::Sqlite => {
                            "SELECT name FROM sqlite_master WHERE type = 'table';".to_string()
                        }
                    };

                    // Keep scratchpad tabs for the very first workspace; start fresh tab for extra connections
                    let initial_tabs = if self.open_workspaces.is_empty() && !self.tabs.is_empty() {
                        let mut tabs_clone = self.tabs.clone();
                        if let Some(tab) = tabs_clone.first_mut()
                            && tab.sql.trim().is_empty()
                        {
                            if let Some(schema) = schemas_map.get(&active_db) {
                                if let Some(first_tbl) = schema.tables.first() {
                                    tab.sql = format!(
                                        "SELECT * FROM {} LIMIT 100;",
                                        dialect.quote_ident(&first_tbl.name)
                                    );
                                } else {
                                    tab.sql = fallback_list_sql.clone();
                                }
                            } else {
                                tab.sql = fallback_list_sql.clone();
                            }
                        }
                        tabs_clone
                    } else {
                        let starter_sql = if let Some(schema) = schemas_map.get(&active_db) {
                            if let Some(first_tbl) = schema.tables.first() {
                                format!(
                                    "SELECT * FROM {} LIMIT 100;",
                                    dialect.quote_ident(&first_tbl.name)
                                )
                            } else {
                                fallback_list_sql
                            }
                        } else {
                            fallback_list_sql
                        };
                        vec![QueryTab::new("Query 1", starter_sql)]
                    };

                    let new_ws = OpenConnectionWorkspace {
                        id: Uuid::new_v4(),
                        profile_id: profile_id.clone(),
                        title: conn_title,
                        env_color,
                        session: session.clone(),
                        databases: databases.clone(),
                        active_database: active_db.clone(),
                        schemas: schemas_map.clone(),
                        tabs: initial_tabs.clone(),
                        active_tab_idx: 0,
                        in_transaction: false,
                        uncommitted_mutations: 0,
                        er_state: ErCanvasState::default(),
                    };

                    self.open_workspaces.push(new_ws);
                    let new_idx = self.open_workspaces.len() - 1;
                    self.active_workspace_idx = Some(new_idx);
                    self.active_profile_id = Some(profile_id);
                    self.active_session = Some(session);
                    self.databases = databases;
                    self.active_database = active_db;
                    self.schemas = schemas_map;
                    self.tabs = initial_tabs;
                    self.active_tab_idx = 0;
                    self.in_transaction = false;
                    self.uncommitted_mutations = 0;
                    self.er_canvas_state = ErCanvasState::default();

                    self.status_banner = format!(
                        "Connected to database `{}` ({} schemas discovered)",
                        self.active_database,
                        self.databases.len()
                    );
                    self.sidebar_tab = SidebarTab::Schema;

                    // Run default query automatically on first connect
                    if self
                        .tabs
                        .first()
                        .map(|t| !t.sql.trim().is_empty() && t.last_result.is_none())
                        .unwrap_or(false)
                    {
                        self.execute_current_tab_query(None);
                    }
                }
                AsyncEvent::ConnectionFailed { profile_id, error } => {
                    self.connecting_profile_ids.remove(&profile_id);
                    self.status_banner = format!("Connection error: {error}");
                    if let Some(tab) = self.tabs.get_mut(self.active_tab_idx) {
                        tab.last_error = Some(format!("Connection error: {error}"));
                    }
                }
                AsyncEvent::SchemaLoaded {
                    workspace_id,
                    schema,
                } => {
                    let schema_arc = Arc::new(schema);
                    let loaded_name = schema_arc.name.clone();
                    if self.active_workspace_id() == Some(workspace_id) {
                        self.loading_schemas.remove(&loaded_name);
                        self.status_banner = format!(
                            "Loaded schema `{}` ({} tables)",
                            loaded_name,
                            schema_arc.tables.len()
                        );
                        self.schemas
                            .insert(loaded_name.clone(), Arc::clone(&schema_arc));

                        let dialect = self
                            .active_session
                            .as_ref()
                            .map(|s| s.dialect())
                            .unwrap_or(crate::dialect::Dialect::MySql);
                        if let Some(tab) = self.tabs.get_mut(self.active_tab_idx)
                            && (tab.completion_popup_open
                                || tab
                                    .pending_completion_dbs
                                    .iter()
                                    .any(|d| d.eq_ignore_ascii_case(&loaded_name)))
                        {
                            let cursor_byte =
                                crate::syntax::char_idx_to_byte_idx(&tab.sql, tab.cursor_index);
                            let res = crate::completion::compute_completions(
                                &crate::completion::CompletionContext {
                                    full_sql: &tab.sql,
                                    cursor_byte,
                                    active_database: &self.active_database,
                                    schemas: &self.schemas,
                                    databases: &self.databases,
                                    dialect,
                                    max_items: 100,
                                    manual_trigger: tab.completion_popup_open,
                                },
                            );
                            tab.current_token_prefix = res.token_prefix;
                            tab.local_suggestions = res.items;
                            tab.pending_completion_dbs = res.missing_databases;
                            tab.selected_suggestion_idx = 0;
                            tab.completion_scroll_to_selected = true;
                            tab.completion_popup_open = !tab.local_suggestions.is_empty()
                                || !tab.pending_completion_dbs.is_empty();
                        }
                    }
                    if let Some(ws) = self
                        .open_workspaces
                        .iter_mut()
                        .find(|w| w.id == workspace_id)
                    {
                        ws.schemas.insert(loaded_name, schema_arc);
                    }
                }
                AsyncEvent::SchemaLoadFailed { workspace_id, db } => {
                    if self.active_workspace_id() == Some(workspace_id) {
                        self.loading_schemas.remove(&db);
                        if let Some(tab) = self.tabs.get_mut(self.active_tab_idx) {
                            tab.pending_completion_dbs
                                .retain(|d| !d.eq_ignore_ascii_case(&db));
                            if tab.local_suggestions.is_empty()
                                && tab.pending_completion_dbs.is_empty()
                            {
                                tab.completion_popup_open = false;
                            }
                        }
                    }
                }
                AsyncEvent::QueryFinished {
                    workspace_id,
                    tab_id,
                    req_id,
                    executed_sql,
                    result,
                    is_connection_error,
                } => {
                    let is_active_ws = self.active_workspace_id() == workspace_id;
                    let mut should_auto_retry = false;
                    let mut history_entry: Option<(
                        String,
                        String,
                        u64,
                        u64,
                        bool,
                        Option<String>,
                    )> = None;
                    let mut trigger_ai_err: Option<String> = None;

                    if let Some((tab, is_active_tab)) = self.find_tab_mut(workspace_id, &tab_id) {
                        if tab.query_req_id != req_id {
                            continue;
                        }
                        tab.is_running = false;
                        tab.run_started_at = None;
                        tab.task_abort_handle = None;
                        match result {
                            Ok(res) => {
                                let upper_sql = res
                                    .sql
                                    .trim()
                                    .trim_end_matches(';')
                                    .trim()
                                    .to_ascii_uppercase();
                                let tx_state = match upper_sql.as_str() {
                                    "START TRANSACTION" | "BEGIN" | "BEGIN WORK"
                                    | "BEGIN TRANSACTION" | "BEGIN IMMEDIATE"
                                    | "BEGIN EXCLUSIVE" | "BEGIN DEFERRED" => Some(true),
                                    "COMMIT" | "COMMIT WORK" | "ROLLBACK" | "ROLLBACK WORK" => {
                                        Some(false)
                                    }
                                    _ => None,
                                };
                                let status_msg = match upper_sql.as_str() {
                                    "START TRANSACTION" | "BEGIN" | "BEGIN WORK"
                                    | "BEGIN TRANSACTION" | "BEGIN IMMEDIATE"
                                    | "BEGIN EXCLUSIVE" | "BEGIN DEFERRED" => {
                                        "Transaction started (Manual Commit Mode).".to_string()
                                    }
                                    "COMMIT" | "COMMIT WORK" => {
                                        "Transaction committed successfully.".to_string()
                                    }
                                    "ROLLBACK" | "ROLLBACK WORK" => {
                                        "Transaction rolled back.".to_string()
                                    }
                                    _ => res.status_message.clone(),
                                };
                                history_entry = Some((
                                    res.database.clone(),
                                    res.sql.clone(),
                                    res.duration_ms,
                                    res.rows.len() as u64,
                                    true,
                                    None,
                                ));
                                tab.last_result = Some(Arc::new(res));
                                tab.multi_results.clear();
                                tab.active_result_idx = 0;
                                tab.last_error = None;
                                tab.current_page = 0;

                                if is_active_ws {
                                    if is_active_tab {
                                        self.bottom_tab = BottomTab::ResultsGrid;
                                        self.status_banner = status_msg;
                                    }
                                    self.connection_lost = None;
                                    self.pending_retry_query = None;
                                    self.auto_retry_attempted = false;
                                    if let Some(started) = tx_state {
                                        self.in_transaction = started;
                                        self.uncommitted_mutations = 0;
                                    }
                                } else if let Some(started) = tx_state
                                    && let Some(ws_id) = workspace_id
                                    && let Some(ws) =
                                        self.open_workspaces.iter_mut().find(|w| w.id == ws_id)
                                {
                                    ws.in_transaction = started;
                                    ws.uncommitted_mutations = 0;
                                }
                            }
                            Err(err) => {
                                let hist_sql = executed_sql.clone();
                                let hist_err = err.clone();
                                if is_active_ws && !is_connection_error {
                                    trigger_ai_err = Some(err.clone());
                                }
                                tab.last_error = Some(err.clone());
                                tab.last_result = None;
                                tab.multi_results.clear();

                                if is_active_ws {
                                    if is_active_tab {
                                        self.bottom_tab = BottomTab::ResultsGrid;
                                    }
                                    if is_connection_error {
                                        if !self.auto_retry_attempted
                                            && !crate::syntax::is_write_query(&executed_sql)
                                        {
                                            self.auto_retry_attempted = true;
                                            let max_rows = if self.config.query.max_rows > 0 {
                                                Some(self.config.query.max_rows)
                                            } else {
                                                None
                                            };
                                            self.pending_retry_query = Some((
                                                workspace_id,
                                                tab_id.clone(),
                                                executed_sql,
                                                max_rows,
                                            ));
                                            self.connection_lost = Some(err);
                                            self.status_banner =
                                                "Connection lost — attempting auto-reconnect..."
                                                    .to_string();
                                            should_auto_retry = true;
                                        } else {
                                            self.connection_lost = Some(err.clone());
                                            self.status_banner = format!("Connection lost: {err}");
                                        }
                                    } else if is_active_tab {
                                        self.status_banner = format!("Query failed: {err}");
                                    }
                                }
                                let db = if is_active_ws {
                                    self.active_database.clone()
                                } else {
                                    workspace_id
                                        .and_then(|id| {
                                            self.open_workspaces.iter().find(|w| w.id == id)
                                        })
                                        .map(|w| w.active_database.clone())
                                        .unwrap_or_default()
                                };
                                history_entry = Some((db, hist_sql, 0, 0, false, Some(hist_err)));
                            }
                        }
                    }

                    if let Some((db, sql, dur, rows, ok, err)) = history_entry {
                        self.record_history(db, sql, dur, rows, ok, err);
                    }
                    if let Some(ai_err) = trigger_ai_err {
                        self.trigger_ai_error_fix(&tab_id, &ai_err);
                    }
                    if should_auto_retry {
                        self.reconnect_active_session();
                    }
                }
                AsyncEvent::MultiQueryFinished {
                    workspace_id,
                    tab_id,
                    req_id,
                    executed_sql,
                    results,
                    is_connection_error,
                } => {
                    let is_active_ws = self.active_workspace_id() == workspace_id;
                    let mut trigger_ai_err: Option<String> = None;
                    let mut ok_count = 0usize;
                    let mut first_err_msg: Option<String> = None;
                    let mut total_dur = 0u64;
                    let mut total_rows = 0u64;
                    let mut hist_db = self.active_database.clone();
                    let mut switch_to_results = false;
                    let mut banner_msg: Option<String> = None;

                    if let Some((tab, is_active_tab)) = self.find_tab_mut(workspace_id, &tab_id) {
                        if tab.query_req_id != req_id {
                            continue;
                        }
                        tab.is_running = false;
                        tab.run_started_at = None;
                        tab.task_abort_handle = None;
                        tab.multi_results.clear();
                        tab.active_result_idx = 0;
                        let mut first_err = None;
                        for r in results {
                            match r {
                                Ok(res) => {
                                    hist_db = res.database.clone();
                                    total_dur = total_dur.saturating_add(res.duration_ms);
                                    total_rows = total_rows.saturating_add(res.rows.len() as u64);
                                    ok_count += 1;
                                    tab.multi_results.push(Arc::new(res));
                                }
                                Err(e) => {
                                    if first_err.is_none() {
                                        first_err = Some(e);
                                    }
                                }
                            }
                        }
                        first_err_msg = first_err.clone();
                        if let Some(first) = tab.multi_results.first().cloned() {
                            if is_active_ws && is_active_tab {
                                switch_to_results = true;
                                banner_msg = Some(format!(
                                    "Executed {} statement(s){}",
                                    tab.multi_results.len(),
                                    if first_err.is_some() {
                                        " (with error)"
                                    } else {
                                        ""
                                    }
                                ));
                            }
                            tab.last_result = Some(first);
                            tab.last_error = first_err;
                            tab.current_page = 0;
                        } else if let Some(err) = first_err {
                            if is_active_ws && is_active_tab {
                                switch_to_results = true;
                                banner_msg = Some(format!("Multi-query failed: {err}"));
                            }
                            if is_active_ws && !is_connection_error {
                                trigger_ai_err = Some(err.clone());
                            }
                            tab.last_error = Some(err);
                            tab.last_result = None;
                        }
                    }
                    if is_active_ws {
                        if switch_to_results {
                            self.bottom_tab = BottomTab::ResultsGrid;
                        }
                        if let Some(msg) = banner_msg {
                            self.status_banner = msg;
                        }
                        if is_connection_error {
                            self.connection_lost =
                                Some("Connection lost during multi-query execution".to_string());
                        } else if ok_count > 0 {
                            self.connection_lost = None;
                        }
                    }
                    self.record_history(
                        hist_db,
                        executed_sql,
                        total_dur,
                        total_rows,
                        first_err_msg.is_none(),
                        first_err_msg,
                    );
                    if let Some(ai_err) = trigger_ai_err {
                        self.trigger_ai_error_fix(&tab_id, &ai_err);
                    }
                }
                AsyncEvent::TxCommandFinished {
                    workspace_id,
                    kind,
                    result,
                } => {
                    let is_active_ws = self.active_workspace_id() == workspace_id;
                    match result {
                        Ok(()) => {
                            let (started, msg) = match kind {
                                "BEGIN" => (
                                    true,
                                    "Transaction started (Manual Commit Mode).".to_string(),
                                ),
                                "COMMIT" => {
                                    (false, "Transaction committed successfully.".to_string())
                                }
                                _ => (false, "Transaction rolled back.".to_string()),
                            };
                            if is_active_ws {
                                self.in_transaction = started;
                                self.uncommitted_mutations = 0;
                                self.connection_lost = None;
                                self.status_banner = msg;
                            } else if let Some(ws_id) = workspace_id
                                && let Some(ws) =
                                    self.open_workspaces.iter_mut().find(|w| w.id == ws_id)
                            {
                                ws.in_transaction = started;
                                ws.uncommitted_mutations = 0;
                            }
                        }
                        Err(e) => {
                            if is_active_ws {
                                self.status_banner = format!("Transaction {kind} failed: {e}");
                            }
                        }
                    }
                }
                AsyncEvent::CellEditsApplied {
                    workspace_id,
                    tab_id,
                    updated_count,
                } => match updated_count {
                    Ok(cnt) => {
                        let is_active_target = if let Some((tab, is_active_tab)) =
                            self.find_tab_mut(workspace_id, &tab_id)
                        {
                            tab.pending_edits.clear();
                            self.active_workspace_id() == workspace_id && is_active_tab
                        } else {
                            false
                        };
                        if self.active_workspace_id() == workspace_id {
                            self.status_banner =
                                format!("Successfully committed {cnt} inline cell update(s).");
                        }
                        if is_active_target {
                            self.execute_current_tab_query(None);
                        }
                    }
                    Err(e) => {
                        if self.active_workspace_id() == workspace_id {
                            self.status_banner = format!("Failed to commit inline edits: {e}");
                        }
                    }
                },
                AsyncEvent::InlineAiCompletion {
                    workspace_id,
                    tab_id,
                    req_id,
                    result,
                } => {
                    self.is_inline_ai_loading = false;
                    let schema_opt = if self.active_workspace_id() == workspace_id {
                        self.schemas.get(&self.active_database).cloned()
                    } else {
                        workspace_id
                            .and_then(|id| self.open_workspaces.iter().find(|w| w.id == id))
                            .and_then(|w| w.schemas.get(&w.active_database).cloned())
                    };
                    let mut banner_msg: Option<String> = None;
                    if let Some((tab, is_active_tab)) = self.find_tab_mut(workspace_id, &tab_id) {
                        // Stale request check: discard if user continued typing or triggered a newer request
                        if tab.inline_req_id != req_id {
                            continue;
                        }
                        match result {
                            Ok(completion) if !completion.is_empty() => {
                                tab.ghost_completion = Some(completion);
                                if is_active_tab {
                                    banner_msg = Some(
                                        "AI inline suggestion ready — Press Tab to accept."
                                            .to_string(),
                                    );
                                }
                            }
                            Ok(_) => {
                                if is_active_tab {
                                    banner_msg =
                                        Some("AI returned an empty inline completion.".to_string());
                                }
                            }
                            Err(err) => {
                                let (prefix, _) = split_sql_at_cursor(&tab.sql, tab.cursor_index);
                                tab.ghost_completion = compute_heuristic_ghost_completion(
                                    prefix,
                                    schema_opt.as_deref(),
                                );
                                if is_active_tab {
                                    banner_msg = Some(format!(
                                        "AI provider unreachable ({err}); using local schema heuristic."
                                    ));
                                }
                            }
                        }
                    }
                    if let Some(msg) = banner_msg {
                        self.status_banner = msg;
                    }
                }
                AsyncEvent::AiErrorFixReady {
                    workspace_id,
                    tab_id,
                    req_id,
                    result,
                } => {
                    let schema = if self.active_workspace_id() == workspace_id {
                        self.schemas.get(&self.active_database).cloned()
                    } else {
                        None
                    };
                    let mut banner_msg: Option<String> = None;
                    if let Some((tab, is_active_tab)) = self.find_tab_mut(workspace_id, &tab_id) {
                        if tab.ai_error_fix_req_id != req_id || tab.last_error.is_none() {
                            continue;
                        }
                        tab.ai_error_fix_loading = false;
                        match result {
                            Ok(Some(mut fix)) => {
                                if super::ai_panel::align_fix_to_tab_sql(&tab.sql, &mut fix) {
                                    tab.ai_error_fix = Some(fix);
                                    if is_active_tab {
                                        banner_msg = Some(
                                            "AI fix ready — Press Tab to apply or Esc to dismiss."
                                                .to_string(),
                                        );
                                    }
                                }
                            }
                            Ok(None) => {}
                            Err(_) => {
                                if let Some(err_msg) = tab.last_error.as_deref()
                                    && let Some(mut fix) =
                                        crate::ai::compute_heuristic_sql_error_fix(
                                            &tab.sql,
                                            err_msg,
                                            schema.as_deref(),
                                        )
                                    && super::ai_panel::align_fix_to_tab_sql(&tab.sql, &mut fix)
                                {
                                    tab.ai_error_fix = Some(fix);
                                    if is_active_tab {
                                        banner_msg = Some(
                                            "AI fix ready (local heuristic) — Press Tab to apply."
                                                .to_string(),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    if let Some(msg) = banner_msg {
                        self.status_banner = msg;
                    }
                }
                AsyncEvent::ChatAiReply(res) => {
                    self.is_chat_loading = false;
                    match res {
                        Ok(msg) => self.chat_messages.push(msg),
                        Err(err) => self.chat_messages.push(ChatMessage {
                            role: "assistant".to_string(),
                            content: format!(
                                "**[AI Provider Error]** {err}\n\nTip: Check **AI Settings** in the top toolbar to configure Ollama, OpenAI, Anthropic, Gemini, or your local CLI (`agy`)."
                            ),
                            extracted_sql: None,
                        }),
                    }
                }
                AsyncEvent::ServerAdminLoaded {
                    workspace_id,
                    status,
                    processes,
                } => {
                    if self.active_workspace_id() != Some(workspace_id) {
                        continue;
                    }
                    self.is_server_admin_loading = false;
                    match status {
                        Ok(metrics) => {
                            let now = std::time::Instant::now();
                            let current_questions = metrics
                                .get("Questions")
                                .and_then(|s| s.parse::<u64>().ok())
                                .unwrap_or(0);
                            let current_threads = metrics
                                .get("Threads_connected")
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(1.0);

                            if let (Some(last_time), Some(last_q)) =
                                (self.last_poll_instant, self.last_questions_count)
                            {
                                let elapsed = now.duration_since(last_time).as_secs_f64();
                                if elapsed > 0.05 {
                                    let delta_q = current_questions.saturating_sub(last_q) as f64;
                                    let qps = delta_q / elapsed;
                                    self.metrics_sample_counter =
                                        self.metrics_sample_counter.saturating_add(1);
                                    let idx = self.metrics_sample_counter as f64;
                                    self.qps_history.push([idx, qps]);
                                    self.threads_history.push([idx, current_threads]);
                                    if self.qps_history.len() > 60 {
                                        self.qps_history.remove(0);
                                        self.threads_history.remove(0);
                                    }
                                }
                            } else {
                                self.metrics_sample_counter = 0;
                                self.qps_history.push([0.0, 0.0]);
                                self.threads_history.push([0.0, current_threads]);
                            }
                            self.last_poll_instant = Some(now);
                            self.last_questions_count = Some(current_questions);
                            self.server_status_metrics = metrics;
                        }
                        Err(e) => self.status_banner = format!("Server status error: {e}"),
                    }
                    match processes {
                        Ok(procs) => self.server_processes = Some(procs),
                        Err(e) => self.status_banner = format!("Process list error: {e}"),
                    }
                }
                AsyncEvent::QueryKilled(res) => match res {
                    Ok(id) => {
                        self.status_banner =
                            format!("Successfully killed query for connection #{id}");
                        self.refresh_server_admin();
                    }
                    Err(e) => self.status_banner = format!("Failed to kill query: {e}"),
                },
                AsyncEvent::TestConnectionResult { req_id, result } => {
                    if req_id == self.test_conn_req_id {
                        self.testing_connection = false;
                        self.test_connection_result = Some(result);
                    }
                }
                AsyncEvent::ServerVariablesLoaded {
                    workspace_id,
                    result,
                } => {
                    if self.active_workspace_id() != Some(workspace_id) {
                        continue;
                    }
                    self.is_loading_variables = false;
                    match result {
                        Ok(vars) => {
                            self.server_variables = vars;
                            self.status_banner =
                                format!("Loaded {} server variables.", self.server_variables.len());
                        }
                        Err(e) => {
                            self.status_banner = format!("Failed to load server variables: {e}");
                        }
                    }
                }
                AsyncEvent::CopilotDeviceCodeReady(res) => {
                    self.is_copilot_authenticating = false;
                    match res {
                        Ok(data) => {
                            self.copilot_auth_status = format!(
                                "One-time code generated: {}. Enter this code at https://github.com/login/device",
                                data.user_code
                            );
                            self.copilot_device_code_data = Some(data);
                        }
                        Err(e) => {
                            self.copilot_auth_status = format!("Failed to get device code: {e}");
                        }
                    }
                }
                AsyncEvent::CopilotPollFinished(res) => {
                    self.is_copilot_authenticating = false;
                    match res {
                        Ok(token) => {
                            self.config.ai.copilot_github_token = token;
                            self.copilot_device_code_data = None;
                            self.copilot_auth_status =
                                "Successfully connected to GitHub Copilot!".to_string();
                            match self.config.save_with_secrets() {
                                Ok(()) => {
                                    self.status_banner =
                                        "GitHub Copilot connected and saved.".to_string();
                                }
                                Err(e) => {
                                    self.status_banner = format!(
                                        "GitHub Copilot connected, but keyring save failed: {e}"
                                    );
                                }
                            }
                        }
                        Err(e) => {
                            if e == "authorization_pending" {
                                self.copilot_auth_status = "Waiting for authorization in browser... Click Check again once approved.".to_string();
                            } else {
                                self.copilot_auth_status =
                                    format!("Authorization check error: {e}");
                            }
                        }
                    }
                }
                AsyncEvent::FkLookupLoaded {
                    workspace_id,
                    key,
                    ref_col,
                    result,
                } => {
                    if self.active_workspace_id() != Some(workspace_id) {
                        continue;
                    }
                    match result {
                        Ok(res) => {
                            let val_idx = res
                                .columns
                                .iter()
                                .position(|c| c.eq_ignore_ascii_case(&ref_col))
                                .unwrap_or(0);
                            let options: Vec<(String, String)> = res
                                .rows
                                .iter()
                                .take(100)
                                .map(|row| {
                                    let pk = row
                                        .get(val_idx)
                                        .map(|c| c.display_text())
                                        .unwrap_or_default();
                                    let preview = row
                                        .iter()
                                        .enumerate()
                                        .filter(|(idx, _)| *idx != val_idx)
                                        .take(2)
                                        .map(|(_, c)| c.display_text())
                                        .filter(|s| !s.is_empty() && s != "NULL")
                                        .collect::<Vec<_>>()
                                        .join(" | ");
                                    let label = if preview.is_empty() {
                                        pk.clone()
                                    } else {
                                        format!("{pk} — {preview}")
                                    };
                                    (pk, label)
                                })
                                .collect();
                            self.fk_lookup_cache.insert(key, options);
                        }
                        Err(e) => {
                            self.status_banner = format!("FK lookup failed for `{key}`: {e}");
                        }
                    }
                }
                AsyncEvent::DataDiffLoaded {
                    left,
                    right,
                    key_col_idx,
                } => {
                    self.data_diff_loading = false;
                    match (left, right) {
                        (Ok(l_res), Ok(r_res)) => {
                            let report = compute_data_diff(&l_res, &r_res, key_col_idx);
                            let sync_sql = crate::data_diff::generate_data_diff_upsert_sql(
                                &self.data_diff_target_table,
                                &report,
                                key_col_idx,
                            );
                            self.status_banner = format!(
                                "Data Diff: {} modified, {} only in source, {} only in target",
                                report.modified_count,
                                report.left_only_count,
                                report.right_only_count
                            );
                            self.data_diff_report = Some(report);
                            self.data_diff_sync_sql = sync_sql;
                        }
                        (Err(e), _) | (_, Err(e)) => {
                            self.status_banner = format!("Data Diff failed: {e}");
                        }
                    }
                }
                AsyncEvent::WorkspaceSchemaLoaded { ws_id, db, schema } => {
                    self.diff_loading_schemas = false;
                    match schema {
                        Ok(s) => {
                            let s = Arc::new(s);
                            let resolved = ws_id.or_else(|| self.active_workspace_id());
                            if resolved == self.active_workspace_id() {
                                self.schemas.insert(db.clone(), Arc::clone(&s));
                            }
                            if let Some(id) = resolved
                                && let Some(ws) =
                                    self.open_workspaces.iter_mut().find(|w| w.id == id)
                            {
                                ws.schemas.insert(db.clone(), s);
                            }
                            if self.show_schema_diff_modal
                                && let (Some(src), Some(tgt)) = (
                                    self.diff_server_schema(
                                        self.diff_source_ws_id,
                                        &self.diff_source_db,
                                    )
                                    .cloned(),
                                    self.diff_server_schema(
                                        self.diff_target_ws_id,
                                        &self.diff_target_db,
                                    )
                                    .cloned(),
                                )
                            {
                                let included = self.diff_included_table_set(&src, &tgt);
                                let tgt_dialect = self.diff_server_dialect(self.diff_target_ws_id);
                                self.current_diff_report =
                                    Some(crate::schema_diff::diff_schemas_with_dialect(
                                        &src,
                                        &tgt,
                                        Some(&included),
                                        tgt_dialect,
                                    ));
                            }
                        }
                        Err(e) => {
                            self.status_banner = format!("Failed to load schema for `{db}`: {e}");
                        }
                    }
                }
                AsyncEvent::BatchDataDiffLoaded { entries } => {
                    self.data_diff_loading = false;
                    let changed_count = entries
                        .iter()
                        .filter(|e| {
                            e.schema_has_diff
                                || e.error.is_some()
                                || e.report.as_ref().is_some_and(|r| {
                                    r.modified_count > 0
                                        || r.left_only_count > 0
                                        || r.right_only_count > 0
                                })
                        })
                        .count();
                    self.status_banner = format!(
                        "Batch Diff complete: {} table(s) compared, {} with schema/data differences.",
                        entries.len(),
                        changed_count
                    );
                    self.data_diff_selected_batch_idx =
                        if entries.is_empty() { None } else { Some(0) };
                    self.data_diff_batch_results = entries;
                }
                AsyncEvent::DbSyncProgress {
                    done,
                    total,
                    current_stmt,
                } => {
                    self.db_sync_progress = Some((done, total, current_stmt));
                }
                AsyncEvent::DbSyncFinished {
                    target_ws_id,
                    target_db,
                    reload_schema,
                    result,
                } => {
                    self.db_sync_running = false;
                    self.db_sync_progress = None;
                    match result {
                        Ok(count) => {
                            self.pending_db_sync = None;
                            self.db_sync_confirm_checked = false;
                            self.status_banner = format!(
                                "Sync completed: executed {count} statement(s) on `{target_db}`."
                            );
                            if reload_schema {
                                self.spawn_load_workspace_schema(target_ws_id, target_db);
                            }
                        }
                        Err(e) => {
                            self.status_banner = format!("Sync failed on `{target_db}`: {e}");
                        }
                    }
                }
                AsyncEvent::SqlDumpLoaded {
                    sql,
                    suggested_name,
                } => {
                    self.dump_is_busy = false;
                    match sql {
                        Ok(content) => {
                            self.dump_preview_sql = content;
                            self.status_banner = format!(
                                "Generated SQL dump ({} bytes) for `{suggested_name}`.",
                                self.dump_preview_sql.len()
                            );
                        }
                        Err(e) => {
                            self.status_banner = format!("SQL Dump generation failed: {e}");
                        }
                    }
                }
                AsyncEvent::SqlDumpImportFinished(res) => {
                    self.dump_is_busy = false;
                    match res {
                        Ok(count) => {
                            self.status_banner = format!(
                                "Successfully executed {count} SQL statements from dump file."
                            );
                            self.reload_active_schema();
                        }
                        Err(e) => {
                            self.status_banner = format!("SQL Dump import failed: {e}");
                        }
                    }
                }
                AsyncEvent::RowDeletesApplied {
                    workspace_id,
                    tab_id,
                    deleted_count,
                } => match deleted_count {
                    Ok(n) => {
                        let is_active_target = if let Some((tab, is_active_tab)) =
                            self.find_tab_mut(workspace_id, &tab_id)
                        {
                            tab.pending_row_deletes.clear();
                            tab.selected_rows.clear();
                            self.active_workspace_id() == workspace_id && is_active_tab
                        } else {
                            false
                        };
                        if self.active_workspace_id() == workspace_id {
                            self.status_banner = format!("Deleted {n} row(s) successfully.");
                        }
                        if is_active_target {
                            self.execute_current_tab_query(None);
                        }
                    }
                    Err(e) => {
                        if self.active_workspace_id() == workspace_id {
                            self.status_banner = format!("Failed to delete rows: {e}");
                        }
                    }
                },
                AsyncEvent::KeepaliveResult {
                    workspace_id,
                    result,
                } => {
                    if self.active_workspace_id() != Some(workspace_id) {
                        continue;
                    }
                    match result {
                        Ok(()) => {
                            self.connection_lost = None;
                        }
                        Err(err) => {
                            self.connection_lost = Some(err.clone());
                            self.status_banner = format!("Connection lost: {err}");
                        }
                    }
                }
                AsyncEvent::Reconnected {
                    workspace_id,
                    result,
                } => match result {
                    Ok((profile_id, session)) => {
                        let is_active = self.active_workspace_id() == Some(workspace_id);
                        if is_active
                            && self.active_profile_id.as_deref() == Some(profile_id.as_str())
                        {
                            self.active_session = Some(session.clone());
                            self.in_transaction = false;
                            self.uncommitted_mutations = 0;
                            self.connection_lost = None;
                            self.last_keepalive_ping = std::time::Instant::now();
                            self.status_banner = "Reconnected.".to_string();
                        }
                        if let Some(ws) = self
                            .open_workspaces
                            .iter_mut()
                            .find(|w| w.id == workspace_id)
                        {
                            ws.session = session;
                            ws.in_transaction = false;
                            ws.uncommitted_mutations = 0;
                        }
                        if is_active
                            && let Some((retry_ws, tab_id, sql, max_rows)) =
                                self.pending_retry_query.take()
                            && retry_ws == Some(workspace_id)
                            && let Some(idx) = self.tabs.iter().position(|t| t.id == tab_id)
                        {
                            self.active_tab_idx = idx;
                            self.execute_sql_with_limit(sql, max_rows);
                        }
                    }
                    Err(err) => {
                        if self.active_workspace_id() == Some(workspace_id) {
                            self.connection_lost = Some(err.clone());
                            self.pending_retry_query = None;
                            self.status_banner = format!("Reconnect failed: {err}");
                        }
                    }
                },
                AsyncEvent::HistoryLoaded(mut records) => {
                    self.history_has_more = records.len() > self.history_limit;
                    records.truncate(self.history_limit);
                    self.history_records = records;
                }
                AsyncEvent::HistoryInserted => {
                    self.history_dirty = true;
                }
                AsyncEvent::HistoryCleared => {
                    self.history_records.clear();
                    self.history_has_more = false;
                    self.status_banner = "Query history cleared.".to_string();
                }
                AsyncEvent::BackupProgress(p) => match p {
                    crate::backup::BackupProgress::Table { name, index, total } => {
                        if let Some(m) = self.backup_modal.as_mut() {
                            m.current_table = name;
                            m.table_index = index;
                            m.table_total = total;
                            m.rows_done = 0;
                        }
                    }
                    crate::backup::BackupProgress::Rows { table, done } => {
                        if let Some(m) = self.backup_modal.as_mut() {
                            m.current_table = table;
                            m.rows_done = done;
                        }
                    }
                    crate::backup::BackupProgress::Done { path, bytes } => {
                        let msg = format!("Backup saved to {} ({bytes} bytes).", path.display());
                        if let Some(m) = self.backup_modal.as_mut() {
                            m.running = false;
                            m.cancel = None;
                            m.status = Some(msg.clone());
                        }
                        self.status_banner = msg;
                    }
                    crate::backup::BackupProgress::Failed(err) => {
                        let msg = format!("Backup failed: {err}");
                        if let Some(m) = self.backup_modal.as_mut() {
                            m.running = false;
                            m.cancel = None;
                            m.status = Some(msg.clone());
                        }
                        self.status_banner = msg;
                    }
                    crate::backup::BackupProgress::Cancelled => {
                        let msg = "Backup cancelled and partial file removed.".to_string();
                        if let Some(m) = self.backup_modal.as_mut() {
                            m.running = false;
                            m.cancel = None;
                            m.status = Some(msg.clone());
                        }
                        self.status_banner = msg;
                    }
                },
                AsyncEvent::RestoreProgress(p) => match p {
                    crate::backup::RestoreProgress::Tick {
                        bytes_done,
                        bytes_total,
                        statements_ok,
                        statements_failed,
                        last_error,
                    } => {
                        if let Some(m) = self.restore_modal.as_mut() {
                            m.bytes_done = bytes_done;
                            m.bytes_total = bytes_total;
                            m.statements_ok = statements_ok;
                            m.statements_failed = statements_failed;
                            if let Some(err) = last_error
                                && m.errors.len() < 100
                            {
                                m.errors.push(err);
                            }
                        }
                    }
                    crate::backup::RestoreProgress::Done {
                        bytes_total,
                        statements_ok,
                        statements_failed,
                    } => {
                        let msg = format!(
                            "SQL file finished: {statements_ok} succeeded, {statements_failed} failed."
                        );
                        if let Some(m) = self.restore_modal.as_mut() {
                            m.running = false;
                            m.cancel = None;
                            m.bytes_done = bytes_total;
                            m.bytes_total = bytes_total;
                            m.statements_ok = statements_ok;
                            m.statements_failed = statements_failed;
                            m.status = Some(msg.clone());
                        }
                        self.status_banner = msg;
                        self.reload_active_schema();
                    }
                    crate::backup::RestoreProgress::Failed(err) => {
                        let msg = format!("Restore failed: {err}");
                        if let Some(m) = self.restore_modal.as_mut() {
                            m.running = false;
                            m.cancel = None;
                            m.status = Some(msg.clone());
                        }
                        self.status_banner = msg;
                    }
                    crate::backup::RestoreProgress::Cancelled {
                        statements_ok,
                        statements_failed,
                    } => {
                        let msg = format!(
                            "Restore cancelled ({statements_ok} ok, {statements_failed} failed)."
                        );
                        if let Some(m) = self.restore_modal.as_mut() {
                            m.running = false;
                            m.cancel = None;
                            m.status = Some(msg.clone());
                        }
                        self.status_banner = msg;
                    }
                },
                AsyncEvent::SlowQueriesLoaded {
                    workspace_id,
                    result,
                } => {
                    if self.active_workspace_id() != Some(workspace_id) {
                        continue;
                    }
                    self.slow_queries_loading = false;
                    match result {
                        Ok((enabled, qr)) => {
                            self.slow_queries_enabled = Some(enabled);
                            self.slow_queries_error = None;
                            if enabled {
                                self.slow_queries_result = Some(qr);
                            } else {
                                self.slow_queries_result = None;
                            }
                        }
                        Err(e) => {
                            self.slow_queries_error = Some(e.clone());
                            self.status_banner = format!("Slow queries load failed: {e}");
                        }
                    }
                }
                AsyncEvent::SlowQueriesReset(res) => match res {
                    Ok(()) => {
                        self.status_banner = "Statement digest statistics reset.".to_string();
                        self.fetch_slow_queries();
                    }
                    Err(e) => {
                        self.status_banner = format!("Reset failed: {e}");
                    }
                },
                AsyncEvent::ObjectDdlLoaded {
                    workspace_id,
                    title,
                    ddl,
                } => {
                    if self.active_workspace_id() != Some(workspace_id) {
                        continue;
                    }
                    match ddl {
                        Ok(sql) => {
                            self.tabs.push(QueryTab::new(title, sql));
                            self.active_tab_idx = self.tabs.len() - 1;
                        }
                        Err(e) => {
                            self.status_banner = format!("Failed to load DDL: {e}");
                        }
                    }
                }
                AsyncEvent::RoutineCallModalReady {
                    workspace_id,
                    db,
                    routine_name,
                    params,
                } => {
                    if self.active_workspace_id() != Some(workspace_id) {
                        continue;
                    }
                    match params {
                        Ok(p) => {
                            let arg_values = vec![String::new(); p.len()];
                            self.routine_call_modal = Some(RoutineCallModalState {
                                db,
                                routine_name,
                                params: p,
                                arg_values,
                            });
                        }
                        Err(e) => {
                            self.status_banner = format!("Failed to load routine parameters: {e}");
                        }
                    }
                }
                AsyncEvent::UsersLoaded {
                    workspace_id,
                    result,
                } => {
                    if self.active_workspace_id() != Some(workspace_id) {
                        continue;
                    }
                    self.users_loading = false;
                    match result {
                        Ok(users) => {
                            self.users_error = None;
                            self.users_list = users;
                            if self.users_list.is_empty() {
                                self.selected_user_idx = None;
                            } else if let Some(idx) = self.selected_user_idx {
                                let clamped = idx.min(self.users_list.len() - 1);
                                if clamped != idx {
                                    self.select_user(clamped);
                                }
                            } else {
                                self.select_user(0);
                            }
                        }
                        Err(e) => {
                            self.users_error = Some(e.clone());
                            self.status_banner = format!("Failed to load users: {e}");
                        }
                    }
                }
                AsyncEvent::UserGrantsLoaded {
                    workspace_id,
                    user,
                    host,
                    grants,
                } => {
                    if self.active_workspace_id() != Some(workspace_id) {
                        continue;
                    }
                    if user == self.user_form_name && host == self.user_form_host {
                        match grants {
                            Ok(g) => {
                                let parsed = crate::db::parse_granted_privileges(&g);
                                self.user_original_privs = parsed.clone();
                                self.user_edited_privs = parsed;
                                self.user_raw_grants = g;
                            }
                            Err(e) => {
                                self.users_error = Some(e.clone());
                            }
                        }
                    }
                }
                AsyncEvent::UserActionFinished(res) => match res {
                    Ok(msg) => {
                        self.status_banner = msg;
                        self.user_new_mode = false;
                        self.user_form_password.clear();
                        self.fetch_users();
                    }
                    Err(e) => {
                        self.users_error = Some(e.clone());
                        self.status_banner = format!("User action failed: {e}");
                    }
                },
                AsyncEvent::Nl2SqlFinished {
                    workspace_id,
                    tab_id,
                    result,
                } => {
                    if let Some((tab, _)) = self.find_tab_mut(workspace_id, &tab_id) {
                        tab.nl2sql_loading = false;
                        match result {
                            Ok(res) => {
                                tab.nl2sql_result = Some(res);
                                tab.nl2sql_error = None;
                            }
                            Err(e) => {
                                tab.nl2sql_error = Some(e);
                            }
                        }
                    }
                }
                AsyncEvent::AiOptimizePlanFinished {
                    workspace_id,
                    tab_id,
                    result,
                } => {
                    if let Some((tab, _)) = self.find_tab_mut(workspace_id, &tab_id) {
                        tab.ai_plan_loading = false;
                        match result {
                            Ok(report) => {
                                tab.ai_plan_report = Some(report);
                                tab.ai_plan_error = None;
                            }
                            Err(e) => {
                                tab.ai_plan_error = Some(e);
                            }
                        }
                    }
                }
                AsyncEvent::MockFkSamplesLoaded {
                    table_name,
                    samples,
                } => {
                    self.mock_gen_loading_fks = false;
                    match samples {
                        Ok(map) => {
                            if let Some(cfg) = self.mock_gen_config.as_mut()
                                && cfg.table_name == table_name
                            {
                                cfg.fk_parent_samples = map;
                            }
                        }
                        Err(e) => {
                            self.status_banner =
                                format!("Failed to sample FK values for `{table_name}`: {e}");
                        }
                    }
                }
            }
        }
    }
}
