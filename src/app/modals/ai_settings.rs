use super::super::*;

impl SqlRustyApp {
    pub(crate) fn render_ai_settings_modal(&mut self, ctx: &egui::Context) {
        if !self.show_ai_settings_modal {
            self.ai_settings_backup = None;
            return;
        }
        if self.ai_settings_backup.is_none() {
            self.ai_settings_backup = Some((
                self.config.ai.clone(),
                self.config.ui.clone(),
                self.config.query.clone(),
            ));
        }
        let pal = self.effective_palette(ctx);
        let mut open = !ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut should_save = false;
        let mut cancel_clicked = false;

        egui::Window::new("AI Autocomplete & Provider Settings")
            .id(egui::Id::unique("ai_settings_modal_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .default_size([520.0, 560.0])
            .min_height(260.0)
            .show(ctx, |ui| {
                let scroll_h = (ui.available_height() - 48.0).max(160.0);
                egui::ScrollArea::vertical()
                    .id_salt("ai_settings_scroll")
                    .auto_shrink([false, false])
                    .max_height(scroll_h)
                    .show(ui, |ui| {
                        ui.label("Select AI Provider for Inline Autocomplete & SQL Chat:");
                        egui::ComboBox::from_id_salt("ai_provider_combo")
                            .selected_text(self.config.ai.provider.label())
                            .width(340.0)
                            .show_ui(ui, |ui| {
                                let providers = [
                                    AiProvider::LocalSchema,
                                    AiProvider::Ollama,
                                    AiProvider::GitHubCopilot,
                                    AiProvider::OpenAiCompatible,
                                    AiProvider::Anthropic,
                                    AiProvider::Gemini,
                                    AiProvider::CliCommand,
                                ];
                                for p in providers {
                                    let label = p.label();
                                    ui.selectable_value(&mut self.config.ai.provider, p, label);
                                }
                            });

                        ui.checkbox(
                            &mut self.config.ai.enable_inline_autocomplete,
                            "Enable Copilot-style inline ghost SQL suggestions",
                        );
                        ui.checkbox(
                            &mut self.config.ai.enable_auto_error_fix,
                            "Auto-suggest AI fix on SQL error (strikethrough + ghost)",
                        );
                        ui.separator();

                        match self.config.ai.provider {
                            AiProvider::LocalSchema => {
                                ui.colored_label(
                                    pal.success,
                                    "Option 1: Local Schema Native (0ms Latency, 100% Offline)",
                                );
                                ui.label(
                                    "Runs instantly in Rust memory without network calls or cloud APIs. \
                                    Generates context-aware ghost continuations for SELECT, JOIN, WHERE, \
                                    ORDER BY, GROUP BY, INSERT, and UPDATE based on your database tables and foreign keys."
                                );
                                ui.label(
                                    RichText::new("Recommended for max typing speed, zero latency, and private offline schemas.")
                                        .small()
                                        .color(pal.muted_text),
                                );
                            }
                            AiProvider::Ollama => {
                                ui.colored_label(
                                    pal.purple,
                                    "Option 2: Ollama FIM (Fast Local Code LLM)",
                                );
                                ui.label("Ollama Endpoint URL:");
                                ui.text_edit_singleline(&mut self.config.ai.ollama_endpoint);
                                ui.label("Model Name (e.g. `qwen2.5-coder:1.5b` [recommended], `0.5b`, `7b`):");
                                ui.text_edit_singleline(&mut self.config.ai.ollama_model);
                                ui.checkbox(
                                    &mut self.config.ai.ollama_use_fim,
                                    "Enable native FIM (Fill-In-The-Middle) prompt mode for code models",
                                );
                                ui.label(
                                    RichText::new("Tip: `qwen2.5-coder:1.5b` with FIM responds in ~80-150ms on local hardware.")
                                        .small()
                                        .color(pal.muted_text),
                                );
                            }
                            AiProvider::GitHubCopilot => {
                                ui.colored_label(
                                    pal.accent_text,
                                    "Option 3: GitHub Copilot (Official Subscription)",
                                );

                                let is_logged_in = !self.config.ai.copilot_github_token.trim().is_empty();
                                if is_logged_in {
                                    ui.horizontal(|ui| {
                                        ui.colored_label(pal.success, "Logged In & Ready");
                                        if ui.button("Disconnect").clicked() {
                                            self.config.ai.copilot_github_token.clear();
                                            self.config.ai.copilot_session_token.clear();
                                            self.config.ai.copilot_token_expires_at = 0;
                                            crate::ai::clear_copilot_token_cache();
                                            self.copilot_auth_status = "Disconnected from GitHub Copilot.".to_string();
                                        }
                                    });
                                    ui.label("Copilot Model Engine:");
                                    egui::ComboBox::from_id_salt("copilot_model_combo")
                                        .selected_text(&self.config.ai.copilot_model)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut self.config.ai.copilot_model, "gpt-4o".to_string(), "gpt-4o (Smartest)");
                                            ui.selectable_value(&mut self.config.ai.copilot_model, "gpt-3.5-turbo".to_string(), "gpt-3.5-turbo (Ultra-fast)");
                                            ui.selectable_value(&mut self.config.ai.copilot_model, "claude-3.5-sonnet".to_string(), "claude-3.5-sonnet");
                                        });
                                } else {
                                    ui.label("Log in using your GitHub account with active Copilot subscription:");
                                    if self.is_copilot_authenticating {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            ui.label("Connecting to GitHub...");
                                        });
                                    } else if let Some(dev) = &self.copilot_device_code_data {
                                        pal.compact_card_frame().show(ui, |ui| {
                                            ui.label(RichText::new("Step 1: Open verification page").strong());
                                            if ui.button("Open https://github.com/login/device in Browser").clicked() {
                                                ui.ctx().open_url(egui::OpenUrl::new_tab(&dev.verification_uri));
                                            }
                                            ui.add_space(4.0);
                                            ui.label(RichText::new("Step 2: Enter this one-time code:").strong());
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&dev.user_code)
                                                        .size(20.0)
                                                        .strong()
                                                        .color(pal.warning),
                                                );
                                                if ui.button("Copy Code").clicked() {
                                                    ui.ctx().copy_text(dev.user_code.clone());
                                                    self.status_banner = "Copied device code to clipboard!".to_string();
                                                }
                                            });
                                            ui.add_space(4.0);
                                            ui.label(RichText::new("Step 3: Click once approved in browser:").strong());
                                            if ui.button("Check / Confirm Authorization").clicked() {
                                                let device_code = dev.device_code.clone();
                                                let tx = self.tx.clone();
                                                self.is_copilot_authenticating = true;
                                                self.rt.spawn(async move {
                                                    let res = crate::ai::poll_copilot_device_token(&device_code).await;
                                                    let outcome = match res {
                                                        Ok(Ok(token)) => Ok(token),
                                                        Ok(Err(err_msg)) => Err(err_msg),
                                                        Err(e) => Err(format!("{e:#}")),
                                                    };
                                                    let _ = tx.send(AsyncEvent::CopilotPollFinished(outcome));
                                                });
                                            }
                                        });
                                    } else if ui.button("Connect with GitHub (Device Code)").clicked() {
                                        self.is_copilot_authenticating = true;
                                        let tx = self.tx.clone();
                                        self.rt.spawn(async move {
                                            let res = crate::ai::request_copilot_device_code()
                                                .await
                                                .map_err(|e| format!("{e:#}"));
                                            let _ = tx.send(AsyncEvent::CopilotDeviceCodeReady(res));
                                        });
                                    }

                                    ui.collapsing("Or paste GitHub Token manually", |ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.config.ai.copilot_github_token)
                                                .password(true)
                                                .hint_text("ghu_... or personal access token"),
                                        );
                                        ui.label(
                                            RichText::new("Accepts personal token or ghu_ OAuth token with Copilot access.")
                                                .small()
                                                .color(pal.muted_text),
                                        );
                                    });

                                    if !self.copilot_auth_status.is_empty() {
                                        ui.colored_label(pal.warning, &self.copilot_auth_status);
                                    }
                                }
                            }
                            AiProvider::OpenAiCompatible => {
                                ui.label("Base URL (OpenAI, Groq, OpenRouter, vLLM):");
                                ui.text_edit_singleline(&mut self.config.ai.openai_base_url);
                                ui.label("API Key:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.config.ai.openai_api_key)
                                        .password(true),
                                );
                                ui.label("Model Name:");
                                ui.text_edit_singleline(&mut self.config.ai.openai_model);
                            }
                            AiProvider::Anthropic => {
                                ui.label("Anthropic API Key:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.config.ai.anthropic_api_key)
                                        .password(true),
                                );
                                ui.label("Claude Model:");
                                ui.text_edit_singleline(&mut self.config.ai.anthropic_model);
                            }
                            AiProvider::Gemini => {
                                ui.label("Google Gemini API Key:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.config.ai.gemini_api_key)
                                        .password(true),
                                );
                                ui.label("Gemini Model:");
                                ui.text_edit_singleline(&mut self.config.ai.gemini_model);
                            }
                            AiProvider::CliCommand => {
                                ui.label(
                                    "Local CLI Command (e.g. `agy`, `llm`, `ollama run qwen2.5-coder`):",
                                );
                                ui.text_edit_singleline(&mut self.config.ai.cli_command);
                                ui.checkbox(
                                    &mut self.config.ai.cli_pass_via_stdin,
                                    "Pass prompt via STDIN (uncheck to pass as final CLI argument)",
                                );
                            }
                        }

                        ui.separator();
                        ui.label(RichText::new("Performance & Inline Latency").strong());
                        ui.horizontal(|ui| {
                            ui.label("Debounce Delay:");
                            ui.add(
                                egui::Slider::new(&mut self.config.ai.autocomplete_debounce_ms, 50..=600)
                                    .suffix(" ms"),
                            );
                        });
                        ui.label(
                            RichText::new("150–200 ms recommended for fast, natural response while typing.")
                                .small()
                                .color(pal.muted_text),
                        );

                        ui.horizontal(|ui| {
                            ui.label("Max Completion Tokens:");
                            ui.add(
                                egui::Slider::new(&mut self.config.ai.autocomplete_max_tokens, 15..=100)
                                    .suffix(" tokens"),
                            );
                        });
                        ui.label(
                            RichText::new("Capping at 25–40 tokens cuts LLM inference time by ~75%.")
                                .small()
                                .color(pal.muted_text),
                        );

                        ui.separator();
                        ui.label(RichText::new("Query Execution").strong());
                        ui.horizontal(|ui| {
                            ui.label("Query Timeout (seconds, 0 = none):");
                            ui.add(
                                egui::DragValue::new(&mut self.config.query.timeout_secs)
                                    .range(0..=3600)
                                    .speed(1.0),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Max Rows per Result:");
                            ui.add(
                                egui::DragValue::new(&mut self.config.query.max_rows)
                                    .range(100..=1_000_000)
                                    .speed(100.0),
                            );
                        });
                        ui.checkbox(
                            &mut self.config.ui.vim_mode,
                            "Enable Vim Mode in SQL Editor",
                        );

                        ui.add_space(6.0);
                        ui.label(RichText::new(rust_i18n::t!("settings.appearance")).strong());
                        ui.horizontal(|ui| {
                            ui.label(rust_i18n::t!("settings.language"));
                            let lang_label = match self.config.ui.language.as_str() {
                                "en" => rust_i18n::t!("settings.lang_en"),
                                "es" => rust_i18n::t!("settings.lang_es"),
                                _ => rust_i18n::t!("settings.lang_system"),
                            };
                            let mut changed = false;
                            egui::ComboBox::from_id_salt("settings_language_combo")
                                .selected_text(lang_label)
                                .show_ui(ui, |ui| {
                                    changed |= ui
                                        .selectable_value(
                                            &mut self.config.ui.language,
                                            "system".to_string(),
                                            rust_i18n::t!("settings.lang_system"),
                                        )
                                        .changed();
                                    changed |= ui
                                        .selectable_value(
                                            &mut self.config.ui.language,
                                            "en".to_string(),
                                            rust_i18n::t!("settings.lang_en"),
                                        )
                                        .changed();
                                    changed |= ui
                                        .selectable_value(
                                            &mut self.config.ui.language,
                                            "es".to_string(),
                                            rust_i18n::t!("settings.lang_es"),
                                        )
                                        .changed();
                                });
                            if changed {
                                crate::apply_locale(&self.config.ui.language);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(rust_i18n::t!("settings.theme"));
                            for pref in [
                                crate::config::ThemePreference::Dark,
                                crate::config::ThemePreference::Light,
                                crate::config::ThemePreference::System,
                            ] {
                                let sel = self.config.ui.theme == pref;
                                if ui.add(pal.pill_button(pref.label(), sel)).clicked() {
                                    self.config.ui.theme = pref;
                                }
                            }
                        });
                        ui.add_space(4.0);
                        pal.section_header(ui, "Dark Theme Preset");
                        ui.horizontal_wrapped(|ui| {
                            for preset in crate::config::DarkThemePreset::all() {
                                let sel = self.config.ui.dark_preset == preset;
                                let swatches = preset.preview_swatches();
                                let frame = egui::Frame::new()
                                    .fill(if sel { pal.accent_bg } else { pal.card_bg })
                                    .stroke(Stroke::new(
                                        if sel { 1.5 } else { 1.0 },
                                        if sel {
                                            pal.border_active
                                        } else {
                                            pal.card_border
                                        },
                                    ))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(8, 5));
                                let resp = frame
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 3.0;
                                            for (r, g, b) in swatches {
                                                let (rect, _) = ui.allocate_exact_size(
                                                    egui::vec2(10.0, 10.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().circle_filled(
                                                    rect.center(),
                                                    4.5,
                                                    Color32::from_rgb(r, g, b),
                                                );
                                            }
                                            ui.add_space(3.0);
                                            ui.label(
                                                RichText::new(preset.label())
                                                    .size(11.5)
                                                    .color(if sel {
                                                        pal.accent_text
                                                    } else {
                                                        pal.text_primary
                                                    }),
                                            );
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());
                                if resp.clicked() {
                                    self.config.ui.dark_preset = preset;
                                    if self.config.ui.theme == crate::config::ThemePreference::Light
                                    {
                                        self.config.ui.theme = crate::config::ThemePreference::Dark;
                                    }
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label("UI Density:");
                            for density in crate::config::UiDensity::all() {
                                let sel = self.config.ui.density == density;
                                if ui.add(pal.pill_button(density.label(), sel)).clicked() {
                                    self.config.ui.density = density;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(rust_i18n::t!("settings.ui_scale"));
                            ui.add(
                                egui::Slider::new(&mut self.config.ui.ui_scale, 0.75..=2.0)
                                    .step_by(0.05)
                                    .suffix("x"),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(rust_i18n::t!("settings.editor_font_size"));
                            ui.add(
                                egui::Slider::new(&mut self.config.ui.editor_font_size, 10.0..=28.0)
                                    .step_by(1.0)
                                    .suffix(" px"),
                            );
                        });
                        ui.checkbox(
                            &mut self.config.ui.show_line_numbers,
                            "Show line numbers gutter in SQL editor",
                        );
                    });

                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(pal.primary_button("Save Configuration")).clicked() {
                        should_save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel_clicked = true;
                    }
                });
            });

        if should_save {
            self.ai_settings_backup = None;
            if let Err(e) = self.config.save_with_secrets() {
                self.status_banner = format!("Saved AI settings, but keyring error: {e}");
            } else {
                self.status_banner = format!(
                    "Saved AI configuration ({})",
                    self.config.ai.provider.label()
                );
            }
            self.show_ai_settings_modal = false;
        } else if !open || cancel_clicked {
            if let Some((ai, ui_cfg, query_cfg)) = self.ai_settings_backup.take() {
                self.config.ai = ai;
                self.config.ui = ui_cfg;
                self.config.query = query_cfg;
                crate::apply_locale(&self.config.ui.language);
            }
            self.show_ai_settings_modal = false;
        }
    }
}
