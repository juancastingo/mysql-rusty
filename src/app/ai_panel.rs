use super::*;

impl MysqlRustyApp {
    pub(crate) fn trigger_inline_ai_completion(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active_tab_idx) else {
            return;
        };
        tab.inline_req_id += 1;
        let req_id = tab.inline_req_id;
        let tab_id = tab.id.clone();
        let (sql_prefix, sql_suffix) = {
            let (p, s) = split_sql_at_cursor(&tab.sql, tab.cursor_index);
            (p.to_string(), s.to_string())
        };

        // Opción 1: Local Schema Native runs in 0ms without async network spawning
        if self.config.ai.provider == AiProvider::LocalSchema {
            let schema = self.schemas.get(&self.active_database).map(|s| s.as_ref());
            tab.ghost_completion = compute_heuristic_ghost_completion(&sql_prefix, schema);
            return;
        }

        let ddl = self
            .schemas
            .get(&self.active_database)
            .map(|s| s.to_pruned_ai_ddl_context(&sql_prefix))
            .unwrap_or_default();
        let dialect = self
            .active_session
            .as_ref()
            .map(|s| s.dialect())
            .unwrap_or(crate::dialect::Dialect::MySql);
        let ai_cfg = self.config.ai.clone();
        let tx = self.tx.clone();
        let workspace_id = self.active_workspace_id();

        self.is_inline_ai_loading = true;
        self.status_banner = format!(
            "Requesting inline SQL completion from {}...",
            ai_cfg.provider.label()
        );

        self.rt.spawn(async move {
            let res = request_inline_completion(&ai_cfg, dialect, &sql_prefix, &sql_suffix, &ddl)
                .await
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncEvent::InlineAiCompletion {
                workspace_id,
                tab_id,
                req_id,
                result: res,
            });
        });
    }

    pub(crate) fn trigger_ai_error_fix(&mut self, tab_id: &str, err_msg: &str) {
        if !self.config.ai.enable_auto_error_fix {
            return;
        }
        let workspace_id = self.active_workspace_id();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        let failed_sql = tab
            .last_executed_sql
            .as_deref()
            .filter(|s| !s.trim().is_empty() && tab.sql.contains(s))
            .unwrap_or(&tab.sql)
            .to_string();
        if failed_sql.trim().is_empty() {
            return;
        }

        tab.ai_error_fix_req_id = tab.ai_error_fix_req_id.wrapping_add(1);
        let req_id = tab.ai_error_fix_req_id;
        tab.ai_error_fix = None;

        let schema = self.schemas.get(&self.active_database).cloned();
        if self.config.ai.provider == AiProvider::LocalSchema {
            if let Some(mut fix) =
                crate::ai::compute_heuristic_sql_error_fix(&failed_sql, err_msg, schema.as_deref())
                && align_fix_to_tab_sql(&tab.sql, &mut fix)
            {
                tab.ai_error_fix = Some(fix);
                self.status_banner =
                    "AI fix ready — Press Tab to apply or Esc to dismiss.".to_string();
            }
            return;
        }

        tab.ai_error_fix_loading = true;
        let ddl = schema
            .as_ref()
            .map(|s| s.to_pruned_ai_ddl_context(&failed_sql))
            .unwrap_or_default();
        let dialect = self
            .active_session
            .as_ref()
            .map(|s| s.dialect().display_name())
            .unwrap_or("MySQL")
            .to_string();
        let ai_cfg = self.config.ai.clone();
        let tx = self.tx.clone();
        let tab_id_owned = tab_id.to_string();
        let err_owned = err_msg.to_string();

        self.rt.spawn(async move {
            let res = crate::ai::request_sql_error_fix(
                &ai_cfg,
                &dialect,
                &failed_sql,
                &err_owned,
                &ddl,
                schema.as_deref(),
            )
            .await
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncEvent::AiErrorFixReady {
                workspace_id,
                tab_id: tab_id_owned,
                req_id,
                result: res,
            });
        });
    }

    pub(crate) fn send_chat_prompt(&mut self, custom_prompt: Option<String>) {
        let prompt = custom_prompt.unwrap_or_else(|| self.chat_input.trim().to_string());
        if prompt.is_empty() {
            return;
        }
        self.chat_input.clear();
        self.chat_messages.push(ChatMessage {
            role: "user".to_string(),
            content: prompt.clone(),
            extracted_sql: None,
        });
        self.is_chat_loading = true;

        let current_sql = self
            .tabs
            .get(self.active_tab_idx)
            .map(|t| t.sql.clone())
            .unwrap_or_default();
        let dialect = self
            .active_session
            .as_ref()
            .map(|s| s.dialect())
            .unwrap_or(crate::dialect::Dialect::MySql);
        let ddl = if self.config.ai.include_schema_context {
            self.schemas
                .get(&self.active_database)
                .map(|s| s.to_ai_ddl_context())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let ai_cfg = self.config.ai.clone();
        let tx = self.tx.clone();

        self.rt.spawn(async move {
            let res = request_chat_assistant(&ai_cfg, dialect, &prompt, &current_sql, &ddl)
                .await
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncEvent::ChatAiReply(res));
        });
    }

    pub(crate) fn render_right_ai_panel(&mut self, ui: &mut egui::Ui) {
        let pal = self.effective_palette(ui.ctx());
        let active_dialect = self
            .active_session
            .as_ref()
            .map(|s| s.dialect())
            .unwrap_or(crate::dialect::Dialect::MySql);
        egui::Panel::right("ai_assistant_panel")
            .default_size(340.0)
            .size_range(260.0..=520.0)
            .show(ui, |ui| {
                self.tour
                    .set_anchor(crate::tour::TourAnchor::AiPanel, ui.max_rect());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("AI SQL Copilot").color(pal.purple).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Configure").clicked() {
                            self.show_ai_settings_modal = true;
                        }
                        if !self.chat_messages.is_empty()
                            && ui
                                .small_button("Clear")
                                .on_hover_text("Clear conversation history")
                                .clicked()
                        {
                            self.chat_messages.clear();
                        }
                    });
                });
                ui.label(
                    RichText::new(format!("Active Engine: {}", self.config.ai.provider.label()))
                        .small()
                        .color(pal.muted_text),
                );
                if ui
                    .checkbox(
                        &mut self.config.ai.include_schema_context,
                        "Include active schema DDL context",
                    )
                    .changed()
                {
                    let _ = self.config.save_preferences();
                }
                ui.separator();

                // Quick AI actions adapted to active dialect & schema
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Explain Current Query").clicked() {
                        self.send_chat_prompt(Some(
                            "Explain how the current SQL query works and whether any indexes can speed it up.".to_string(),
                        ));
                    }
                    if ui.small_button("Suggest Indexes").clicked() {
                        let dname = active_dialect.display_name();
                        self.send_chat_prompt(Some(format!(
                            "Rewrite the current SQL query for maximum performance in {dname} and provide CREATE INDEX statements if helpful."
                        )));
                    }
                    if ui.small_button("Summary Report").clicked() {
                        let dname = active_dialect.display_name();
                        let tables: Vec<String> = self
                            .schemas
                            .get(&self.active_database)
                            .map(|s| s.tables.iter().take(3).map(|t| t.name.clone()).collect())
                            .unwrap_or_default();
                        let prompt = if tables.is_empty() {
                            format!("Write a concise {dname} analytical summary query using the active database schema.")
                        } else {
                            format!(
                                "Write a concise {dname} analytical summary query using {} (joining via foreign keys if present) to highlight top records and key metrics.",
                                tables.join(", ")
                            )
                        };
                        self.send_chat_prompt(Some(prompt));
                    }
                });
                ui.separator();

                let mut sql_to_insert: Option<(String, bool)> = None;
                let available_height = (ui.available_height() - 95.0).max(120.0);

                egui::ScrollArea::vertical()
                    .id_salt("ai_chat_scroll")
                    .max_height(available_height)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.chat_messages.is_empty() && !self.is_chat_loading {
                            ui.add_space(28.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("Ask AI Copilot about your SQL or schema")
                                        .strong()
                                        .color(pal.text_secondary),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("Use a quick action above or type a question below.")
                                        .small()
                                        .color(pal.muted_text),
                                );
                            });
                        }

                        for msg in &self.chat_messages {
                            let is_user = msg.role == "user";
                            let (bg, border) = if is_user {
                                (pal.accent_bg, pal.border_active)
                            } else {
                                (pal.card_bg, pal.card_border)
                            };
                            egui::Frame::new()
                                .fill(bg)
                                .stroke(Stroke::new(1.0, border))
                                .corner_radius(egui::CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        RichText::new(if is_user { "You" } else { "AI Copilot" })
                                            .strong()
                                            .small()
                                            .color(if is_user {
                                                pal.accent_text
                                            } else {
                                                pal.purple
                                            }),
                                    );
                                    ui.add_space(2.0);
                                    ui.label(RichText::new(&msg.content).color(pal.text_primary));
                                    if let Some(sql_block) = &msg.extracted_sql {
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            if ui.small_button("Insert into Editor").clicked() {
                                                sql_to_insert = Some((sql_block.clone(), false));
                                            }
                                            if ui.small_button("Insert & Run").clicked() {
                                                sql_to_insert = Some((sql_block.clone(), true));
                                            }
                                        });
                                    }
                                });
                            ui.add_space(6.0);
                        }
                        if self.is_chat_loading {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new("Generating SQL response...")
                                        .italics()
                                        .color(pal.muted_text),
                                );
                            });
                        }
                    });

                if let Some((sql, run_now)) = sql_to_insert {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab_idx) {
                        tab.sql = sql;
                        tab.selected_sql = None;
                        tab.cursor_index = tab.sql.chars().count();
                        tab.mark_sql_mutated();
                    }
                    if run_now {
                        self.execute_current_tab_query(None);
                    }
                }

                ui.separator();
                let can_send = !self.chat_input.trim().is_empty() && !self.is_chat_loading;
                let chat_input_id = egui::Id::unique("ai_chat_input_box");
                let enter_send = can_send
                    && ui.memory(|m| m.has_focus(chat_input_id))
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.chat_input)
                            .id(chat_input_id)
                            .desired_rows(2)
                            .desired_width((ui.available_width() - 68.0).max(120.0))
                            .hint_text("Ask in natural language (Enter sends, Shift+Enter newline)..."),
                    );
                    if enter_send
                        || ui
                            .add_enabled(can_send, pal.primary_button("Send"))
                            .clicked()
                    {
                        self.send_chat_prompt(None);
                    }
                });
            });
    }
}

pub(crate) fn align_fix_to_tab_sql(
    tab_sql: &str,
    fix: &mut crate::ai::SqlErrorFixSuggestion,
) -> bool {
    if tab_sql == fix.original_sql {
        fix.replace_byte_range = None;
        return true;
    }
    if let Some(base) = tab_sql.find(&fix.original_sql) {
        let end = base + fix.original_sql.len();
        for r in &mut fix.strike_ranges {
            r.start += base;
            r.end += base;
        }
        fix.replace_byte_range = Some(base..end);
        return true;
    }
    false
}

pub(crate) fn apply_ai_error_fix(tab: &mut QueryTab) -> Option<usize> {
    let fix = tab.ai_error_fix.take()?;
    tab.ai_error_fix_loading = false;
    let new_cursor = if let Some(range) = fix.replace_byte_range {
        if range.end <= tab.sql.len()
            && tab.sql.is_char_boundary(range.start)
            && tab.sql.is_char_boundary(range.end)
        {
            tab.sql.replace_range(range.clone(), &fix.fixed_sql);
            tab.sql[..range.start].chars().count() + fix.fixed_sql.chars().count()
        } else {
            tab.sql = fix.fixed_sql;
            tab.sql.chars().count()
        }
    } else {
        tab.sql = fix.fixed_sql;
        tab.sql.chars().count()
    };
    tab.is_dirty = true;
    tab.ghost_completion = None;
    Some(new_cursor)
}
