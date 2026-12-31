use super::*;

fn consume_exact_key(input: &mut egui::InputState, key: Key) -> bool {
    let mut consumed = false;
    input.events.retain(|ev| {
        if let egui::Event::Key {
            key: k,
            modifiers,
            pressed: true,
            ..
        } = ev
            && *k == key
            && modifiers.is_none()
        {
            consumed = true;
            return false;
        }
        true
    });
    consumed
}

fn apply_completion_item(tab: &mut QueryTab, item: &CompletionItem) -> usize {
    let new_cursor = replace_at_cursor(
        &mut tab.sql,
        tab.cursor_index,
        item.replace_bytes,
        &item.insert_text,
    );
    tab.local_suggestions.clear();
    tab.pending_completion_dbs.clear();
    tab.ghost_completion = None;
    tab.completion_popup_open = false;
    tab.selected_suggestion_idx = 0;
    tab.mark_sql_mutated();
    new_cursor
}

impl SqlRustyApp {
    pub(crate) fn render_central_workspace(&mut self, ui: &mut egui::Ui) {
        if self.active_session.is_none() {
            egui::CentralPanel::default().show(ui, |ui| {
                self.render_connections_dashboard(ui);
            });
            return;
        }

        let trigger_save =
            ui.input_mut(|i| self.keymap.consume(i, crate::shortcuts::Action::SaveTab));
        let trigger_open =
            ui.input_mut(|i| self.keymap.consume(i, crate::shortcuts::Action::OpenFile));
        if trigger_save {
            self.save_active_tab_to_file(false);
        }
        if trigger_open {
            self.open_sql_file_dialog();
        }

        egui::CentralPanel::default().show(ui, |ui| {
            let pal = self.effective_palette(ui.ctx());
            // Query Tabs Bar
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                let mut close_idx = None;
                let mut tab_to_rename: Option<(usize, String)> = None;

                egui::ScrollArea::horizontal()
                    .id_salt("query_tabs_scroll")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for idx in 0..self.tabs.len() {
                                let is_active = idx == self.active_tab_idx;
                                let is_renaming = self.renaming_tab_idx == Some(idx);
                                let is_dirty = self.tabs[idx].is_dirty;
                                let title = self.tabs[idx].display_title();

                                let tab_bg = if is_active {
                                    pal.tab_active_bg
                                } else {
                                    pal.tab_inactive_bg
                                };
                                let tab_stroke = if is_active {
                                    Stroke::new(1.0, pal.border_active)
                                } else {
                                    Stroke::new(1.0, pal.border_subtle)
                                };

                                let is_running_tab = self.tabs[idx].is_running;
                                let tab_frame = egui::Frame::new()
                                    .fill(tab_bg)
                                    .stroke(tab_stroke)
                                    .corner_radius(egui::CornerRadius {
                                        nw: 6,
                                        ne: 6,
                                        sw: 0,
                                        se: 0,
                                    })
                                    .inner_margin(egui::Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            if is_renaming {
                                                let rename_id = ui.make_persistent_id(("rename_tab", &self.tabs[idx].id));
                                                let had_focus_before = ui.memory(|m| m.has_focus(rename_id));
                                                let edit_resp = ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.rename_tab_buffer,
                                                    )
                                                    .id(rename_id)
                                                    .desired_width(110.0),
                                                );
                                                if !had_focus_before && !edit_resp.lost_focus() {
                                                    edit_resp.request_focus();
                                                }
                                                let esc_pressed = ui.input(|i| i.key_pressed(Key::Escape));
                                                let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter));
                                                if esc_pressed {
                                                    self.renaming_tab_idx = None;
                                                    self.rename_tab_buffer.clear();
                                                } else if enter_pressed || edit_resp.lost_focus() {
                                                    tab_to_rename = Some((
                                                        idx,
                                                        self.rename_tab_buffer.clone(),
                                                    ));
                                                }
                                            } else {
                                                if is_running_tab {
                                                    ui.add(egui::Spinner::new().size(11.0));
                                                } else if is_dirty {
                                                    ui.label(
                                                        RichText::new("●")
                                                            .size(8.0)
                                                            .color(pal.accent),
                                                    );
                                                }
                                                let label_color = if is_active {
                                                    pal.text_primary
                                                } else {
                                                    pal.muted_text
                                                };
                                                let mut label = RichText::new(&title)
                                                    .size(12.5)
                                                    .color(label_color);
                                                if is_active {
                                                    label = label.strong();
                                                }
                                                let resp = ui.add(
                                                    egui::Label::new(label)
                                                        .sense(egui::Sense::click()),
                                                );
                                                if resp.clicked() {
                                                    self.active_tab_idx = idx;
                                                }
                                                if resp.middle_clicked() && self.tabs.len() > 1 {
                                                    close_idx = Some(idx);
                                                }
                                                if resp.double_clicked() {
                                                    self.renaming_tab_idx = Some(idx);
                                                    self.rename_tab_buffer =
                                                        self.tabs[idx].title.clone();
                                                }
                                                resp.context_menu(|ui| {
                                                    if ui.button("Rename").clicked() {
                                                        self.renaming_tab_idx = Some(idx);
                                                        self.rename_tab_buffer =
                                                            self.tabs[idx].title.clone();
                                                        ui.close();
                                                    }
                                                    if ui.button("Save (Ctrl+S)").clicked() {
                                                        self.active_tab_idx = idx;
                                                        self.save_active_tab_direct();
                                                        ui.close();
                                                    }
                                                    if self.tabs.len() > 1
                                                        && ui.button("Close Tab").clicked()
                                                    {
                                                        close_idx = Some(idx);
                                                        ui.close();
                                                    }
                                                });
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(if self.tabs[idx].undocked {
                                                            "↙"
                                                        } else {
                                                            "↗"
                                                        })
                                                        .size(11.0)
                                                        .color(pal.muted_text),
                                                    )
                                                    .frame(false),
                                                )
                                                .on_hover_text(if self.tabs[idx].undocked {
                                                    "Redock tab into main window"
                                                } else {
                                                    "Undock tab into separate window"
                                                })
                                                .clicked()
                                            {
                                                self.tabs[idx].undocked = !self.tabs[idx].undocked;
                                            }
                                            if self.tabs.len() > 1
                                                && ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("×")
                                                                .size(11.5)
                                                                .color(pal.muted_text),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text("Close tab")
                                                    .clicked()
                                            {
                                                close_idx = Some(idx);
                                            }
                                        });
                                    });
                                if is_active {
                                    let r = tab_frame.response.rect;
                                    let top_bar = egui::Rect::from_min_max(
                                        egui::pos2(r.left() + 3.0, r.top()),
                                        egui::pos2(r.right() - 3.0, r.top() + 2.5),
                                    );
                                    ui.painter().rect_filled(
                                        top_bar,
                                        egui::CornerRadius::same(1),
                                        pal.accent,
                                    );
                                }
                                ui.add_space(2.0);
                            }

                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("+ New Tab")
                                            .size(12.0)
                                            .color(pal.text_secondary),
                                    )
                                    .fill(pal.tab_inactive_bg)
                                    .stroke(Stroke::new(1.0, pal.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(5)),
                                )
                                .clicked()
                            {
                                let title = self.next_query_tab_title_prefix("Query");
                                self.tabs.push(QueryTab::new(
                                    title,
                                    "SELECT * FROM users LIMIT 50;",
                                ));
                                self.active_tab_idx = self.tabs.len() - 1;
                            }
                        });
                    });

                if let Some((idx, new_title)) = tab_to_rename {
                    self.rename_tab(idx, new_title);
                    self.renaming_tab_idx = None;
                }
                if let Some(idx) = close_idx {
                    let mut removed = self.tabs.remove(idx);
                    if let Some(handle) = removed.task_abort_handle.take() {
                        handle.abort();
                    }
                    if idx < self.active_tab_idx {
                        self.active_tab_idx = self.active_tab_idx.saturating_sub(1);
                    } else if self.active_tab_idx >= self.tabs.len() {
                        self.active_tab_idx = self.tabs.len().saturating_sub(1);
                    }
                    if let Some(ren_idx) = self.renaming_tab_idx {
                        if ren_idx == idx {
                            self.renaming_tab_idx = None;
                            self.rename_tab_buffer.clear();
                        } else if idx < ren_idx {
                            self.renaming_tab_idx = Some(ren_idx - 1);
                        }
                    }
                }
            });
            ui.separator();

            if self
                .tabs
                .get(self.active_tab_idx)
                .is_some_and(|t| t.undocked)
            {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.label(
                        RichText::new("This query tab is open in a detached window.")
                            .color(pal.muted_text),
                    );
                    ui.add_space(8.0);
                    if ui.add(pal.primary_button("Redock Tab")).clicked()
                        && let Some(tab) = self.tabs.get_mut(self.active_tab_idx)
                    {
                        tab.undocked = false;
                    }
                });
                return;
            }

            // SQL Editor Section
            let schemas = self.schemas.clone();
            let databases = self.databases.clone();
            let active_db = self.active_database.clone();
            let dialect = self
                .active_session
                .as_ref()
                .map(|s| s.dialect())
                .unwrap_or(crate::dialect::Dialect::MySql);
            let mut schemas_to_load: Vec<String> = Vec::new();
            let mut trigger_ai_fallback = false;
            let enable_ghost = self.config.ai.enable_inline_autocomplete;
            let mut request_fix_with_ai: Option<String> = None;
            let mut editor_run_query = false;
            let in_tx = self.in_transaction;
            let uncommitted_muts = self.uncommitted_mutations;
            let vim_mode_enabled = self.config.ui.vim_mode;
            let keymap = self.keymap.clone();
            let editor_palette = self.effective_palette(ui.ctx());
            let initial_font_size = self.config.ui.editor_font_size.clamp(10.0, 28.0);
            let mut editor_font_size = initial_font_size;
            let initial_show_line_numbers = self.config.ui.show_line_numbers;
            let mut show_line_numbers = initial_show_line_numbers;
            let mut copied_sql_banner = false;
            let is_modal_open = self.is_any_modal_open();
            let is_rebinding = self.rebinding_action.is_some();
            let mut trigger_tx_action: Option<u8> = None;
            let mut editor_anchor_rect: Option<egui::Rect> = None;
            let active_ws_id = self.active_workspace_id();
            let editor_height = self.editor_height;

            if let Some(tab) = self.tabs.get_mut(self.active_tab_idx) {
                let editor_id = ui.make_persistent_id(("sql_editor", &tab.id));
                let apply_limit_to_tab = |tab: &mut QueryTab,
                                          ctx: &egui::Context,
                                          preset_val: Option<usize>| {
                    if let Some(state) = egui::TextEdit::load_state(ctx, editor_id)
                        && let Some(range) = state.cursor.char_range()
                    {
                        let sorted = range.as_sorted_char_range();
                        let s_c: usize = sorted.start.into();
                        let e_c: usize = sorted.end.into();
                        if s_c < e_c {
                            let s_b = crate::syntax::char_idx_to_byte_idx(&tab.sql, s_c);
                            let e_b = crate::syntax::char_idx_to_byte_idx(&tab.sql, e_c);
                            let sel_slice = tab.sql[s_b..e_b].to_string();
                            let updated_sel = apply_limit_to_sql(&sel_slice, preset_val);
                            tab.sql.replace_range(s_b..e_b, &updated_sel);
                            tab.selected_sql = Some(updated_sel);
                            tab.mark_sql_mutated();
                            return;
                        }
                    }
                    tab.sql = apply_limit_to_sql(&tab.sql, preset_val);
                    tab.mark_sql_mutated();
                };

                // Quick LIMIT Presets Bar
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(rust_i18n::t!("editor.limit_label"))
                            .size(12.0)
                            .strong()
                            .color(editor_palette.muted_text),
                    );

                    let active_sql_target = tab.selected_sql.as_deref().unwrap_or(&tab.sql);
                    let current_limit = detect_current_limit(active_sql_target);

                    let presets = [
                        (Some(50), "50"),
                        (Some(100), "100"),
                        (Some(500), "500"),
                        (Some(1000), "1000"),
                        (None, "All"),
                    ];

                    for (preset_val, label) in presets {
                        let is_selected = current_limit == preset_val;
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .size(11.0)
                                .strong()
                                .color(if is_selected {
                                    editor_palette.accent_text
                                } else {
                                    editor_palette.text_secondary
                                }),
                        )
                        .fill(if is_selected {
                            editor_palette.accent_bg
                        } else {
                            editor_palette.card_bg
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if is_selected {
                                editor_palette.border_active
                            } else {
                                editor_palette.card_border
                            },
                        ))
                        .corner_radius(egui::CornerRadius::same(4));

                        if ui
                            .add(btn)
                            .on_hover_text(if let Some(n) = preset_val {
                                format!("Set LIMIT {n} in current SQL query")
                            } else {
                                "Remove LIMIT clause (return all rows)".to_string()
                            })
                            .clicked()
                        {
                            apply_limit_to_tab(tab, ui.ctx(), preset_val);
                        }
                    }

                    egui::ComboBox::from_id_salt(("limit_more_presets_combo", &tab.id))
                        .selected_text(if let Some(lim) = current_limit {
                            format!("{lim} rows")
                        } else {
                            "No Limit".to_string()
                        })
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for val in [5, 10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 5000, 10000] {
                                let is_sel = current_limit == Some(val);
                                if ui.selectable_label(is_sel, format!("LIMIT {val}")).clicked() {
                                    apply_limit_to_tab(tab, ui.ctx(), Some(val));
                                }
                            }
                            ui.separator();
                            if ui.selectable_label(current_limit.is_none(), "No Limit (All)").clicked() {
                                apply_limit_to_tab(tab, ui.ctx(), None);
                            }
                        });

                    ui.separator();
                    if in_tx {
                        editor_palette.badge(
                            ui,
                            &format!(
                                "IN TX ({} edit{})",
                                uncommitted_muts,
                                if uncommitted_muts == 1 { "" } else { "s" }
                            ),
                            editor_palette.warning,
                            editor_palette.warning_bg,
                        );
                        let commit_btn = egui::Button::new(
                            RichText::new("Commit")
                                .size(11.0)
                                .strong()
                                .color(editor_palette.success),
                        )
                        .fill(editor_palette.success_bg)
                        .stroke(Stroke::new(1.0, editor_palette.success.gamma_multiply(0.5)))
                        .corner_radius(egui::CornerRadius::same(4));

                        if ui
                            .add(commit_btn)
                            .on_hover_text("Commit current open transaction (COMMIT)")
                            .clicked()
                        {
                            trigger_tx_action = Some(1);
                        }

                        let rb_btn = egui::Button::new(
                            RichText::new("Rollback")
                                .size(11.0)
                                .strong()
                                .color(editor_palette.danger),
                        )
                        .fill(editor_palette.danger_bg)
                        .stroke(Stroke::new(1.0, editor_palette.danger.gamma_multiply(0.5)))
                        .corner_radius(egui::CornerRadius::same(4));

                        if ui
                            .add(rb_btn)
                            .on_hover_text("Rollback current open transaction (ROLLBACK)")
                            .clicked()
                        {
                            trigger_tx_action = Some(2);
                        }
                    } else {
                        let begin_btn = egui::Button::new(
                            RichText::new("Begin Tx")
                                .size(11.0)
                                .color(editor_palette.text_secondary),
                        )
                        .fill(editor_palette.card_bg)
                        .stroke(Stroke::new(1.0, editor_palette.card_border))
                        .corner_radius(egui::CornerRadius::same(4));

                        if ui
                            .add(begin_btn)
                            .on_hover_text("Start a manual transaction (START TRANSACTION)")
                            .clicked()
                        {
                            trigger_tx_action = Some(3);
                        }
                    }
                });
                ui.add_space(2.0);

                // Dynamic Template Parameters (:param_name) Bar
                let detected_params = extract_sql_parameters(&tab.sql);
                if !detected_params.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Params:")
                                .size(12.0)
                                .strong()
                                .color(editor_palette.purple),
                        );
                        for p in &detected_params {
                            let val_entry = tab.query_params.entry(p.clone()).or_default();
                            ui.label(RichText::new(format!(":{p} =")).monospace().small());
                            ui.add(
                                egui::TextEdit::singleline(val_entry)
                                    .desired_width(95.0)
                                    .hint_text("value or NULL"),
                            );
                        }
                    });
                    ui.add_space(2.0);
                }

                let mut move_cursor_to_char: Option<usize> = None;
                let mut keep_editor_focus = false;
                let editor_has_focus = ui.memory(|m| m.has_focus(editor_id));
                let shortcuts_active = !is_modal_open && !is_rebinding;

                // Accept, navigate, or trigger suggestions via keyboard
                let mut selected_suggestion: Option<CompletionItem> = None;
                let has_suggestions_or_ghost =
                    tab.ghost_completion.is_some() || !tab.local_suggestions.is_empty();
                let has_error_fix = tab.ai_error_fix.is_some();
                let vim_blocks_completion =
                    vim_mode_enabled && tab.vim_state.mode != crate::vim::Mode::Insert;

                if shortcuts_active
                    && !tab.find_open
                    && !tab.nl2sql_open
                    && !vim_blocks_completion
                {
                    let triggered_manual = ui.input_mut(|i| {
                        if keymap.consume(i, crate::shortcuts::Action::TriggerAutocomplete) {
                            i.events.retain(|ev| {
                                !matches!(ev, egui::Event::Text(t) if t == " " || t == "\0")
                            });
                            true
                        } else {
                            false
                        }
                    });
                    if triggered_manual {
                        let cursor_byte =
                            crate::syntax::char_idx_to_byte_idx(&tab.sql, tab.cursor_index);
                        let res = crate::completion::compute_completions(
                            &crate::completion::CompletionContext {
                                full_sql: &tab.sql,
                                cursor_byte,
                                active_database: &active_db,
                                schemas: &schemas,
                                databases: &databases,
                                dialect,
                                max_items: 100,
                                manual_trigger: true,
                            },
                        );
                        tab.current_token_prefix = res.token_prefix;
                        tab.local_suggestions = res.items;
                        tab.pending_completion_dbs = res.missing_databases.clone();
                        schemas_to_load.extend(res.missing_databases);
                        tab.selected_suggestion_idx = 0;
                        tab.completion_scroll_to_selected = true;
                        if !tab.local_suggestions.is_empty()
                            || !tab.pending_completion_dbs.is_empty()
                        {
                            tab.completion_popup_open = true;
                            tab.ghost_completion = None;
                            keep_editor_focus = true;
                        } else if enable_ghost {
                            trigger_ai_fallback = true;
                        }
                    }
                }

                if shortcuts_active
                    && editor_has_focus
                    && !tab.find_open
                    && !tab.nl2sql_open
                    && !vim_blocks_completion
                {
                    let popup_active = tab.completion_popup_open
                        && (!tab.local_suggestions.is_empty()
                            || !tab.pending_completion_dbs.is_empty());

                    if popup_active {
                        if ui.input_mut(|i| consume_exact_key(i, Key::Escape)) {
                            tab.completion_popup_open = false;
                            tab.local_suggestions.clear();
                            tab.pending_completion_dbs.clear();
                            tab.selected_suggestion_idx = 0;
                            keep_editor_focus = true;
                        } else if !tab.local_suggestions.is_empty() {
                            if ui.input_mut(|i| {
                                consume_exact_key(i, Key::ArrowDown)
                                    || i.consume_key(Modifiers::ALT, Key::ArrowDown)
                            }) {
                                tab.selected_suggestion_idx =
                                    (tab.selected_suggestion_idx + 1) % tab.local_suggestions.len();
                                tab.completion_scroll_to_selected = true;
                                tab.ghost_completion = None;
                                keep_editor_focus = true;
                            } else if ui.input_mut(|i| {
                                consume_exact_key(i, Key::ArrowUp)
                                    || i.consume_key(Modifiers::ALT, Key::ArrowUp)
                            }) {
                                tab.selected_suggestion_idx = tab
                                    .selected_suggestion_idx
                                    .checked_sub(1)
                                    .unwrap_or(tab.local_suggestions.len() - 1);
                                tab.completion_scroll_to_selected = true;
                                tab.ghost_completion = None;
                                keep_editor_focus = true;
                            } else if ui.input_mut(|i| consume_exact_key(i, Key::PageDown)) {
                                tab.selected_suggestion_idx = (tab.selected_suggestion_idx + 6)
                                    .min(tab.local_suggestions.len() - 1);
                                tab.completion_scroll_to_selected = true;
                                keep_editor_focus = true;
                            } else if ui.input_mut(|i| consume_exact_key(i, Key::PageUp)) {
                                tab.selected_suggestion_idx =
                                    tab.selected_suggestion_idx.saturating_sub(6);
                                tab.completion_scroll_to_selected = true;
                                keep_editor_focus = true;
                            } else if ui.input_mut(|i| consume_exact_key(i, Key::Enter)) {
                                let idx = tab
                                    .selected_suggestion_idx
                                    .min(tab.local_suggestions.len() - 1);
                                selected_suggestion = Some(tab.local_suggestions[idx].clone());
                            } else if ui.input_mut(|i| consume_exact_key(i, Key::Tab)) {
                                let (prefix_before_cursor, _) =
                                    split_sql_at_cursor(&tab.sql, tab.cursor_index);
                                let last_word = if prefix_before_cursor
                                    .ends_with(char::is_whitespace)
                                {
                                    ""
                                } else {
                                    prefix_before_cursor
                                        .split_whitespace()
                                        .last()
                                        .unwrap_or("")
                                };
                                let is_dot_context = last_word.contains('.');
                                let last_word_len = last_word.len();
                                let macro_match = if last_word.is_empty() || is_dot_context {
                                    None
                                } else {
                                    expand_sql_macro_with_cursor(last_word)
                                };
                                if let Some((expanded, cursor_offset)) = macro_match {
                                    let new_cursor = replace_at_cursor(
                                        &mut tab.sql,
                                        tab.cursor_index,
                                        last_word_len,
                                        expanded,
                                    );
                                    let base_chars =
                                        new_cursor.saturating_sub(expanded.chars().count());
                                    tab.completion_popup_open = false;
                                    tab.local_suggestions.clear();
                                    tab.pending_completion_dbs.clear();
                                    tab.mark_sql_mutated();
                                    move_cursor_to_char = Some(base_chars + cursor_offset);
                                    keep_editor_focus = true;
                                } else {
                                    let idx = tab
                                        .selected_suggestion_idx
                                        .min(tab.local_suggestions.len() - 1);
                                    selected_suggestion = Some(tab.local_suggestions[idx].clone());
                                }
                            } else {
                                for (idx, item) in tab.local_suggestions.iter().enumerate().take(8)
                                {
                                    let num_key = match idx {
                                        0 => Key::Num1,
                                        1 => Key::Num2,
                                        2 => Key::Num3,
                                        3 => Key::Num4,
                                        4 => Key::Num5,
                                        5 => Key::Num6,
                                        6 => Key::Num7,
                                        7 => Key::Num8,
                                        _ => break,
                                    };
                                    if ui.input_mut(|i| i.consume_key(Modifiers::ALT, num_key)) {
                                        selected_suggestion = Some(item.clone());
                                        break;
                                    }
                                }
                            }
                        }
                    } else if (has_suggestions_or_ghost || has_error_fix)
                        && ui.input_mut(|i| consume_exact_key(i, Key::Escape))
                    {
                        tab.ghost_completion = None;
                        tab.local_suggestions.clear();
                        tab.pending_completion_dbs.clear();
                        tab.completion_popup_open = false;
                        tab.selected_suggestion_idx = 0;
                        tab.ai_error_fix = None;
                        keep_editor_focus = true;
                    } else {
                        let (prefix_before_cursor, _) =
                            split_sql_at_cursor(&tab.sql, tab.cursor_index);
                        let cursor_at_end = tab.cursor_index >= tab.sql.chars().count();
                        let last_word = if prefix_before_cursor.ends_with(char::is_whitespace) {
                            String::new()
                        } else {
                            prefix_before_cursor
                                .split_whitespace()
                                .last()
                                .unwrap_or("")
                                .to_string()
                        };
                        let macro_match = if last_word.is_empty() {
                            None
                        } else {
                            expand_sql_macro_with_cursor(&last_word)
                        };
                        let can_accept_ghost = cursor_at_end && tab.ghost_completion.is_some();
                        let has_any_tab_completion = tab.ai_error_fix.is_some()
                            || macro_match.is_some()
                            || can_accept_ghost;

                        if has_any_tab_completion
                            && ui.input_mut(|i| consume_exact_key(i, Key::Tab))
                        {
                            if let Some(new_cursor) = super::ai_panel::apply_ai_error_fix(tab) {
                                tab.mark_sql_mutated();
                                move_cursor_to_char = Some(new_cursor);
                                keep_editor_focus = true;
                            } else if let Some((expanded, cursor_offset)) = macro_match {
                                let new_cursor = replace_at_cursor(
                                    &mut tab.sql,
                                    tab.cursor_index,
                                    last_word.len(),
                                    expanded,
                                );
                                let base_chars =
                                    new_cursor.saturating_sub(expanded.chars().count());
                                tab.mark_sql_mutated();
                                move_cursor_to_char = Some(base_chars + cursor_offset);
                                keep_editor_focus = true;
                            } else if can_accept_ghost
                                && let Some(ghost) = tab.ghost_completion.take()
                            {
                                let new_cursor =
                                    replace_at_cursor(&mut tab.sql, tab.cursor_index, 0, &ghost);
                                tab.mark_sql_mutated();
                                move_cursor_to_char = Some(new_cursor);
                                keep_editor_focus = true;
                            }
                        }
                    }
                }

                if let Some(item) = selected_suggestion {
                    let new_cursor = apply_completion_item(tab, &item);
                    move_cursor_to_char = Some(new_cursor);
                    keep_editor_focus = true;
                }

                if let Some(target_char_idx) = move_cursor_to_char {
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                        let ccursor = egui::text::CCursor::new(target_char_idx);
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(ccursor)));
                        state.store(ui.ctx(), editor_id);
                    }
                    tab.cursor_index = target_char_idx;
                }

                // #18 Find / Replace shortcuts (Ctrl+F / Ctrl+H / F3 / Esc) & #37 NL2SQL (Ctrl+I)
                let mut jump_to_match: Option<usize> = None;
                if shortcuts_active {
                    ui.input_mut(|i| {
                        if keymap.consume(i, crate::shortcuts::Action::Nl2Sql) {
                            tab.nl2sql_open = !tab.nl2sql_open;
                            if tab.nl2sql_open {
                                tab.nl2sql_autofocus = true;
                            }
                        } else if keymap.consume(i, crate::shortcuts::Action::Find) {
                            tab.find_open = true;
                            tab.find_autofocus = true;
                            if let Some(sel) = &tab.selected_sql {
                                tab.find_opts.query =
                                    sel.lines().next().unwrap_or(sel).to_string();
                            }
                        } else if keymap.consume(i, crate::shortcuts::Action::Replace) {
                            tab.find_open = true;
                            tab.replace_open = true;
                            tab.find_autofocus = true;
                            if let Some(sel) = &tab.selected_sql {
                                tab.find_opts.query =
                                    sel.lines().next().unwrap_or(sel).to_string();
                            }
                        } else if tab.find_open && i.consume_key(egui::Modifiers::NONE, Key::Escape)
                        {
                            tab.find_open = false;
                            tab.replace_open = false;
                            keep_editor_focus = true;
                        } else if tab.find_open
                            && !tab.find_matches.is_empty()
                            && keymap.consume(i, crate::shortcuts::Action::FindPrev)
                        {
                            let len = tab.find_matches.len();
                            tab.find_current = if tab.find_current == 0 {
                                len - 1
                            } else {
                                tab.find_current - 1
                            };
                            jump_to_match = Some(tab.find_current);
                        } else if tab.find_open
                            && !tab.find_matches.is_empty()
                            && keymap.consume(i, crate::shortcuts::Action::FindNext)
                        {
                            tab.find_current = (tab.find_current + 1) % tab.find_matches.len();
                            jump_to_match = Some(tab.find_current);
                        }
                    });
                }

                if tab.nl2sql_open {
                    let mut trigger_generate = false;
                    let mut close_nl2sql = false;
                    let mut insert_sql: Option<(String, bool)> = None;

                    egui::Frame::new()
                        .fill(editor_palette.card_bg)
                        .stroke(Stroke::new(1.0, editor_palette.purple))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(8.0)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Prompt to SQL")
                                        .color(editor_palette.purple)
                                        .strong(),
                                );
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut tab.nl2sql_prompt)
                                        .hint_text("e.g., Get top 5 customers with highest total orders in the last 30 days")
                                        .desired_width((ui.available_width() - 150.0).max(120.0)),
                                );
                                if tab.nl2sql_autofocus {
                                    resp.request_focus();
                                    tab.nl2sql_autofocus = false;
                                }
                                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    trigger_generate = true;
                                }
                                if ui.input(|i| i.key_pressed(Key::Escape)) {
                                    close_nl2sql = true;
                                }
                                if tab.nl2sql_loading {
                                    ui.spinner();
                                } else if ui
                                    .add_enabled(
                                        !tab.nl2sql_prompt.trim().is_empty(),
                                        editor_palette.primary_button("Generate"),
                                    )
                                    .clicked()
                                {
                                    trigger_generate = true;
                                }
                                if ui.small_button("✕").clicked() {
                                    close_nl2sql = true;
                                }
                            });

                            if let Some(err) = &tab.nl2sql_error {
                                ui.colored_label(editor_palette.danger, err);
                            }

                            if let Some(res) = &tab.nl2sql_result {
                                ui.separator();
                                let job = highlight_sql_with_palette(
                                    &res.sql,
                                    None,
                                    None,
                                    13.0,
                                    &editor_palette,
                                );
                                egui::ScrollArea::vertical()
                                    .id_salt("nl2sql_preview_scroll")
                                    .max_height(120.0)
                                    .show(ui, |ui| {
                                        ui.label(job);
                                    });
                                ui.label(
                                    RichText::new(&res.explanation)
                                        .small()
                                        .color(editor_palette.muted_text),
                                );
                                for bullet in &res.assumptions {
                                    ui.label(
                                        RichText::new(format!("• {bullet}"))
                                            .small()
                                            .color(editor_palette.muted_text),
                                    );
                                }
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(editor_palette.primary_button("Insert at Cursor"))
                                        .clicked()
                                    {
                                        insert_sql = Some((res.sql.clone(), false));
                                    }
                                    if ui.button("Insert & Run").clicked() {
                                        insert_sql = Some((res.sql.clone(), true));
                                    }
                                    if ui.button("Regenerate").clicked() {
                                        trigger_generate = true;
                                    }
                                    if ui.button("Discard").clicked() {
                                        close_nl2sql = true;
                                    }
                                });
                            }
                        });

                    if close_nl2sql {
                        tab.nl2sql_open = false;
                        tab.nl2sql_result = None;
                        tab.nl2sql_error = None;
                        keep_editor_focus = true;
                    } else if trigger_generate && !tab.nl2sql_prompt.trim().is_empty() {
                        tab.nl2sql_loading = true;
                        tab.nl2sql_error = None;
                        let prompt = tab.nl2sql_prompt.clone();
                        let schema = self
                            .schemas
                            .get(&self.active_database)
                            .cloned()
                            .unwrap_or_else(|| {
                                Arc::new(crate::db::DatabaseSchema {
                                    name: self.active_database.clone(),
                                    ..Default::default()
                                })
                            });
                        let ai_cfg = self.config.ai.clone();
                        let dialect = self
                            .active_session
                            .as_ref()
                            .map(|s| s.dialect())
                            .unwrap_or(crate::dialect::Dialect::MySql);
                        let tab_id = tab.id.clone();
                        let workspace_id = active_ws_id;
                        let tx = self.tx.clone();
                        self.rt.spawn(async move {
                            let res = crate::ai::generate_sql_from_natural_language(
                                &prompt, &schema, dialect, &ai_cfg,
                            )
                            .await
                            .map_err(|e| format!("{e:#}"));
                            let _ = tx.send(AsyncEvent::Nl2SqlFinished {
                                workspace_id,
                                tab_id,
                                result: res,
                            });
                        });
                    } else if let Some((sql_to_insert, and_run)) = insert_sql {
                        let new_cursor = replace_at_cursor(&mut tab.sql, tab.cursor_index, 0, &sql_to_insert);
                        tab.cursor_index = new_cursor;
                        tab.mark_sql_mutated();
                        tab.last_edit_instant = Some(std::time::Instant::now());
                        tab.nl2sql_open = false;
                        tab.nl2sql_result = None;
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                            let ccursor = egui::text::CCursor::new(new_cursor);
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::one(ccursor)));
                            state.store(ui.ctx(), editor_id);
                        }
                        keep_editor_focus = true;
                        if and_run {
                            editor_run_query = true;
                        }
                    }
                }

                if tab.find_open {
                    let mut recompute = false;
                    let mut do_replace_one = false;
                    let mut do_replace_all = false;
                    let mut close_find = false;

                    egui::Frame::new()
                        .fill(editor_palette.card_bg)
                        .stroke(Stroke::new(1.0, editor_palette.card_border))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(6.0)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let border_color = if tab.find_error.is_some() {
                                    editor_palette.danger
                                } else {
                                    editor_palette.card_border
                                };
                                let edit_frame = egui::Frame::NONE
                                    .stroke(Stroke::new(1.0, border_color))
                                    .corner_radius(egui::CornerRadius::same(4));
                                let resp = edit_frame
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut tab.find_opts.query)
                                                .hint_text("Find...")
                                                .desired_width(220.0),
                                        )
                                    })
                                    .inner;
                                if tab.find_autofocus {
                                    resp.request_focus();
                                    tab.find_autofocus = false;
                                }
                                if resp.changed() {
                                    recompute = true;
                                    tab.find_current = 0;
                                }
                                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    if !tab.find_matches.is_empty() {
                                        if ui.input(|i| i.modifiers.shift) {
                                            let len = tab.find_matches.len();
                                            tab.find_current = if tab.find_current == 0 {
                                                len - 1
                                            } else {
                                                tab.find_current - 1
                                            };
                                        } else {
                                            tab.find_current =
                                                (tab.find_current + 1) % tab.find_matches.len();
                                        }
                                        jump_to_match = Some(tab.find_current);
                                    }
                                    resp.request_focus();
                                }

                                if ui
                                    .selectable_label(tab.find_opts.regex, ".*")
                                    .on_hover_text("Regex")
                                    .clicked()
                                {
                                    tab.find_opts.regex = !tab.find_opts.regex;
                                    recompute = true;
                                }
                                if ui
                                    .selectable_label(tab.find_opts.case_sensitive, "Aa")
                                    .on_hover_text("Match case")
                                    .clicked()
                                {
                                    tab.find_opts.case_sensitive = !tab.find_opts.case_sensitive;
                                    recompute = true;
                                }
                                if ui
                                    .selectable_label(tab.find_opts.whole_word, "ab")
                                    .on_hover_text("Whole word")
                                    .clicked()
                                {
                                    tab.find_opts.whole_word = !tab.find_opts.whole_word;
                                    recompute = true;
                                }

                                let count_label = if tab.find_matches.is_empty() {
                                    "0 of 0".to_string()
                                } else {
                                    format!(
                                        "{} of {}",
                                        tab.find_current + 1,
                                        tab.find_matches.len()
                                    )
                                };
                                ui.label(RichText::new(count_label).small().weak());

                                if ui
                                    .add_enabled(
                                        !tab.find_matches.is_empty(),
                                        egui::Button::new("↑").small(),
                                    )
                                    .clicked()
                                {
                                    let len = tab.find_matches.len();
                                    tab.find_current = if tab.find_current == 0 {
                                        len - 1
                                    } else {
                                        tab.find_current - 1
                                    };
                                    jump_to_match = Some(tab.find_current);
                                }
                                if ui
                                    .add_enabled(
                                        !tab.find_matches.is_empty(),
                                        egui::Button::new("↓").small(),
                                    )
                                    .clicked()
                                {
                                    tab.find_current =
                                        (tab.find_current + 1) % tab.find_matches.len();
                                    jump_to_match = Some(tab.find_current);
                                }
                                if ui
                                    .selectable_label(tab.replace_open, "Replace")
                                    .clicked()
                                {
                                    tab.replace_open = !tab.replace_open;
                                }
                                if ui.small_button("✕").clicked() {
                                    close_find = true;
                                }
                            });

                            if tab.replace_open {
                                ui.horizontal_wrapped(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut tab.replace_text)
                                            .hint_text("Replace with...")
                                            .desired_width(220.0),
                                    );
                                    if ui
                                        .add_enabled(
                                            !tab.find_matches.is_empty(),
                                            egui::Button::new("Replace").small(),
                                        )
                                        .clicked()
                                    {
                                        do_replace_one = true;
                                    }
                                    if ui
                                        .add_enabled(
                                            !tab.find_matches.is_empty(),
                                            egui::Button::new("Replace all").small(),
                                        )
                                        .clicked()
                                    {
                                        do_replace_all = true;
                                    }
                                });
                            }
                            if let Some(err) = &tab.find_error {
                                ui.colored_label(editor_palette.danger, err);
                            }
                        });

                    if close_find {
                        tab.find_open = false;
                        tab.replace_open = false;
                        keep_editor_focus = true;
                    } else {
                        if do_replace_one
                            && let Some(m) = tab.find_matches.get(tab.find_current).cloned()
                        {
                            tab.sql = crate::find::replace_one(
                                &tab.sql,
                                m,
                                &tab.replace_text,
                                &tab.find_opts,
                            );
                            tab.mark_sql_mutated();
                            tab.last_edit_instant = Some(std::time::Instant::now());
                            recompute = true;
                        } else if do_replace_all {
                            let (new_sql, count) = crate::find::replace_all(
                                &tab.sql,
                                &tab.find_opts,
                                &tab.replace_text,
                            );
                            if count > 0 {
                                tab.sql = new_sql;
                                tab.mark_sql_mutated();
                                tab.last_edit_instant = Some(std::time::Instant::now());
                            }
                            recompute = true;
                        }

                        if recompute
                            || tab.sql_version != tab.find_cached_version
                            || tab.find_opts != tab.find_cached_opts
                        {
                            tab.find_cached_version = tab.sql_version;
                            tab.find_cached_opts = tab.find_opts.clone();
                            match crate::find::find_matches(&tab.sql, &tab.find_opts) {
                                Ok(m) => {
                                    tab.find_matches = m;
                                    tab.find_error = None;
                                    if tab.find_current >= tab.find_matches.len() {
                                        tab.find_current = 0;
                                    }
                                }
                                Err(e) => {
                                    tab.find_matches.clear();
                                    tab.find_current = 0;
                                    tab.find_error = Some(e);
                                }
                            }
                        }
                    }
                }

                if let Some(idx) = jump_to_match
                    && let Some(range) = tab.find_matches.get(idx)
                {
                    let start_c = crate::syntax::byte_idx_to_char_idx(&tab.sql, range.start);
                    let end_c = crate::syntax::byte_idx_to_char_idx(&tab.sql, range.end);
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(start_c),
                            egui::text::CCursor::new(end_c),
                        )));
                        state.store(ui.ctx(), editor_id);
                    }
                    tab.cursor_index = end_c;
                }

                let ghost_clone = tab.ghost_completion.clone();
                let tab_popup_open = tab.completion_popup_open;
                let ai_error_fix_clone = tab.ai_error_fix.clone();
                let sql_snapshot = tab.sql.clone();
                let cursor_idx_snapshot = tab.cursor_index;
                let find_ranges_clone = if tab.find_open {
                    tab.find_matches.clone()
                } else {
                    Vec::new()
                };
                let find_current_clone = if tab.find_open && !tab.find_matches.is_empty() {
                    Some(tab.find_current)
                } else {
                    None
                };
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                    let snapshot_matches = buf.as_str() == sql_snapshot;
                    let ghost_for_syntax =
                        if snapshot_matches && ai_error_fix_clone.is_none() && !tab_popup_open {
                            ghost_clone.as_deref()
                        } else {
                            None
                        };
                    let mut job = crate::syntax::highlight_sql_with_palette(
                        buf.as_str(),
                        ghost_for_syntax,
                        Some(cursor_idx_snapshot),
                        editor_font_size,
                        &editor_palette,
                    );
                    if snapshot_matches && !find_ranges_clone.is_empty() {
                        crate::syntax::apply_background_ranges(
                            &mut job,
                            &find_ranges_clone,
                            find_current_clone,
                        );
                    }
                    if snapshot_matches
                        && let Some(fix) = &ai_error_fix_clone
                    {
                        crate::syntax::apply_error_fix_overlay(
                            &mut job,
                            &fix.strike_ranges,
                            &fix.fixed_sql,
                            &fix.insert_ranges,
                            editor_font_size,
                        );
                    }
                    job.wrap.max_width = wrap_width;
                    ui.fonts_mut(|f| f.layout_job(job))
                };

                if vim_mode_enabled
                    && shortcuts_active
                    && editor_has_focus
                    && !tab.find_open
                    && !tab.nl2sql_open
                {
                    let mut vim_changed = false;
                    let mut cur = tab.cursor_index;
                    let sql_before_vim = tab.sql.clone();
                    ui.input_mut(|i| {
                        let mut remaining = Vec::with_capacity(i.events.len());
                        for ev in i.events.drain(..) {
                            let is_insert = tab.vim_state.mode == crate::vim::Mode::Insert;
                            if let egui::Event::Text(t) = &ev
                                && !is_insert
                            {
                                for (byte_pos, ch) in t.char_indices() {
                                    if tab.vim_state.mode == crate::vim::Mode::Insert {
                                        let tail = &t[byte_pos..];
                                        if !tail.is_empty() {
                                            remaining.push(egui::Event::Text(tail.to_string()));
                                        }
                                        break;
                                    }
                                    if tab.vim_state.handle_key(
                                        crate::vim::VimKey::Char(ch),
                                        &mut tab.sql,
                                        &mut cur,
                                    ) {
                                        vim_changed = true;
                                    }
                                }
                                continue;
                            }
                            let vim_key = match &ev {
                                egui::Event::Key {
                                    key,
                                    pressed: true,
                                    modifiers,
                                    ..
                                } => match key {
                                    egui::Key::Escape => Some(crate::vim::VimKey::Esc),
                                    egui::Key::Enter
                                        if !is_insert && !modifiers.ctrl && !modifiers.command =>
                                    {
                                        Some(crate::vim::VimKey::Enter)
                                    }
                                    egui::Key::Backspace if !is_insert => {
                                        Some(crate::vim::VimKey::Backspace)
                                    }
                                    egui::Key::Delete if !is_insert => {
                                        Some(crate::vim::VimKey::Delete)
                                    }
                                    egui::Key::ArrowLeft if !is_insert => {
                                        Some(crate::vim::VimKey::Left)
                                    }
                                    egui::Key::ArrowRight if !is_insert => {
                                        Some(crate::vim::VimKey::Right)
                                    }
                                    egui::Key::ArrowUp if !is_insert => {
                                        Some(crate::vim::VimKey::Up)
                                    }
                                    egui::Key::ArrowDown if !is_insert => {
                                        Some(crate::vim::VimKey::Down)
                                    }
                                    egui::Key::D if !is_insert && modifiers.ctrl => {
                                        Some(crate::vim::VimKey::CtrlD)
                                    }
                                    egui::Key::U if !is_insert && modifiers.ctrl => {
                                        Some(crate::vim::VimKey::CtrlU)
                                    }
                                    egui::Key::R if !is_insert && modifiers.ctrl => {
                                        Some(crate::vim::VimKey::CtrlR)
                                    }
                                    _ => None,
                                },
                                _ => None,
                            };

                            if let Some(vk) = vim_key
                                && tab.vim_state.handle_key(vk, &mut tab.sql, &mut cur)
                            {
                                vim_changed = true;
                                continue;
                            }
                            remaining.push(ev);
                        }
                        i.events = remaining;
                    });
                    if vim_changed {
                        if tab.sql != sql_before_vim {
                            tab.mark_sql_mutated();
                            tab.last_edit_instant = Some(std::time::Instant::now());
                        }
                        tab.cursor_index = cur;
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                            let range = if let Some((s, e)) =
                                tab.vim_state.visual_selection_range(&tab.sql, cur)
                            {
                                egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(s),
                                    egui::text::CCursor::new(e),
                                )
                            } else {
                                egui::text::CCursorRange::one(egui::text::CCursor::new(cur))
                            };
                            state.cursor.set_char_range(Some(range));
                            state.store(ui.ctx(), editor_id);
                        }
                    }
                }

                let (prefix_for_gutter, _) = split_sql_at_cursor(&tab.sql, tab.cursor_index);
                let active_line_num = prefix_for_gutter.chars().filter(|&c| c == '\n').count() + 1;
                let total_line_count = tab.sql.split('\n').count().max(1);
                let max_editor_h = (ui.ctx().content_rect().height() * 0.65).max(180.0);
                let editor_h = editor_height.clamp(100.0, max_editor_h);

                let output = egui::ScrollArea::vertical()
                    .id_salt(("sql_editor_scroll", &tab.id))
                    .min_scrolled_height(editor_h)
                    .max_height(editor_h)
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            let gutter_rect = if show_line_numbers {
                                let digits = total_line_count.to_string().len().max(2);
                                let gutter_w = (digits as f32 * (editor_font_size * 0.62) + 14.0)
                                    .max(30.0);
                                let min_h = editor_h.max(
                                    ui.fonts_mut(|f| {
                                        f.row_height(&egui::FontId::monospace(editor_font_size))
                                    }) * total_line_count.max(8) as f32
                                        + 6.0,
                                );
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(gutter_w + 10.0, min_h),
                                    egui::Sense::hover(),
                                );
                                Some(rect)
                            } else {
                                None
                            };

                            let edit_output = egui::TextEdit::multiline(&mut tab.sql)
                                .id(editor_id)
                                .font(egui::TextStyle::Monospace)
                                .code_editor()
                                .desired_rows(8)
                                .desired_width(f32::INFINITY)
                                .layouter(&mut layouter)
                                .show(ui);

                            if let Some(alloc_rect) = gutter_rect {
                                let full_gutter = egui::Rect::from_min_max(
                                    egui::pos2(alloc_rect.min.x, edit_output.response.rect.min.y),
                                    egui::pos2(alloc_rect.max.x, edit_output.response.rect.max.y),
                                );
                                let painter = ui.painter_at(full_gutter);
                                painter.rect_filled(
                                    full_gutter,
                                    egui::CornerRadius {
                                        nw: 6,
                                        sw: 6,
                                        ne: 0,
                                        se: 0,
                                    },
                                    editor_palette.surface_bg,
                                );
                                painter.rect_stroke(
                                    full_gutter,
                                    egui::CornerRadius {
                                        nw: 6,
                                        sw: 6,
                                        ne: 0,
                                        se: 0,
                                    },
                                    Stroke::new(1.0, editor_palette.border_subtle),
                                    egui::StrokeKind::Inside,
                                );
                                let mut logical_line = 1usize;
                                let mut line_started = true;
                                let font_id = egui::FontId::monospace(editor_font_size * 0.88);
                                for placed_row in &edit_output.galley.rows {
                                    let row_rect = placed_row.rect();
                                    let y_top = edit_output.galley_pos.y + row_rect.min.y;
                                    let y_bot = edit_output.galley_pos.y + row_rect.max.y;
                                    let is_cur = logical_line == active_line_num;
                                    if is_cur {
                                        painter.rect_filled(
                                            egui::Rect::from_min_max(
                                                egui::pos2(full_gutter.min.x + 2.0, y_top),
                                                egui::pos2(full_gutter.max.x - 2.0, y_bot),
                                            ),
                                            2.0,
                                            editor_palette.accent_bg,
                                        );
                                    }
                                    if line_started {
                                        let color = if is_cur {
                                            editor_palette.accent_text
                                        } else {
                                            editor_palette.muted_text
                                        };
                                        painter.text(
                                            egui::pos2(
                                                full_gutter.right() - 6.0,
                                                (y_top + y_bot) * 0.5,
                                            ),
                                            egui::Align2::RIGHT_CENTER,
                                            logical_line.to_string(),
                                            font_id.clone(),
                                            color,
                                        );
                                    }
                                    if placed_row.ends_with_newline {
                                        logical_line += 1;
                                        line_started = true;
                                    } else {
                                        line_started = false;
                                    }
                                }
                            }
                            edit_output
                        })
                        .inner
                    })
                    .inner;

                if keep_editor_focus {
                    output.response.request_focus();
                }

                if let Some(cursor_range) = output.state.cursor.char_range() {
                    let sorted = cursor_range.as_sorted_char_range();
                    tab.cursor_index = cursor_range.primary.index.into();
                    let s_start_raw: usize = sorted.start.into();
                    let s_end_raw: usize = sorted.end.into();
                    if s_start_raw != s_end_raw {
                        let chars: Vec<char> = tab.sql.chars().collect();
                        let s_start = s_start_raw.min(chars.len());
                        let s_end = s_end_raw.min(chars.len());
                        let selected: String = chars[s_start..s_end].iter().collect();
                        tab.selected_sql = if selected.trim().is_empty() {
                            None
                        } else {
                            Some(selected)
                        };
                    } else {
                        tab.selected_sql = None;
                    }
                }

                let editor_resp = output.response;
                editor_anchor_rect = Some(editor_resp.rect);

                if editor_resp.changed() {
                    tab.mark_sql_mutated();
                    tab.selected_sql = None;
                    tab.last_edit_instant = Some(std::time::Instant::now());
                    let cursor_byte =
                        crate::syntax::char_idx_to_byte_idx(&tab.sql, tab.cursor_index);
                    let res = crate::completion::compute_completions(
                        &crate::completion::CompletionContext {
                            full_sql: &tab.sql,
                            cursor_byte,
                            active_database: &active_db,
                            schemas: &schemas,
                            databases: &databases,
                            dialect,
                            max_items: 100,
                            manual_trigger: false,
                        },
                    );
                    tab.current_token_prefix = res.token_prefix;
                    tab.local_suggestions = res.items;
                    tab.selected_suggestion_idx = 0;
                    tab.completion_scroll_to_selected = true;
                    tab.pending_completion_dbs = res.missing_databases.clone();
                    schemas_to_load.extend(res.missing_databases);
                    tab.completion_popup_open = res.auto_trigger
                        && (!tab.local_suggestions.is_empty()
                            || !tab.pending_completion_dbs.is_empty());
                    if tab.completion_popup_open {
                        tab.ghost_completion = None;
                    } else if enable_ghost {
                        let (sql_prefix, _) = split_sql_at_cursor(&tab.sql, tab.cursor_index);
                        let active_schema = schemas.get(&active_db).map(|s| s.as_ref());
                        tab.ghost_completion =
                            compute_heuristic_ghost_completion(sql_prefix, active_schema);
                    } else {
                        tab.ghost_completion = None;
                    }
                    tab.last_cursor_index = tab.cursor_index;
                } else {
                    if tab.completion_popup_open && tab.cursor_index != tab.last_cursor_index {
                        tab.completion_popup_open = false;
                    }
                    tab.last_cursor_index = tab.cursor_index;
                }

                // Floating Caret-Anchored Workbench/IDE Autocomplete Popup
                if tab.completion_popup_open
                    && (!tab.local_suggestions.is_empty()
                        || !tab.pending_completion_dbs.is_empty())
                    && !is_modal_open
                    && !tab.find_open
                    && !tab.nl2sql_open
                {
                    let caret_ccursor = output
                        .state
                        .cursor
                        .char_range()
                        .map(|r| r.primary)
                        .unwrap_or_else(|| egui::text::CCursor::new(tab.cursor_index));
                    let caret_rect = output.galley.pos_from_cursor(caret_ccursor);
                    let caret_bottom = output.galley_pos + caret_rect.left_bottom().to_vec2();
                    let caret_top = output.galley_pos + caret_rect.left_top().to_vec2();

                    let screen = ui.ctx().content_rect();
                    let popup_w = 380.0_f32.min((screen.width() - 24.0).max(240.0));
                    let row_count = tab.local_suggestions.len().max(1);
                    let est_h = ((row_count.min(9) as f32 * 24.0) + 34.0).min(260.0);

                    let mut pos_x = caret_bottom.x;
                    let max_x = (screen.right() - popup_w - 8.0).max(screen.left() + 8.0);
                    pos_x = pos_x.clamp(screen.left() + 8.0, max_x);

                    let mut pos_y = caret_bottom.y + 4.0;
                    if pos_y + est_h > screen.bottom() - 12.0
                        && caret_top.y - est_h - 4.0 >= screen.top() + 8.0
                    {
                        pos_y = caret_top.y - est_h - 4.0;
                    }
                    let popup_pos = egui::pos2(pos_x, pos_y);

                    let mut clicked_item: Option<CompletionItem> = None;
                    let suggestions = tab.local_suggestions.clone();
                    let pending_dbs = tab.pending_completion_dbs.clone();
                    let active_idx = tab
                        .selected_suggestion_idx
                        .min(suggestions.len().saturating_sub(1));
                    let scroll_to_sel = tab.completion_scroll_to_selected;
                    tab.completion_scroll_to_selected = false;

                    let area_resp = egui::Area::new(
                        ui.make_persistent_id(("sql_completion_popup", &tab.id)),
                    )
                    .order(egui::Order::Foreground)
                    .interactable(true)
                    .fixed_pos(popup_pos)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::new()
                            .fill(editor_palette.panel_bg)
                            .stroke(Stroke::new(1.0, editor_palette.border_active))
                            .corner_radius(egui::CornerRadius::same(6))
                            .inner_margin(4.0)
                            .shadow(egui::Shadow {
                                offset: [0, 4],
                                blur: 12,
                                spread: 0,
                                color: Color32::from_black_alpha(90),
                            })
                            .show(ui, |ui| {
                                ui.set_width(popup_w);
                                if suggestions.is_empty() && !pending_dbs.is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            RichText::new(format!(
                                                "Loading schema for `{}`...",
                                                pending_dbs.join(", ")
                                            ))
                                            .small()
                                            .color(editor_palette.muted_text),
                                        );
                                    });
                                } else {
                                    egui::ScrollArea::vertical()
                                        .id_salt(("completion_popup_scroll", &tab.id))
                                        .max_height(220.0)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            for (idx, item) in suggestions.iter().enumerate() {
                                                let is_selected = idx == active_idx;
                                                let (badge_text, badge_fg, badge_bg) = if item.is_pk
                                                {
                                                    (
                                                        "PK",
                                                        editor_palette.warning,
                                                        editor_palette.warning_bg,
                                                    )
                                                } else if item.is_fk {
                                                    (
                                                        "FK",
                                                        editor_palette.purple,
                                                        editor_palette.purple_bg,
                                                    )
                                                } else {
                                                    let (fg, bg) = match item.kind {
                                                        crate::completion::CompletionKind::Table
                                                        | crate::completion::CompletionKind::Database => {
                                                            (
                                                                editor_palette.accent_text,
                                                                editor_palette.accent_bg,
                                                            )
                                                        }
                                                        crate::completion::CompletionKind::Cte => (
                                                            editor_palette.purple,
                                                            editor_palette.purple_bg,
                                                        ),
                                                        crate::completion::CompletionKind::Column => (
                                                            editor_palette.success,
                                                            editor_palette.success_bg,
                                                        ),
                                                        crate::completion::CompletionKind::ForeignKeyJoin => (
                                                            editor_palette.warning,
                                                            editor_palette.warning_bg,
                                                        ),
                                                        crate::completion::CompletionKind::Function
                                                        | crate::completion::CompletionKind::Keyword => (
                                                            editor_palette.muted_text,
                                                            editor_palette.badge_bg,
                                                        ),
                                                    };
                                                    (item.kind.badge(), fg, bg)
                                                };

                                                let row_w = (popup_w - 10.0).max(200.0);
                                                let (row_rect, row_resp) = ui.allocate_exact_size(
                                                    egui::vec2(row_w, 22.0),
                                                    egui::Sense::click(),
                                                );
                                                if is_selected {
                                                    ui.painter().rect_filled(
                                                        row_rect,
                                                        egui::CornerRadius::same(4),
                                                        editor_palette.row_selected_bg,
                                                    );
                                                } else if row_resp.hovered() {
                                                    ui.painter().rect_filled(
                                                        row_rect,
                                                        egui::CornerRadius::same(4),
                                                        editor_palette.row_hover_bg,
                                                    );
                                                }

                                                let badge_rect = egui::Rect::from_min_size(
                                                    egui::pos2(
                                                        row_rect.left() + 4.0,
                                                        row_rect.center().y - 7.5,
                                                    ),
                                                    egui::vec2(30.0, 15.0),
                                                );
                                                ui.painter().rect_filled(
                                                    badge_rect,
                                                    egui::CornerRadius::same(3),
                                                    badge_bg,
                                                );
                                                ui.painter().text(
                                                    badge_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    badge_text,
                                                    egui::FontId::monospace(9.5),
                                                    badge_fg,
                                                );

                                                let right_hint = if item.source_label.is_empty()
                                                    || item.type_hint.is_empty()
                                                {
                                                    item.type_hint.clone()
                                                } else {
                                                    format!(
                                                        "{} · {}",
                                                        item.type_hint, item.source_label
                                                    )
                                                };
                                                let label_color = if is_selected {
                                                    editor_palette.text_primary
                                                } else {
                                                    editor_palette.text_secondary
                                                };
                                                ui.painter().text(
                                                    egui::pos2(
                                                        badge_rect.right() + 6.0,
                                                        row_rect.center().y,
                                                    ),
                                                    egui::Align2::LEFT_CENTER,
                                                    &item.label,
                                                    egui::FontId::monospace(12.0),
                                                    label_color,
                                                );
                                                if !right_hint.is_empty() {
                                                    ui.painter().text(
                                                        egui::pos2(
                                                            row_rect.right() - 6.0,
                                                            row_rect.center().y,
                                                        ),
                                                        egui::Align2::RIGHT_CENTER,
                                                        &right_hint,
                                                        egui::FontId::proportional(10.5),
                                                        editor_palette.muted_text,
                                                    );
                                                }

                                                if is_selected && scroll_to_sel {
                                                    row_resp
                                                        .scroll_to_me(Some(egui::Align::Center));
                                                }
                                                let row_clicked = row_resp.clicked();
                                                row_resp.on_hover_text(&item.detail);
                                                if row_clicked {
                                                    clicked_item = Some(item.clone());
                                                }
                                            }
                                        });
                                }

                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} suggestions",
                                            suggestions.len()
                                        ))
                                        .size(10.0)
                                        .color(editor_palette.muted_text),
                                    );
                                    if !pending_dbs.is_empty() {
                                        ui.spinner();
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new("↑↓ · Enter/Tab · Esc")
                                                    .size(10.0)
                                                    .color(editor_palette.muted_text),
                                            );
                                        },
                                    );
                                });
                            });
                    });

                    if let Some(item) = clicked_item {
                        let new_cursor = apply_completion_item(tab, &item);
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                            let ccursor = egui::text::CCursor::new(new_cursor);
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::one(ccursor)));
                            state.store(ui.ctx(), editor_id);
                        }
                        tab.cursor_index = new_cursor;
                        tab.last_cursor_index = new_cursor;
                        editor_resp.request_focus();
                    } else {
                        let popup_rect = area_resp.response.rect;
                        let clicked_outside = ui.ctx().input(|i| {
                            i.pointer.any_click()
                                && i.pointer.interact_pos().is_some_and(|p| {
                                    !popup_rect.contains(p) && !editor_resp.rect.contains(p)
                                })
                        });
                        if clicked_outside {
                            tab.completion_popup_open = false;
                        }
                    }
                }

                // Compact Contextual Editor Status & Action Strip
                {
                    let (prefix_before_cursor, _) =
                        split_sql_at_cursor(&tab.sql, tab.cursor_index);
                    let cur_line = prefix_before_cursor.chars().filter(|&c| c == '\n').count() + 1;
                    let cur_col = prefix_before_cursor
                        .rsplit('\n')
                        .next()
                        .map(|s| s.chars().count() + 1)
                        .unwrap_or(1);
                    let total_lines = tab.sql.split('\n').count().max(1);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Ln {cur_line}, Col {cur_col}  •  {total_lines} lines"
                            ))
                            .size(11.0)
                            .monospace()
                            .color(editor_palette.muted_text),
                        );
                        if let Some(sel) = &tab.selected_sql {
                            editor_palette.micro_badge(
                                ui,
                                &format!("{} chars selected", sel.chars().count()),
                                editor_palette.accent_text,
                                editor_palette.accent_bg,
                            );
                        }
                        if tab.is_running
                            && let Some(started) = tab.run_started_at
                        {
                            editor_palette.micro_badge(
                                ui,
                                &format!("Running {:.1}s", started.elapsed().as_secs_f32()),
                                editor_palette.success,
                                editor_palette.success_bg,
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("+")
                                .on_hover_text(format!(
                                    "Increase editor font size ({})",
                                    keymap.label(crate::shortcuts::Action::ZoomIn)
                                ))
                                .clicked()
                            {
                                editor_font_size = (editor_font_size + 1.0).clamp(10.0, 28.0);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("{:.0}px", editor_font_size))
                                            .size(10.5)
                                            .monospace()
                                            .color(editor_palette.muted_text),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text(format!(
                                    "Click to reset editor font size to 14px ({})",
                                    keymap.label(crate::shortcuts::Action::ZoomReset)
                                ))
                                .clicked()
                            {
                                editor_font_size = 14.0;
                            }
                            if ui
                                .small_button("-")
                                .on_hover_text(format!(
                                    "Decrease editor font size ({})",
                                    keymap.label(crate::shortcuts::Action::ZoomOut)
                                ))
                                .clicked()
                            {
                                editor_font_size = (editor_font_size - 1.0).clamp(10.0, 28.0);
                            }
                            ui.separator();
                            if ui
                                .add(editor_palette.pill_button("# Lines", show_line_numbers))
                                .on_hover_text("Toggle line numbers gutter")
                                .clicked()
                            {
                                show_line_numbers = !show_line_numbers;
                            }
                            if ui
                                .small_button("Copy")
                                .on_hover_text("Copy SQL to clipboard")
                                .clicked()
                            {
                                let to_copy = tab
                                    .selected_sql
                                    .as_deref()
                                    .unwrap_or(&tab.sql)
                                    .to_string();
                                ui.ctx().copy_text(to_copy);
                                copied_sql_banner = true;
                            }
                            if !tab.sql.is_empty()
                                && ui
                                    .small_button(
                                        RichText::new("Clear").color(editor_palette.muted_text),
                                    )
                                    .on_hover_text("Clear SQL editor")
                                    .clicked()
                            {
                                tab.sql.clear();
                                tab.selected_sql = None;
                                tab.cursor_index = 0;
                                tab.mark_sql_mutated();
                            }
                        });
                    });
                }

                // Ghost-only inline completion strip (shown when floating popup is closed)
                if !tab.completion_popup_open
                    && let Some(ghost) = tab.ghost_completion.clone()
                {
                    let mut clicked_new_cursor: Option<usize> = None;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Suggestion:")
                                .small()
                                .color(editor_palette.accent_text),
                        );
                        let preview = ghost.replace('\n', " ↵ ");
                        if ui
                            .small_button(
                                RichText::new(format!("[Tab] {preview}"))
                                    .color(editor_palette.accent_text),
                            )
                            .on_hover_text("Insert ghost completion at cursor (Tab)")
                            .clicked()
                        {
                            let new_cursor =
                                replace_at_cursor(&mut tab.sql, tab.cursor_index, 0, &ghost);
                            tab.mark_sql_mutated();
                            clicked_new_cursor = Some(new_cursor);
                        }
                        if ui
                            .small_button(
                                RichText::new("[Esc] ✕")
                                    .small()
                                    .color(editor_palette.muted_text),
                            )
                            .on_hover_text("Dismiss suggestion (Esc)")
                            .clicked()
                        {
                            tab.ghost_completion = None;
                            editor_resp.request_focus();
                        }
                    });
                    if let Some(target_char_idx) = clicked_new_cursor {
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                            let ccursor = egui::text::CCursor::new(target_char_idx);
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::one(ccursor)));
                            state.store(ui.ctx(), editor_id);
                        }
                        tab.cursor_index = target_char_idx;
                        editor_resp.request_focus();
                    }
                }

                if let Some(err) = &tab.last_error {
                    let mut apply_fix_clicked = false;
                    let mut dismiss_fix_clicked = false;
                    editor_palette
                        .banner_frame(editor_palette.danger_bg, editor_palette.danger)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(
                                    editor_palette.danger,
                                    format!("SQL Error: {err}"),
                                );
                                if tab.ai_error_fix_loading {
                                    ui.spinner();
                                    ui.colored_label(
                                        editor_palette.accent_text,
                                        "AI suggesting fix...",
                                    );
                                } else if let Some(fix) = &tab.ai_error_fix {
                                    if !fix.explanation.is_empty() {
                                        ui.colored_label(
                                            editor_palette.success,
                                            format!("Fix: {}", fix.explanation),
                                        );
                                    }
                                    if ui
                                        .small_button("Apply Fix (Tab)")
                                        .on_hover_text("Apply AI correction to editor (Tab)")
                                        .clicked()
                                    {
                                        apply_fix_clicked = true;
                                    }
                                    if ui
                                        .small_button("Dismiss (Esc)")
                                        .on_hover_text("Dismiss AI suggestion (Esc)")
                                        .clicked()
                                    {
                                        dismiss_fix_clicked = true;
                                    }
                                }
                                if ui.small_button("Fix Query with AI").clicked() {
                                    request_fix_with_ai = Some(err.clone());
                                }
                            });
                        });
                    if apply_fix_clicked {
                        if let Some(new_cursor) = super::ai_panel::apply_ai_error_fix(tab) {
                            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                                let ccursor = egui::text::CCursor::new(new_cursor);
                                state
                                    .cursor
                                    .set_char_range(Some(egui::text::CCursorRange::one(ccursor)));
                                state.store(ui.ctx(), editor_id);
                            }
                            tab.cursor_index = new_cursor;
                        }
                    } else if dismiss_fix_clicked {
                        tab.ai_error_fix = None;
                    }
                }
            }

            for db in schemas_to_load {
                self.ensure_schema_loaded(&db);
            }
            if trigger_ai_fallback {
                self.trigger_inline_ai_completion();
            }

            match trigger_tx_action {
                Some(1) => self.commit_transaction(),
                Some(2) => self.rollback_transaction(),
                Some(3) => self.start_transaction(),
                _ => {}
            }

            if let Some(rect) = editor_anchor_rect {
                self.tour
                    .set_anchor(crate::tour::TourAnchor::SqlEditor, rect);
            }

            if (editor_font_size - initial_font_size).abs() > 0.01 {
                self.config.ui.editor_font_size = editor_font_size;
                let _ = self.config.save();
            }
            if show_line_numbers != initial_show_line_numbers {
                self.config.ui.show_line_numbers = show_line_numbers;
                let _ = self.config.save();
            }
            if copied_sql_banner {
                self.status_banner = "Copied SQL to clipboard.".to_string();
            }

            if editor_run_query {
                self.execute_current_tab_query(None);
            }

            if let Some(err_msg) = request_fix_with_ai {
                self.show_ai_panel = true;
                self.send_chat_prompt(Some(format!(
                    "My SQL query failed with the following error:\n`{err_msg}`\nPlease fix the query and explain the cause."
                )));
            }

            // Draggable vertical splitter between SQL editor and bottom workspace
            let splitter_w = ui.available_width();
            let (splitter_rect, splitter_resp) =
                ui.allocate_exact_size(egui::vec2(splitter_w, 6.0), egui::Sense::drag());
            let is_splitter_hot = splitter_resp.hovered() || splitter_resp.dragged();
            if is_splitter_hot {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            if splitter_resp.dragged() {
                let max_h = (ui.ctx().content_rect().height() * 0.65).max(180.0);
                self.editor_height = (self.editor_height + splitter_resp.drag_delta().y)
                    .clamp(100.0, max_h);
            }
            let splitter_color = if is_splitter_hot {
                pal.accent
            } else {
                pal.border_subtle
            };
            ui.painter().hline(
                splitter_rect.x_range(),
                splitter_rect.center().y,
                Stroke::new(1.0, splitter_color),
            );
            let pill_rect = egui::Rect::from_center_size(
                splitter_rect.center(),
                egui::vec2(36.0, 3.0),
            );
            ui.painter()
                .rect_filled(pill_rect, egui::CornerRadius::same(2), splitter_color);

            // Bottom Workspace Tabs (Results Grid | ER Relationships | Execution Log)
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut self.bottom_tab,
                    BottomTab::ResultsGrid,
                    RichText::new("Results Grid").size(12.5),
                );
                ui.selectable_value(
                    &mut self.bottom_tab,
                    BottomTab::ErRelationships,
                    RichText::new("ER Diagram").size(12.5),
                );
                if ui
                    .small_button(if self.er_undocked { "↙" } else { "↗" })
                    .on_hover_text(if self.er_undocked {
                        "Redock ER Diagram"
                    } else {
                        "Undock ER Diagram into separate window"
                    })
                    .clicked()
                {
                    self.er_undocked = !self.er_undocked;
                }
                ui.selectable_value(
                    &mut self.bottom_tab,
                    BottomTab::ExecutionPlanAndLog,
                    RichText::new("Query Stats & DDL").size(12.5),
                );
                let is_sqlite = self
                    .active_session
                    .as_ref()
                    .is_some_and(|s| s.dialect() == crate::dialect::Dialect::Sqlite);
                if !is_sqlite
                    && ui
                        .selectable_value(
                            &mut self.bottom_tab,
                            BottomTab::ServerAdmin,
                            RichText::new("Server Monitor").size(12.5),
                        )
                        .clicked()
                    && self.server_processes.is_none()
                    && !self.is_server_admin_loading
                {
                    self.refresh_server_admin();
                }
            });
            ui.separator();
            self.tour.set_anchor(
                crate::tour::TourAnchor::ResultsGrid,
                ui.available_rect_before_wrap(),
            );

            match self.bottom_tab {
                BottomTab::ResultsGrid => self.render_results_grid(ui),
                BottomTab::ErRelationships => self.render_er_relationships(ui),
                BottomTab::ExecutionPlanAndLog => self.render_execution_stats(ui),
                BottomTab::ServerAdmin => self.render_server_admin(ui),
            }
        });
    }

    pub(crate) fn render_detached_viewports(&mut self, ctx: &egui::Context) {
        let palette = self.effective_palette(ctx);
        let editor_font_size = self.config.ui.editor_font_size.clamp(10.0, 28.0);
        let undocked_indices: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.undocked.then_some(i))
            .collect();

        for idx in undocked_indices {
            let Some(tab) = self.tabs.get(idx) else {
                continue;
            };
            let vid = tab.viewport_id();
            let title = format!("{} — SQL-Rusty", tab.display_title());
            let mut redock = false;
            let mut run_now = false;

            ctx.show_viewport_immediate(
                vid,
                egui::ViewportBuilder::default()
                    .with_title(title)
                    .with_inner_size([920.0, 620.0]),
                |ui, _class| {
                    if ui.ctx().input(|i| i.viewport().close_requested()) {
                        redock = true;
                    }
                    egui::CentralPanel::default().show(ui, |ui| {
                        let Some(tab) = self.tabs.get_mut(idx) else {
                            return;
                        };
                        ui.horizontal(|ui| {
                            if ui.button("Run").clicked() {
                                run_now = true;
                            }
                            if ui.button("Redock").clicked() {
                                redock = true;
                            }
                            if tab.is_running {
                                ui.spinner();
                                ui.label("Running...");
                            }
                            if let Some(res) = &tab.last_result {
                                ui.label(
                                    RichText::new(format!(
                                        "{} rows ({} ms)",
                                        res.rows.len(),
                                        res.duration_ms
                                    ))
                                    .small()
                                    .weak(),
                                );
                            }
                        });
                        ui.separator();

                        let mut layouter =
                            |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                                let mut job = crate::syntax::highlight_sql_with_palette(
                                    buf.as_str(),
                                    None,
                                    None,
                                    editor_font_size,
                                    &palette,
                                );
                                job.wrap.max_width = wrap_width;
                                ui.fonts_mut(|f| f.layout_job(job))
                            };

                        egui::ScrollArea::vertical()
                            .id_salt(("detached_sql_scroll", &tab.id))
                            .max_height(240.0)
                            .show(ui, |ui| {
                                let resp = ui.add(
                                    egui::TextEdit::multiline(&mut tab.sql)
                                        .code_editor()
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(10)
                                        .layouter(&mut layouter),
                                );
                                if resp.changed() {
                                    tab.mark_sql_mutated();
                                }
                            });

                        ui.separator();
                        if let Some(err) = &tab.last_error {
                            ui.colored_label(palette.danger, err);
                        } else if let Some(res) = &tab.last_result {
                            if res.truncated || res.rows.len() > 200 {
                                let msg = if res.truncated && res.rows.len() > 200 {
                                    format!(
                                        "Query result was truncated at the server row limit; detached preview shows the first 200 of {} loaded rows. Redock to browse all rows.",
                                        res.rows.len()
                                    )
                                } else if res.truncated {
                                    format!(
                                        "Query result was truncated at the configured row limit ({} rows loaded).",
                                        res.rows.len()
                                    )
                                } else {
                                    format!(
                                        "Detached preview shows the first 200 of {} rows. Redock to browse all rows.",
                                        res.rows.len()
                                    )
                                };
                                palette
                                    .banner_frame(palette.warning_bg, palette.warning)
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(msg)
                                                .small()
                                                .color(palette.text_primary),
                                        );
                                    });
                                ui.add_space(4.0);
                            }
                            egui::ScrollArea::both()
                                .id_salt(("detached_res_scroll", &tab.id))
                                .show(ui, |ui| {
                                    egui::Grid::new(("detached_res_grid", &tab.id))
                                        .striped(true)
                                        .show(ui, |ui| {
                                            for col in &res.columns {
                                                ui.label(RichText::new(col).strong());
                                            }
                                            ui.end_row();
                                            for row in res.rows.iter().take(200) {
                                                for cell in row {
                                                    ui.label(cell.display_text());
                                                }
                                                ui.end_row();
                                            }
                                        });
                                });
                        } else {
                            ui.label(RichText::new("No results yet.").weak());
                        }
                    });
                },
            );

            if redock && let Some(tab) = self.tabs.get_mut(idx) {
                tab.undocked = false;
            }
            if run_now {
                self.active_tab_idx = idx;
                self.execute_current_tab_query(None);
            }
        }

        if self.er_undocked {
            let mut redock_er = false;
            ctx.show_viewport_immediate(
                Self::er_viewport_id(),
                egui::ViewportBuilder::default()
                    .with_title("ER Diagram — SQL-Rusty")
                    .with_inner_size([1024.0, 720.0]),
                |ui, _class| {
                    if ui.ctx().input(|i| i.viewport().close_requested()) {
                        redock_er = true;
                    }
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.heading("ER Relationships");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Redock").clicked() {
                                        redock_er = true;
                                    }
                                },
                            );
                        });
                        ui.separator();
                        self.render_er_relationships_inner(ui);
                    });
                },
            );
            if redock_er {
                self.er_undocked = false;
            }
        }
    }
}
