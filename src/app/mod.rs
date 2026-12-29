mod actions;
mod admin;
mod ai_panel;
mod chrome;
mod dashboard;
mod editor;
mod events;
mod modals;
mod results;
mod sidebar;
mod state;
mod theme;

pub use state::*;

pub use admin::ServerAdminSubtab;

pub use results::{
    CellInspectorState, ChartType, MultiResultLayout, ResultViewMode, VisualFilterOp,
};

pub use theme::*;

use crate::ai::{
    ChatMessage, CompletionItem, compute_heuristic_ghost_completion, compute_local_completions,
    request_chat_assistant, request_inline_completion,
};
use crate::config::{
    AiProvider, AppConfig, ConnectionProfile, Environment, SavedScratchpad, SavedSnippet, SslMode,
    TrashedConnection,
};
use crate::data_diff::{DataDiffReport, RowDiffStatus, compute_data_diff};
use crate::db::{ActiveSession, CellValue, DatabaseSchema, PendingCellEdit, QueryResult};
use crate::er_diagram::ErCanvasState;
use crate::export::{
    format_column_as_js_array, format_column_as_sql_in, format_rows_as_json,
    format_rows_as_sql_insert, format_rows_as_sql_update, generate_csv_import_sql,
    generate_table_dump_sql, inspect_csv_content, parse_csv_to_batch_insert, save_string_to_path,
    to_csv_string, to_json_string, to_markdown_table, to_sql_inserts,
};
use crate::schema_diff::SchemaDiffReport;
use crate::syntax::{
    apply_limit_to_sql, detect_current_limit, expand_sql_macro_with_cursor, extract_sql_parameters,
    extract_statement_at_cursor, format_sql_pretty, highlight_sql_with_palette,
    is_potentially_destructive, is_write_query, replace_at_cursor, split_sql_at_cursor,
    split_sql_statements, substitute_sql_parameters,
};
use crate::table_designer::{TableDesignerAction, TableDraft};
use chrono::Local;
use egui::{Color32, Key, Modifiers, RichText, Stroke, Ui};
use egui_extras::{Column, TableBuilder};
use egui_plot::{Bar, BarChart, Line, Plot, PlotPoints};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use uuid::Uuid;

pub struct SqlRustyApp {
    rt: Arc<Runtime>,
    tx: EventSender,
    rx: UnboundedReceiver<AsyncEvent>,

    config: AppConfig,
    active_profile_id: Option<String>,
    active_session: Option<Arc<ActiveSession>>,
    connecting_profile_ids: std::collections::HashSet<String>,
    databases: Vec<String>,
    active_database: String,
    schemas: HashMap<String, Arc<DatabaseSchema>>,
    schema_filter: String,

    tabs: Vec<QueryTab>,
    active_tab_idx: usize,

    sidebar_tab: SidebarTab,
    bottom_tab: BottomTab,
    show_ai_panel: bool,
    show_ai_settings_modal: bool,
    show_connection_modal: bool,
    editing_connection: ConnectionProfile,
    table_designer_draft: Option<TableDraft>,
    er_canvas_state: ErCanvasState,
    server_status_metrics: HashMap<String, String>,
    server_processes: Option<QueryResult>,
    is_server_admin_loading: bool,

    chat_messages: Vec<ChatMessage>,
    chat_input: String,
    is_chat_loading: bool,
    is_inline_ai_loading: bool,

    testing_connection: bool,
    test_conn_req_id: u64,
    test_connection_result: Option<Result<String, String>>,

    status_banner: String,

    // Safety & Destructive query protection
    show_safety_modal: bool,
    safety_warning_msg: String,
    pending_safe_sql: String,
    pending_safety_action: Option<PendingSafetyAction>,

    // Schema Diff & Sync modal
    show_schema_diff_modal: bool,
    diff_source_ws_id: Option<Uuid>,
    diff_source_db: String,
    diff_target_ws_id: Option<Uuid>,
    diff_target_db: String,
    diff_excluded_tables: std::collections::HashSet<String>,
    diff_table_filter: String,
    diff_loading_schemas: bool,
    current_diff_report: Option<SchemaDiffReport>,

    // Mock Data Generator modal
    show_mock_data_modal: bool,
    mock_data_target_db: Option<String>,
    mock_data_target_table: Option<String>,
    table_designer_db: Option<String>,
    mock_data_row_count: usize,
    mock_gen_config: Option<crate::mock_gen::MockGenConfig>,
    mock_gen_loading_fks: bool,

    // Saved Queries & History filter
    new_snippet_title: String,
    new_snippet_desc: String,
    new_snippet_db: String,
    show_save_snippet_modal: bool,
    snippet_search_filter: String,
    history_search_filter: String,
    renaming_tab_idx: Option<usize>,
    rename_tab_buffer: String,
    renaming_snippet_id: Option<String>,
    rename_snippet_buffer: String,

    // Live Server Monitoring History
    qps_history: Vec<[f64; 2]>,
    threads_history: Vec<[f64; 2]>,
    metrics_sample_counter: u64,
    last_poll_instant: Option<std::time::Instant>,
    last_questions_count: Option<u64>,

    // Transaction Management
    in_transaction: bool,
    uncommitted_mutations: usize,

    // Cell Inspector
    cell_inspector: Option<CellInspectorState>,

    // CSV Import Wizard
    csv_wizard: Option<CsvImportWizard>,

    // Server Variables
    server_variables: Vec<(String, String)>,
    server_variables_filter: String,
    is_loading_variables: bool,
    server_variables_attempted: bool,
    server_admin_subtab: ServerAdminSubtab,

    // Command Palette (Ctrl+K / Ctrl+P)
    show_command_palette: bool,
    command_palette_query: String,
    command_palette_selected: usize,
    pending_delete_connection: Option<(String, String)>,
    show_connection_trash_modal: bool,

    // Copilot Authentication
    pub copilot_device_code_data: Option<crate::ai::CopilotDeviceCodeResponse>,
    pub copilot_auth_status: String,
    pub is_copilot_authenticating: bool,

    // Scratchpad auto-save
    last_scratchpad_save: std::time::Instant,
    last_scratchpad_hash: u64,

    // Multi-connection workspaces (Workbench-style top tabs)
    open_workspaces: Vec<OpenConnectionWorkspace>,
    active_workspace_idx: Option<usize>,

    // FK Lookup Dropdown cache (key: "ref_table.ref_col")
    fk_lookup_cache: HashMap<String, Vec<(String, String)>>,

    // Data Diff Modal (Table/Environment row comparison)
    show_data_diff_modal: bool,
    data_diff_batch_mode: bool,
    data_diff_source_ws_id: Option<Uuid>,
    data_diff_source_db: String,
    data_diff_source_table: String,
    data_diff_target_ws_id: Option<Uuid>,
    data_diff_target_db: String,
    data_diff_target_table: String,
    data_diff_key_col: usize,
    data_diff_report: Option<DataDiffReport>,
    data_diff_sync_sql: String,
    data_diff_loading: bool,
    data_diff_excluded_tables: std::collections::HashSet<String>,
    data_diff_table_filter: String,
    data_diff_batch_results: Vec<BatchTableDiffEntry>,
    data_diff_selected_batch_idx: Option<usize>,
    data_diff_preset_name: String,
    data_diff_selected_preset_id: Option<String>,
    pending_db_sync: Option<PendingDbSync>,
    db_sync_confirm_checked: bool,
    db_sync_running: bool,
    db_sync_progress: Option<(usize, usize, String)>,

    // SQL Dump Export / Import Modal
    show_sql_dump_modal: bool,
    dump_include_drop: bool,
    dump_include_data: bool,
    dump_selected_tables: std::collections::HashSet<String>,
    dump_preview_sql: String,
    dump_is_busy: bool,

    // Schema Explorer Table Duplicate/Truncate & Table Info Inspector
    table_action_modal: Option<(String, String, String)>, // (db, table_name, new_name_buf)
    table_info_modal: Option<(String, crate::db::TableSchema, usize)>, // (db, schema, subtab)

    // Connection Keepalive & Auto-Reconnect (#13)
    connection_lost: Option<String>,
    last_keepalive_ping: std::time::Instant,
    pending_retry_query: Option<(Option<Uuid>, String, String, Option<usize>)>,
    auto_retry_attempted: bool,

    // SQLite Query History (#15)
    history_store: Option<Arc<crate::history::HistoryStore>>,
    history_records: Vec<crate::history::HistoryRecord>,
    history_filter_current_conn: bool,
    history_filter_database: String,
    history_filter_failed_only: bool,
    history_limit: usize,
    history_has_more: bool,
    history_last_input: Option<std::time::Instant>,
    history_dirty: bool,
    history_confirm_clear: bool,

    // Full Database Backup (#16) & Streaming Restore (#17)
    backup_modal: Option<BackupModalState>,
    restore_modal: Option<RestoreModalState>,

    // Slow Queries (#20)
    slow_queries_enabled: Option<bool>,
    slow_queries_result: Option<QueryResult>,
    slow_queries_loading: bool,
    slow_queries_attempted: bool,
    slow_queries_only_current_db: bool,
    slow_queries_limit: usize,
    slow_queries_confirm_reset: bool,
    slow_queries_error: Option<String>,

    // Routine Call Modal (#35)
    routine_call_modal: Option<RoutineCallModalState>,

    // Users & Privileges (#36)
    users_list: Vec<crate::db::UserInfo>,
    users_loading: bool,
    users_attempted: bool,
    users_error: Option<String>,
    selected_user_idx: Option<usize>,
    user_original_privs: std::collections::HashSet<String>,
    user_edited_privs: std::collections::HashSet<String>,
    user_raw_grants: Vec<String>,
    user_new_mode: bool,
    user_form_name: String,
    user_form_host: String,
    user_form_plugin: String,
    user_form_password: String,
    user_confirm_drop: Option<(String, String)>,

    // UI polish state
    next_tab_number: usize,
    editor_height: f32,
    ai_settings_backup: Option<(
        crate::config::AiConfig,
        crate::config::UiSettings,
        crate::config::QuerySettings,
    )>,
    mock_preview_cache: Option<(u64, String)>,

    // UI Theme & Scale (#26)
    last_applied_theme: Option<(
        egui::Theme,
        crate::config::DarkThemePreset,
        crate::config::UiDensity,
    )>,
    show_sidebar: bool,
    zen_mode: bool,
    dashboard_search: String,
    dashboard_env_filter: Option<Environment>,
    dashboard_favorites_only: bool,

    // Keyboard Shortcuts (#27)
    keymap: crate::shortcuts::Keymap,
    show_shortcuts_modal: bool,
    shortcuts_filter: String,
    rebinding_action: Option<crate::shortcuts::Action>,
    rebind_conflict_msg: Option<String>,

    // Onboarding Tour (#29)
    tour: crate::tour::TourState,

    // Multi-viewport undocking (#41)
    er_undocked: bool,
}

impl SqlRustyApp {
    pub fn new(cc: &eframe::CreationContext<'_>, rt: Arc<Runtime>) -> Self {
        configure_fonts(&cc.egui_ctx);
        let (raw_tx, rx) = unbounded_channel();
        let tx = EventSender::new(raw_tx, cc.egui_ctx.clone());
        let mut config = AppConfig::load();
        crate::apply_locale(&config.ui.language);
        let has_existing_activity = !config.history.is_empty()
            || !config.scratchpads.is_empty()
            || config.connections.len() > 2;
        let history_store = match crate::history::HistoryStore::open(&AppConfig::history_db_path())
        {
            Ok(store) => {
                if !config.history.is_empty() {
                    for old in config.history.drain(..) {
                        let _ = store.insert(&crate::history::HistoryRecord {
                            id: 0,
                            ts: old.timestamp,
                            profile_id: String::new(),
                            profile_name: "(imported)".to_string(),
                            database: old.database,
                            sql: old.sql,
                            duration_ms: old.duration_ms,
                            row_count: old.row_count as u64,
                            success: old.success,
                            error: None,
                        });
                    }
                    let _ = config.save_preferences();
                }
                let _ = store.prune(config.query.history_retention);
                Some(Arc::new(store))
            }
            Err(e) => {
                tracing::warn!("Failed to open SQLite history store: {e}");
                None
            }
        };

        let restored_tabs: Vec<QueryTab> = if !config.scratchpads.is_empty() {
            config
                .scratchpads
                .iter()
                .map(|sp| {
                    let mut t = QueryTab::new(&sp.title, &sp.sql);
                    if let Some(p) = &sp.file_path {
                        t.file_path = Some(std::path::PathBuf::from(p));
                    }
                    t
                })
                .collect()
        } else {
            vec![QueryTab::new("Query 1", "")]
        };

        let keymap = crate::shortcuts::Keymap::from_overrides(&config.keybindings);
        if !config.onboarding_completed && has_existing_activity {
            config.onboarding_completed = true;
            let _ = config.save_preferences();
        }
        let tour = crate::tour::TourState {
            show_welcome: !config.onboarding_completed,
            ..Default::default()
        };

        Self {
            rt,
            tx,
            rx,
            config,
            active_profile_id: None,
            active_session: None,
            connecting_profile_ids: std::collections::HashSet::new(),
            databases: Vec::new(),
            active_database: String::new(),
            schemas: HashMap::new(),
            schema_filter: String::new(),
            tabs: restored_tabs,
            active_tab_idx: 0,
            sidebar_tab: SidebarTab::Connections,
            bottom_tab: BottomTab::ResultsGrid,
            show_ai_panel: true,
            show_ai_settings_modal: false,
            show_connection_modal: false,
            editing_connection: ConnectionProfile::default(),
            table_designer_draft: None,
            er_canvas_state: ErCanvasState::default(),
            server_status_metrics: HashMap::new(),
            server_processes: None,
            is_server_admin_loading: false,
            chat_messages: vec![ChatMessage {
                role: "assistant".to_string(),
                content: "Welcome to **SQL-Rusty**!\n\nSelect a server connection from the central dashboard or the 'Servers' sidebar tab to begin.".to_string(),
                extracted_sql: None,
            }],
            chat_input: String::new(),
            is_chat_loading: false,
            is_inline_ai_loading: false,
            testing_connection: false,
            test_conn_req_id: 0,
            test_connection_result: None,
            status_banner: "Ready — Select a connection to begin.".to_string(),

            show_safety_modal: false,
            safety_warning_msg: String::new(),
            pending_safe_sql: String::new(),
            pending_safety_action: None,

            show_schema_diff_modal: false,
            diff_source_ws_id: None,
            diff_source_db: String::new(),
            diff_target_ws_id: None,
            diff_target_db: String::new(),
            diff_excluded_tables: std::collections::HashSet::new(),
            diff_table_filter: String::new(),
            diff_loading_schemas: false,
            current_diff_report: None,

            show_mock_data_modal: false,
            mock_data_target_db: None,
            mock_data_target_table: None,
            table_designer_db: None,
            mock_data_row_count: 25,
            mock_gen_config: None,
            mock_gen_loading_fks: false,

            new_snippet_title: String::new(),
            new_snippet_desc: String::new(),
            new_snippet_db: String::new(),
            show_save_snippet_modal: false,
            snippet_search_filter: String::new(),
            history_search_filter: String::new(),
            renaming_tab_idx: None,
            rename_tab_buffer: String::new(),
            renaming_snippet_id: None,
            rename_snippet_buffer: String::new(),

            qps_history: Vec::new(),
            threads_history: Vec::new(),
            metrics_sample_counter: 0,
            last_applied_theme: None,
            show_sidebar: true,
            zen_mode: false,
            dashboard_search: String::new(),
            dashboard_env_filter: None,
            dashboard_favorites_only: false,
            keymap,
            show_shortcuts_modal: false,
            shortcuts_filter: String::new(),
            rebinding_action: None,
            rebind_conflict_msg: None,
            tour,
            er_undocked: false,
            last_poll_instant: None,
            last_questions_count: None,

            in_transaction: false,
            uncommitted_mutations: 0,
            cell_inspector: None,
            csv_wizard: None,
            server_variables: Vec::new(),
            server_variables_filter: String::new(),
            is_loading_variables: false,
            server_variables_attempted: false,
            server_admin_subtab: ServerAdminSubtab::OverviewAndMetrics,
            show_command_palette: false,
            command_palette_query: String::new(),
            command_palette_selected: 0,
            pending_delete_connection: None,
            show_connection_trash_modal: false,
            copilot_device_code_data: None,
            copilot_auth_status: String::new(),
            is_copilot_authenticating: false,
            last_scratchpad_save: std::time::Instant::now(),
            last_scratchpad_hash: 0,
            open_workspaces: Vec::new(),
            active_workspace_idx: None,
            fk_lookup_cache: HashMap::new(),
            show_data_diff_modal: false,
            data_diff_batch_mode: false,
            data_diff_source_ws_id: None,
            data_diff_source_db: String::new(),
            data_diff_source_table: String::new(),
            data_diff_target_ws_id: None,
            data_diff_target_db: String::new(),
            data_diff_target_table: String::new(),
            data_diff_key_col: 0,
            data_diff_report: None,
            data_diff_sync_sql: String::new(),
            data_diff_loading: false,
            data_diff_excluded_tables: std::collections::HashSet::new(),
            data_diff_table_filter: String::new(),
            data_diff_batch_results: Vec::new(),
            data_diff_selected_batch_idx: None,
            data_diff_preset_name: String::new(),
            data_diff_selected_preset_id: None,
            pending_db_sync: None,
            db_sync_confirm_checked: false,
            db_sync_running: false,
            db_sync_progress: None,
            show_sql_dump_modal: false,
            dump_include_drop: true,
            dump_include_data: true,
            dump_selected_tables: std::collections::HashSet::new(),
            dump_preview_sql: String::new(),
            dump_is_busy: false,
            table_action_modal: None,
            table_info_modal: None,
            connection_lost: None,
            last_keepalive_ping: std::time::Instant::now(),
            pending_retry_query: None,
            auto_retry_attempted: false,
            history_store,
            history_records: Vec::new(),
            history_filter_current_conn: false,
            history_filter_database: String::new(),
            history_filter_failed_only: false,
            history_limit: 100,
            history_has_more: false,
            history_last_input: None,
            history_dirty: true,
            history_confirm_clear: false,
            backup_modal: None,
            restore_modal: None,
            slow_queries_enabled: None,
            slow_queries_result: None,
            slow_queries_loading: false,
            slow_queries_attempted: false,
            slow_queries_only_current_db: false,
            slow_queries_limit: 50,
            slow_queries_confirm_reset: false,
            slow_queries_error: None,
            routine_call_modal: None,
            users_list: Vec::new(),
            users_loading: false,
            users_attempted: false,
            users_error: None,
            selected_user_idx: None,
            user_original_privs: std::collections::HashSet::new(),
            user_edited_privs: std::collections::HashSet::new(),
            user_raw_grants: Vec::new(),
            user_new_mode: false,
            user_form_name: String::new(),
            user_form_host: "%".to_string(),
            user_form_plugin: "caching_sha2_password".to_string(),
            user_form_password: String::new(),
            user_confirm_drop: None,
            next_tab_number: 2,
            editor_height: 240.0,
            ai_settings_backup: None,
            mock_preview_cache: None,
        }
    }
}

impl eframe::App for SqlRustyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.tour.anchor_rects = [None; 5];
        self.apply_ui_theme_and_scale(ui.ctx());
        self.process_async_events();

        // Debounced SQLite History Refresh (200ms)
        if self.history_dirty {
            if self
                .history_last_input
                .map(|t| t.elapsed().as_millis() >= 200)
                .unwrap_or(true)
            {
                self.history_dirty = false;
                self.history_last_input = None;
                self.refresh_history();
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(50));
            }
        }

        // Periodic Connection Keepalive Ping (every 60 seconds)
        if let Some(ws_id) = self.active_workspace_id()
            && self.connection_lost.is_none()
            && self.last_keepalive_ping.elapsed().as_secs() >= 60
        {
            self.last_keepalive_ping = std::time::Instant::now();
            if let Some(session) = self.active_session.clone() {
                let tx = self.tx.clone();
                self.rt.spawn(async move {
                    let result = session.ping().await.map_err(|e| format!("{e:#}"));
                    let _ = tx.send(AsyncEvent::KeepaliveResult {
                        workspace_id: ws_id,
                        result,
                    });
                });
            }
        }

        // Periodic Scratchpad Auto-Save (every 5 seconds, only when tabs actually changed)
        if self.last_scratchpad_save.elapsed().as_secs() >= 5 {
            self.last_scratchpad_save = std::time::Instant::now();
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            self.tabs.len().hash(&mut hasher);
            for t in &self.tabs {
                t.title.hash(&mut hasher);
                t.sql.hash(&mut hasher);
                t.file_path.hash(&mut hasher);
            }
            let current_hash = hasher.finish();
            if current_hash != self.last_scratchpad_hash {
                self.last_scratchpad_hash = current_hash;
                self.config.scratchpads = self
                    .tabs
                    .iter()
                    .map(|t| SavedScratchpad {
                        title: t.title.clone(),
                        sql: t.sql.clone(),
                        file_path: t
                            .file_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned()),
                    })
                    .collect();
                let _ = self.config.save_preferences();
            }
        }

        // Global UI zoom shortcuts (Ctrl++/Ctrl+=/Ctrl+-/Ctrl+0) — scale entire app
        let is_modal_open = self.is_any_modal_open();
        let is_rebinding = self.rebinding_action.is_some();
        if !is_rebinding {
            let mut zoom_delta: Option<f32> = None;
            let mut zoom_reset = false;
            ui.ctx().input_mut(|i| {
                if self.keymap.consume(i, crate::shortcuts::Action::ZoomIn)
                    || i.consume_key(Modifiers::COMMAND, Key::Plus)
                    || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Equals)
                    || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Plus)
                {
                    zoom_delta = Some(0.1);
                } else if self.keymap.consume(i, crate::shortcuts::Action::ZoomOut)
                    || i.consume_key(Modifiers::COMMAND, Key::Minus)
                {
                    zoom_delta = Some(-0.1);
                } else if self.keymap.consume(i, crate::shortcuts::Action::ZoomReset) {
                    zoom_reset = true;
                }
            });
            if zoom_reset {
                self.config.ui.ui_scale = 1.0;
                let _ = self.config.save_preferences();
                self.status_banner = "UI Zoom: 100%".to_string();
            } else if let Some(delta) = zoom_delta {
                let next = ((self.config.ui.ui_scale + delta) * 10.0).round() / 10.0;
                self.config.ui.ui_scale = next.clamp(0.75, 2.0);
                let _ = self.config.save_preferences();
                self.status_banner = format!("UI Zoom: {:.0}%", self.config.ui.ui_scale * 100.0);
            }
        }

        // Global keyboard shortcuts (#27)
        if !is_modal_open && !is_rebinding {
            let mut global_run_stmt = false;
            let mut global_run_query = false;
            let mut global_format_sql = false;
            let mut toggle_palette = false;
            let mut toggle_shortcuts = false;
            let mut toggle_sidebar = false;

            ui.ctx().input_mut(|i| {
                if i.consume_key(Modifiers::COMMAND, Key::B) {
                    toggle_sidebar = true;
                } else if self
                    .keymap
                    .consume(i, crate::shortcuts::Action::ShortcutsHelp)
                {
                    toggle_shortcuts = true;
                } else if self
                    .keymap
                    .consume(i, crate::shortcuts::Action::CommandPalette)
                    || i.consume_key(Modifiers::COMMAND, Key::P)
                {
                    toggle_palette = true;
                } else if self
                    .keymap
                    .consume(i, crate::shortcuts::Action::RunStatement)
                    || i.consume_key(Modifiers::SHIFT, Key::F5)
                {
                    global_run_stmt = true;
                } else if self.keymap.consume(i, crate::shortcuts::Action::RunQuery)
                    || i.consume_key(Modifiers::NONE, Key::F5)
                {
                    global_run_query = true;
                } else if self.keymap.consume(i, crate::shortcuts::Action::FormatSql) {
                    global_format_sql = true;
                }
            });

            if toggle_sidebar {
                self.show_sidebar = !self.show_sidebar;
                if self.show_sidebar {
                    self.zen_mode = false;
                }
            } else if toggle_shortcuts {
                self.show_shortcuts_modal = !self.show_shortcuts_modal;
                self.rebinding_action = None;
                self.rebind_conflict_msg = None;
            } else if toggle_palette {
                self.show_command_palette = !self.show_command_palette;
                self.command_palette_query.clear();
                self.command_palette_selected = 0;
            } else if global_run_stmt {
                self.execute_current_statement();
            } else if global_run_query {
                self.execute_current_tab_query(None);
            } else if global_format_sql && let Some(tab) = self.tabs.get_mut(self.active_tab_idx) {
                tab.sql = format_sql_pretty(&tab.sql);
                tab.mark_sql_mutated();
                let label = self.keymap.label(crate::shortcuts::Action::FormatSql);
                self.status_banner = format!("Formatted SQL query ({label}).");
            }
        }

        // Keep UI repainting smoothly while any query is running (live elapsed timer + spinner)
        if self.tabs.iter().any(|t| t.is_running) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(80));
        }

        let ai_triggered = if !is_modal_open && !is_rebinding {
            ui.ctx().input_mut(|i| {
                let is_ctrl = i.modifiers.ctrl || i.modifiers.command;
                let has_space_press = i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: Key::Space,
                            pressed: true,
                            ..
                        }
                    )
                });
                if is_ctrl && has_space_press {
                    i.events.retain(|e| {
                        !matches!(
                            e,
                            egui::Event::Key {
                                key: Key::Space,
                                pressed: true,
                                ..
                            }
                        )
                    });
                    true
                } else {
                    false
                }
            })
        } else {
            false
        };
        if ai_triggered {
            self.trigger_inline_ai_completion();
        }

        // Debounced automatic inline AI completion (new edits supersede in-flight requests via inline_req_id)
        if !is_modal_open
            && let Some(tab) = self.tabs.get_mut(self.active_tab_idx)
            && let Some(instant) = tab.last_edit_instant
        {
            if !self.config.ai.enable_inline_autocomplete {
                tab.last_edit_instant = None;
            } else {
                let debounce = std::time::Duration::from_millis(
                    self.config.ai.autocomplete_debounce_ms.max(50),
                );
                if instant.elapsed() >= debounce {
                    tab.last_edit_instant = None;
                    self.trigger_inline_ai_completion();
                } else {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(40));
                }
            }
        }

        // #8 Environment Color Strip across the entire top of the window
        if let Some(prof) = self
            .active_profile_id
            .as_ref()
            .and_then(|id| self.config.connections.iter().find(|c| &c.id == id))
        {
            let (r, g, b) = prof.environment.color_rgb();
            egui::Panel::top("env_color_strip")
                .exact_size(4.0)
                .frame(egui::Frame::NONE.fill(Color32::from_rgb(r, g, b)))
                .show(ui, |_ui| {});
        }

        if !self.zen_mode {
            self.render_open_connections_bar(ui);
        }
        self.render_top_toolbar(ui);
        self.render_bottom_status_bar(ui);
        if self.show_sidebar && !self.zen_mode {
            self.render_left_sidebar(ui);
        }
        if self.show_ai_panel && !self.zen_mode {
            self.render_right_ai_panel(ui);
        }
        self.render_central_workspace(ui);

        let ctx = ui.ctx().clone();
        self.render_connection_modal(&ctx);
        self.render_ai_settings_modal(&ctx);
        self.render_table_designer_modal(&ctx);
        self.render_safety_modal(&ctx);
        self.render_schema_diff_modal(&ctx);
        self.render_mock_data_modal(&ctx);
        self.render_save_snippet_modal(&ctx);
        self.render_cell_inspector_modal(&ctx);
        self.render_csv_import_modal(&ctx);
        self.render_command_palette_modal(&ctx);
        self.render_delete_connection_confirm_modal(&ctx);
        self.render_connection_trash_modal(&ctx);
        self.render_data_diff_modal(&ctx);
        self.render_db_sync_confirm_modal(&ctx);
        self.render_sql_dump_modal(&ctx);
        self.render_shortcuts_modal(&ctx);
        self.render_onboarding_overlay(&ctx);
        self.render_detached_viewports(&ctx);
        self.render_table_action_modal(&ctx);
        self.render_table_info_modal(&ctx);
        self.render_backup_modal(&ctx);
        self.render_restore_modal(&ctx);
        self.render_routine_call_modal(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Persist latest scratchpads without touching the OS keyring on exit
        self.config.scratchpads = self
            .tabs
            .iter()
            .map(|t| SavedScratchpad {
                title: t.title.clone(),
                sql: t.sql.clone(),
                file_path: t
                    .file_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
            })
            .collect();
        let _ = self.config.save_preferences();

        // Cancel any in-flight queries and background backup/restore jobs
        for tab in &mut self.tabs {
            if let Some(handle) = tab.task_abort_handle.take() {
                handle.abort();
            }
        }
        for ws in &mut self.open_workspaces {
            for tab in &mut ws.tabs {
                if let Some(handle) = tab.task_abort_handle.take() {
                    handle.abort();
                }
            }
        }
        if let Some(m) = self.backup_modal.as_ref()
            && let Some(cancel) = m.cancel.as_ref()
        {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(m) = self.restore_modal.as_ref()
            && let Some(cancel) = m.cancel.as_ref()
        {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl SqlRustyApp {
    pub(crate) fn active_workspace_id(&self) -> Option<Uuid> {
        self.active_workspace_idx
            .and_then(|idx| self.open_workspaces.get(idx))
            .map(|ws| ws.id)
    }

    pub(crate) fn next_query_tab_title_prefix(&mut self, prefix: &str) -> String {
        loop {
            let n = self.next_tab_number;
            self.next_tab_number = self.next_tab_number.saturating_add(1);
            let candidate = format!("{prefix} {n}");
            if !self.tabs.iter().any(|t| t.title == candidate) {
                return candidate;
            }
        }
    }

    pub(crate) fn find_tab_mut(
        &mut self,
        workspace_id: Option<Uuid>,
        tab_id: &str,
    ) -> Option<(&mut QueryTab, bool)> {
        let active_ws_id = self.active_workspace_id();
        if workspace_id == active_ws_id {
            let active_tab_idx = self.active_tab_idx;
            if let Some((idx, tab)) = self
                .tabs
                .iter_mut()
                .enumerate()
                .find(|(_, t)| t.id == tab_id)
            {
                return Some((tab, idx == active_tab_idx));
            }
        }
        if let Some(ws_id) = workspace_id
            && let Some(ws) = self.open_workspaces.iter_mut().find(|w| w.id == ws_id)
            && let Some(tab) = ws.tabs.iter_mut().find(|t| t.id == tab_id)
        {
            return Some((tab, false));
        }
        None
    }

    pub(crate) fn reset_transient_session_state(&mut self) {
        self.server_status_metrics.clear();
        self.server_processes = None;
        self.is_server_admin_loading = false;
        self.qps_history.clear();
        self.threads_history.clear();
        self.metrics_sample_counter = 0;
        self.last_poll_instant = None;
        self.last_questions_count = None;
        self.server_variables.clear();
        self.server_variables_filter.clear();
        self.is_loading_variables = false;
        self.server_variables_attempted = false;
        self.slow_queries_enabled = None;
        self.slow_queries_result = None;
        self.slow_queries_loading = false;
        self.slow_queries_attempted = false;
        self.slow_queries_confirm_reset = false;
        self.slow_queries_error = None;
        self.users_list.clear();
        self.users_loading = false;
        self.users_attempted = false;
        self.users_error = None;
        self.selected_user_idx = None;
        self.user_original_privs.clear();
        self.user_edited_privs.clear();
        self.user_raw_grants.clear();
        self.user_new_mode = false;
        self.user_form_name.clear();
        self.user_form_host = "%".to_string();
        self.user_form_plugin = "caching_sha2_password".to_string();
        self.user_form_password.clear();
        self.user_confirm_drop = None;
        self.mock_preview_cache = None;
        self.connection_lost = None;
        self.pending_retry_query = None;
        self.auto_retry_attempted = false;
        self.fk_lookup_cache.clear();
        self.show_safety_modal = false;
        self.safety_warning_msg.clear();
        self.pending_safe_sql.clear();
        self.pending_safety_action = None;
        self.table_designer_draft = None;
        self.table_designer_db = None;
        self.table_action_modal = None;
        self.table_info_modal = None;
        self.routine_call_modal = None;
        self.mock_gen_config = None;
        self.mock_gen_loading_fks = false;
        self.mock_data_target_db = None;
        self.mock_data_target_table = None;
        self.show_mock_data_modal = false;
        self.dump_preview_sql.clear();
        self.dump_selected_tables.clear();
        self.dump_is_busy = false;
        self.show_sql_dump_modal = false;
        self.renaming_tab_idx = None;
        self.rename_tab_buffer.clear();
        self.cell_inspector = None;
    }

    pub(crate) fn is_any_modal_open(&self) -> bool {
        self.show_connection_modal
            || self.show_ai_settings_modal
            || self.show_shortcuts_modal
            || self.table_designer_draft.is_some()
            || self.show_safety_modal
            || self.show_schema_diff_modal
            || self.show_mock_data_modal
            || self.show_save_snippet_modal
            || self.cell_inspector.is_some()
            || self.csv_wizard.is_some()
            || self.show_command_palette
            || self.pending_delete_connection.is_some()
            || self.show_connection_trash_modal
            || self.show_data_diff_modal
            || self.pending_db_sync.is_some()
            || self.show_sql_dump_modal
            || self.table_action_modal.is_some()
            || self.table_info_modal.is_some()
            || self.backup_modal.is_some()
            || self.restore_modal.is_some()
            || self.routine_call_modal.is_some()
            || self.tour.show_welcome
    }
}
