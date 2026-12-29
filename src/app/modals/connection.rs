use super::super::*;

impl SqlRustyApp {
    pub(crate) fn render_connection_modal(&mut self, ctx: &egui::Context) {
        if !self.show_connection_modal {
            return;
        }
        let pal = self.effective_palette(ctx);
        let mut open = self.show_connection_modal;
        let esc_pressed = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut save_and_connect = false;
        let mut save_only = false;
        let show_pwd_id = egui::Id::unique("conn_modal_show_pwd");
        let mut show_pwd = ctx
            .data(|d| d.get_temp::<bool>(show_pwd_id))
            .unwrap_or(false);

        let is_sqlite = self.editing_connection.dialect == crate::dialect::Dialect::Sqlite;
        let validation_err: Option<&'static str> = if self.editing_connection.name.trim().is_empty()
        {
            Some("Connection name is required.")
        } else if is_sqlite && self.editing_connection.sqlite_path.trim().is_empty() {
            Some("SQLite file path is required (or enter :memory:).")
        } else if !is_sqlite && self.editing_connection.host.trim().is_empty() {
            Some("Host / IP is required.")
        } else if !is_sqlite && self.editing_connection.port == 0 {
            Some("Port must be between 1 and 65535.")
        } else {
            None
        };

        let mut window = egui::Window::new(rust_i18n::t!("conn_modal.title"))
            .id(egui::Id::unique("connection_modal_window"))
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .default_size([520.0, 560.0])
            .min_height(260.0);
        if !self.testing_connection {
            window = window.open(&mut open);
        }

        window.show(ctx, |ui| {
            let scroll_h = (ui.available_height() - 48.0).max(160.0);
            egui::ScrollArea::vertical()
                .id_salt("conn_modal_form_scroll")
                .auto_shrink([false, false])
                .max_height(scroll_h)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(rust_i18n::t!("conn_modal.engine"));
                        egui::ComboBox::from_id_salt("conn_dialect_combo")
                            .selected_text(self.editing_connection.dialect.display_name())
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_value(
                                        &mut self.editing_connection.dialect,
                                        crate::dialect::Dialect::MySql,
                                        crate::dialect::Dialect::MySql.display_name(),
                                    )
                                    .clicked()
                                    && self.editing_connection.port == 5432
                                {
                                    self.editing_connection.port = 3306;
                                    if self.editing_connection.user == "postgres" {
                                        self.editing_connection.user = "root".to_string();
                                    }
                                }
                                if ui
                                    .selectable_value(
                                        &mut self.editing_connection.dialect,
                                        crate::dialect::Dialect::Postgres,
                                        crate::dialect::Dialect::Postgres.display_name(),
                                    )
                                    .clicked()
                                    && self.editing_connection.port == 3306
                                {
                                    self.editing_connection.port = 5432;
                                    if self.editing_connection.user == "root" {
                                        self.editing_connection.user = "postgres".to_string();
                                    }
                                }
                                ui.selectable_value(
                                    &mut self.editing_connection.dialect,
                                    crate::dialect::Dialect::Sqlite,
                                    crate::dialect::Dialect::Sqlite.display_name(),
                                );
                            });
                    });
                    ui.separator();

                    egui::Grid::new("conn_form_grid")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Connection Name:");
                            ui.text_edit_singleline(&mut self.editing_connection.name);
                            ui.end_row();

                            if is_sqlite {
                                ui.label("SQLite File:");
                                ui.horizontal(|ui| {
                                    ui.text_edit_singleline(
                                        &mut self.editing_connection.sqlite_path,
                                    );
                                    if ui.small_button("Browse...").clicked()
                                        && let Some(path) = rfd::FileDialog::new()
                                            .add_filter("SQLite", &["sqlite", "sqlite3", "db"])
                                            .pick_file()
                                    {
                                        self.editing_connection.sqlite_path =
                                            path.display().to_string();
                                    }
                                    if ui.small_button("New File...").clicked()
                                        && let Some(path) = rfd::FileDialog::new()
                                            .set_file_name("database.sqlite3")
                                            .add_filter("SQLite", &["sqlite", "sqlite3", "db"])
                                            .save_file()
                                    {
                                        self.editing_connection.sqlite_path =
                                            path.display().to_string();
                                    }
                                });
                                ui.end_row();
                            } else {
                                ui.label("Host / IP:");
                                ui.text_edit_singleline(&mut self.editing_connection.host);
                                ui.end_row();

                                ui.label("Port:");
                                ui.add(
                                    egui::DragValue::new(&mut self.editing_connection.port)
                                        .range(1..=65535),
                                );
                                ui.end_row();

                                ui.label("Username:");
                                ui.text_edit_singleline(&mut self.editing_connection.user);
                                ui.end_row();

                                ui.label("Password:");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut self.editing_connection.password,
                                        )
                                        .password(!show_pwd),
                                    );
                                    if ui
                                        .small_button(if show_pwd { "Hide" } else { "Show" })
                                        .on_hover_text("Toggle password visibility")
                                        .clicked()
                                    {
                                        show_pwd = !show_pwd;
                                    }
                                });
                                ui.end_row();

                                ui.label("Default Database:");
                                ui.text_edit_singleline(
                                    &mut self.editing_connection.default_database,
                                );
                                ui.end_row();
                            }

                            ui.label("Environment Badge:");
                            egui::ComboBox::from_id_salt("env_badge_modal_combo")
                                .selected_text(self.editing_connection.environment.label())
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.editing_connection.environment,
                                        Environment::Development,
                                        "Development (Dev)",
                                    );
                                    ui.selectable_value(
                                        &mut self.editing_connection.environment,
                                        Environment::Staging,
                                        "Staging",
                                    );
                                    ui.selectable_value(
                                        &mut self.editing_connection.environment,
                                        Environment::Production,
                                        "Production (Strict Guard)",
                                    );
                                });
                            ui.end_row();

                            ui.label("Security Mode:");
                            ui.checkbox(
                                &mut self.editing_connection.read_only,
                                "Read-Only (Prevent write queries)",
                            )
                            .on_hover_text("When checked, blocks all INSERT, UPDATE, DELETE, DROP, and ALTER queries.");
                            ui.end_row();

                            if !is_sqlite {
                                ui.label("SSL Mode:");
                                ui.vertical(|ui| {
                                    egui::ComboBox::from_id_salt("ssl_mode_combo")
                                        .selected_text(self.editing_connection.ssl_mode.label())
                                        .show_ui(ui, |ui| {
                                            for mode in [
                                                SslMode::Disabled,
                                                SslMode::Preferred,
                                                SslMode::Required,
                                                SslMode::VerifyCa,
                                                SslMode::VerifyIdentity,
                                            ] {
                                                ui.selectable_value(
                                                    &mut self.editing_connection.ssl_mode,
                                                    mode.clone(),
                                                    mode.label(),
                                                );
                                            }
                                        });
                                    ui.label(
                                        RichText::new(
                                            self.editing_connection.ssl_mode.description(),
                                        )
                                        .small()
                                        .weak(),
                                    );
                                });
                                ui.end_row();

                                if matches!(
                                    self.editing_connection.ssl_mode,
                                    SslMode::Required | SslMode::VerifyCa | SslMode::VerifyIdentity
                                ) {
                                    ui.label("CA Certificate:");
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.editing_connection.ssl_ca_path,
                                            )
                                            .hint_text("/path/to/ca.pem")
                                            .desired_width(210.0),
                                        );
                                        if ui.button("Browse...").clicked()
                                            && let Some(p) = rfd::FileDialog::new()
                                                .add_filter("PEM", &["pem", "crt", "key"])
                                                .pick_file()
                                        {
                                            self.editing_connection.ssl_ca_path =
                                                p.display().to_string();
                                        }
                                    });
                                    ui.end_row();

                                    ui.label("Client Certificate:");
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.editing_connection.ssl_client_cert_path,
                                            )
                                            .hint_text("/path/to/client-cert.pem")
                                            .desired_width(210.0),
                                        );
                                        if ui.button("Browse...").clicked()
                                            && let Some(p) = rfd::FileDialog::new()
                                                .add_filter("PEM", &["pem", "crt", "key"])
                                                .pick_file()
                                        {
                                            self.editing_connection.ssl_client_cert_path =
                                                p.display().to_string();
                                        }
                                    });
                                    ui.end_row();

                                    ui.label("Client Key:");
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.editing_connection.ssl_client_key_path,
                                            )
                                            .hint_text("/path/to/client-key.pem")
                                            .desired_width(210.0),
                                        );
                                        if ui.button("Browse...").clicked()
                                            && let Some(p) = rfd::FileDialog::new()
                                                .add_filter("PEM", &["pem", "crt", "key"])
                                                .pick_file()
                                        {
                                            self.editing_connection.ssl_client_key_path =
                                                p.display().to_string();
                                        }
                                    });
                                    ui.end_row();
                                }

                                if self.editing_connection.ssl_mode == SslMode::Required {
                                    ui.label("Trust Certificates:");
                                    ui.checkbox(
                                        &mut self.editing_connection.ssl_accept_invalid_certs,
                                        "Accept invalid certificates",
                                    )
                                    .on_hover_text("Accept self-signed or internal CA SSL certificates (prevents UnknownIssuer error).");
                                    ui.end_row();
                                }
                            }
                        });

                    if !is_sqlite {
                        ui.separator();
                        ui.checkbox(
                            &mut self.editing_connection.ssh.enabled,
                            "Enable SSH Tunnel Port Forwarding (`ssh -N -L`)",
                        );
                        if self.editing_connection.ssh.enabled {
                            egui::Grid::new("ssh_form_grid")
                                .num_columns(2)
                                .spacing([12.0, 6.0])
                                .show(ui, |ui| {
                                    ui.label("SSH Host:");
                                    ui.text_edit_singleline(
                                        &mut self.editing_connection.ssh.ssh_host,
                                    );
                                    ui.end_row();

                                    ui.label("SSH Port:");
                                    ui.add(egui::DragValue::new(
                                        &mut self.editing_connection.ssh.ssh_port,
                                    ));
                                    ui.end_row();

                                    ui.label("SSH User:");
                                    ui.text_edit_singleline(
                                        &mut self.editing_connection.ssh.ssh_user,
                                    );
                                    ui.end_row();

                                    ui.label("SSH Private Key:");
                                    ui.horizontal(|ui| {
                                        ui.text_edit_singleline(
                                            &mut self.editing_connection.ssh.ssh_key_path,
                                        );
                                        if ui
                                            .small_button("Browse...")
                                            .on_hover_text("Browse SSH private key file")
                                            .clicked()
                                        {
                                            let default_dir = dirs::home_dir()
                                                .map(|h| h.join(".ssh"))
                                                .unwrap_or_else(|| std::path::PathBuf::from("/"));
                                            if let Some(path) = rfd::FileDialog::new()
                                                .set_directory(default_dir)
                                                .pick_file()
                                            {
                                                self.editing_connection.ssh.ssh_key_path =
                                                    path.to_string_lossy().to_string();
                                            }
                                        }
                                    });
                                    ui.end_row();
                                });
                        }
                    }

                    // Test Connection Result feedback
                    if self.testing_connection {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Testing connection (handshake, SSH tunnel & auth)...")
                                    .color(pal.accent_text),
                            );
                        });
                    } else if let Some(res) = &self.test_connection_result {
                        ui.add_space(8.0);
                        match res {
                            Ok(msg) => {
                                pal.banner_frame(pal.success_bg, pal.success)
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("[OK]")
                                                    .color(pal.success)
                                                    .strong(),
                                            );
                                            ui.label(
                                                RichText::new(msg)
                                                    .color(pal.text_primary)
                                                    .small(),
                                            );
                                        });
                                    });
                            }
                            Err(err) => {
                                pal.banner_frame(pal.danger_bg, pal.danger)
                                    .show(ui, |ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new("[FAIL] Connection Failed")
                                                    .color(pal.danger)
                                                    .strong(),
                                            );
                                            ui.label(
                                                RichText::new(err)
                                                    .color(pal.text_primary)
                                                    .small(),
                                            );
                                            if err.contains("Permission denied")
                                                || err.contains("SSH")
                                            {
                                                ui.add_space(2.0);
                                                ui.label(
                                                    RichText::new("Tip: For AWS EC2 / Amazon Linux bastion, SSH User is usually 'ec2-user' (not 'ubuntu'). Verify key file path and permissions.")
                                                        .color(pal.warning)
                                                        .small(),
                                                );
                                            }
                                        });
                                    });
                            }
                        }
                    }
                });

            if let Some(err_msg) = validation_err {
                ui.add_space(4.0);
                ui.label(RichText::new(err_msg).small().color(pal.danger));
            }

            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.testing_connection && validation_err.is_none(),
                        egui::Button::new("Test Connection"),
                    )
                    .on_hover_text("Test network, SSH tunnel, credentials and database ping")
                    .clicked()
                {
                    self.testing_connection = true;
                    self.test_connection_result = None;
                    let mut test_prof = self.editing_connection.clone();
                    if let Some((h, p)) = test_prof
                        .ssh
                        .ssh_host
                        .trim()
                        .split_once(':')
                        .map(|(h, p)| (h.trim().to_string(), p.trim().to_string()))
                    {
                        test_prof.ssh.ssh_host = h;
                        if let Ok(port) = p.parse::<u16>() {
                            test_prof.ssh.ssh_port = port;
                        }
                    }
                    self.test_conn_req_id = self.test_conn_req_id.wrapping_add(1);
                    let req_id = self.test_conn_req_id;
                    let tx = self.tx.clone();
                    self.rt.spawn(async move {
                        let result = match ActiveSession::connect(test_prof).await {
                            Ok(session) => {
                                let (ssl_ver, ssl_cipher) = session.tls_status().await;
                                let tls_line = match (ssl_ver, ssl_cipher) {
                                    (Some(ver), Some(c)) => format!("\n• TLS: {ver} ({c})"),
                                    (Some(ver), None) => format!("\n• TLS: {ver}"),
                                    _ => "\n• TLS: Disabled / Plaintext".to_string(),
                                };
                                let (version_sql, engine_label) = match session.dialect() {
                                    crate::dialect::Dialect::MySql => (
                                        "SELECT VERSION(), CURRENT_USER();",
                                        "MySQL/MariaDB Version",
                                    ),
                                    crate::dialect::Dialect::Postgres => (
                                        "SELECT version(), current_user;",
                                        "PostgreSQL Version",
                                    ),
                                    crate::dialect::Dialect::Sqlite => (
                                        "SELECT sqlite_version(), 'local';",
                                        "SQLite Version",
                                    ),
                                };
                                match session.execute_query("", version_sql, None, None).await {
                                    Ok(qr) => {
                                        let v = qr
                                            .rows
                                            .first()
                                            .and_then(|r| r.first())
                                            .map(|val| val.display_text())
                                            .unwrap_or_else(|| "Unknown".to_string());
                                        let u = qr
                                            .rows
                                            .first()
                                            .and_then(|r| r.get(1))
                                            .map(|val| val.display_text())
                                            .unwrap_or_else(|| "Unknown".to_string());
                                        Ok(format!("Connection successful!\n• {engine_label}: {v}\n• Authenticated User: {u}{tls_line}"))
                                    }
                                    Err(_) => Ok(format!("Connection successful (handshake & auth succeeded)!{tls_line}")),
                                }
                            }
                            Err(e) => Err(format!("{e:#}")),
                        };
                        let _ = tx.send(AsyncEvent::TestConnectionResult { req_id, result });
                    });
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            validation_err.is_none(),
                            pal.primary_button("Save & Connect"),
                        )
                        .clicked()
                    {
                        save_and_connect = true;
                    }
                    if ui
                        .add_enabled(validation_err.is_none(), egui::Button::new("Save"))
                        .clicked()
                    {
                        save_only = true;
                    }
                });
            });
        });

        ctx.data_mut(|d| d.insert_temp(show_pwd_id, show_pwd));

        if !self.testing_connection && (!open || esc_pressed) {
            self.show_connection_modal = false;
            self.test_connection_result = None;
            self.testing_connection = false;
            self.test_conn_req_id = self.test_conn_req_id.wrapping_add(1);
            ctx.data_mut(|d| d.insert_temp(show_pwd_id, false));
        }

        if (save_and_connect || save_only) && validation_err.is_none() {
            let mut prof = self.editing_connection.clone();
            prof.name = prof.name.trim().to_string();
            prof.host = prof.host.trim().to_string();
            prof.sqlite_path = prof.sqlite_path.trim().to_string();
            if let Some((h, p)) = prof
                .ssh
                .ssh_host
                .trim()
                .split_once(':')
                .map(|(h, p)| (h.trim().to_string(), p.trim().to_string()))
            {
                prof.ssh.ssh_host = h;
                if let Ok(port) = p.parse::<u16>() {
                    prof.ssh.ssh_port = port;
                }
            }

            let mut conn_params_changed = false;
            if let Some(existing) = self.config.connections.iter_mut().find(|c| c.id == prof.id) {
                conn_params_changed = existing.dialect != prof.dialect
                    || existing.host != prof.host
                    || existing.port != prof.port
                    || existing.user != prof.user
                    || existing.password != prof.password
                    || existing.default_database != prof.default_database
                    || existing.sqlite_path != prof.sqlite_path
                    || existing.ssl_mode != prof.ssl_mode
                    || existing.ssl_ca_path != prof.ssl_ca_path
                    || existing.ssl_client_cert_path != prof.ssl_client_cert_path
                    || existing.ssl_client_key_path != prof.ssl_client_key_path
                    || existing.ssl_accept_invalid_certs != prof.ssl_accept_invalid_certs
                    || existing.ssh.enabled != prof.ssh.enabled
                    || existing.ssh.ssh_host != prof.ssh.ssh_host
                    || existing.ssh.ssh_port != prof.ssh.ssh_port
                    || existing.ssh.ssh_user != prof.ssh.ssh_user
                    || existing.ssh.ssh_key_path != prof.ssh.ssh_key_path;
                *existing = prof.clone();
            } else {
                self.config.connections.push(prof.clone());
            }

            let mut updated_open_ws = false;
            for ws in &mut self.open_workspaces {
                if ws.profile_id == prof.id {
                    ws.title = prof.name.clone();
                    updated_open_ws = true;
                }
            }

            if let Err(e) = self.config.save_with_secrets() {
                self.status_banner = format!("Saved connection metadata, but keyring error: {e}");
            } else if updated_open_ws && conn_params_changed && !save_and_connect {
                self.status_banner = format!(
                    "Saved '{}'. Reconnect open session to apply updated connection settings.",
                    prof.name
                );
            }
            self.show_connection_modal = false;
            self.test_connection_result = None;
            ctx.data_mut(|d| d.insert_temp(show_pwd_id, false));

            if save_and_connect {
                self.connect_to_profile(prof);
            }
        }
    }

    pub(crate) fn render_delete_connection_confirm_modal(&mut self, ctx: &egui::Context) {
        let Some((conn_id, conn_name)) = self.pending_delete_connection.clone() else {
            return;
        };

        let pal = self.effective_palette(ctx);
        let mut confirmed = false;
        let mut cancelled = false;

        let modal_resp = egui::Modal::new(egui::Id::unique("delete_connection_confirm_modal"))
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.heading("Move Connection to Recycle Bin");
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Move connection \"{conn_name}\" to the Recycle Bin?"
                    ))
                    .strong(),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("You can restore it later from the Recycle Bin.")
                        .small()
                        .color(pal.muted_text),
                );
                ui.add_space(12.0);
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(pal.danger_button("Move to Trash")).clicked() {
                        confirmed = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancelled = true;
                    }
                });
            });

        if confirmed {
            let matching_indices: Vec<usize> = self
                .open_workspaces
                .iter()
                .enumerate()
                .filter_map(|(i, ws)| (ws.profile_id == conn_id).then_some(i))
                .collect();
            for i in matching_indices.into_iter().rev() {
                self.close_workspace(i);
            }
            if let Some(pos) = self.config.connections.iter().position(|c| c.id == conn_id) {
                let profile = self.config.connections.remove(pos);
                self.config.trashed_connections.insert(
                    0,
                    TrashedConnection {
                        profile,
                        deleted_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                    },
                );
                let _ = self.config.save_preferences();
                self.status_banner = format!("Moved connection '{conn_name}' to Recycle Bin.");
            }
            self.pending_delete_connection = None;
        } else if modal_resp.should_close() || cancelled {
            self.pending_delete_connection = None;
        }
    }

    pub(crate) fn render_connection_trash_modal(&mut self, ctx: &egui::Context) {
        if !self.show_connection_trash_modal {
            return;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_connection_trash_modal = false;
            return;
        }

        let pal = self.effective_palette(ctx);
        let mut open = self.show_connection_trash_modal;
        let mut restore_idx: Option<usize> = None;
        let mut purge_idx: Option<usize> = None;
        let mut empty_all = false;

        egui::Window::new("Connection Recycle Bin")
            .id(egui::Id::unique("connection_trash_modal_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .default_width(520.0)
            .show(ctx, |ui| {
                if self.config.trashed_connections.is_empty() {
                    ui.add_space(16.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Recycle Bin is empty.")
                                .italics()
                                .color(pal.muted_text),
                        );
                    });
                    ui.add_space(16.0);
                    return;
                }

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} deleted connection(s)",
                            self.config.trashed_connections.len()
                        ))
                        .small()
                        .color(pal.muted_text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(pal.danger_button("Empty Trash")).clicked() {
                            empty_all = true;
                        }
                    });
                });
                ui.separator();

                let trash_h = ui.available_height().max(160.0);
                egui::ScrollArea::vertical()
                    .id_salt("connection_trash_scroll")
                    .auto_shrink([false, false])
                    .max_height(trash_h)
                    .show(ui, |ui| {
                        for (idx, item) in self.config.trashed_connections.iter().enumerate() {
                            pal.compact_card_frame().show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(&item.profile.name)
                                                .strong()
                                                .color(pal.text_primary),
                                        );
                                        let subtitle = if item.profile.dialect
                                            == crate::dialect::Dialect::Sqlite
                                        {
                                            let path_str = if item.profile.sqlite_path.is_empty() {
                                                ":memory:"
                                            } else {
                                                item.profile.sqlite_path.as_str()
                                            };
                                            format!(
                                                "SQLite: {path_str} • deleted {}",
                                                item.deleted_at
                                            )
                                        } else {
                                            format!(
                                                "{}@{}:{}/{} • deleted {}",
                                                item.profile.user,
                                                item.profile.host,
                                                item.profile.port,
                                                item.profile.default_database,
                                                item.deleted_at
                                            )
                                        };
                                        ui.label(
                                            RichText::new(subtitle).small().color(pal.muted_text),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button(
                                                    RichText::new("Delete Forever")
                                                        .color(pal.danger),
                                                )
                                                .clicked()
                                            {
                                                purge_idx = Some(idx);
                                            }
                                            if ui.add(pal.primary_button("Restore")).clicked() {
                                                restore_idx = Some(idx);
                                            }
                                        },
                                    );
                                });
                            });
                            ui.add_space(4.0);
                        }
                    });
            });

        self.show_connection_trash_modal = open;

        if empty_all {
            let ids: Vec<String> = self
                .config
                .trashed_connections
                .drain(..)
                .map(|t| t.profile.id)
                .collect();
            for id in ids {
                let _ = crate::config::delete_secret(&format!("conn_pwd_{id}"));
            }
            let _ = self.config.save_preferences();
            self.status_banner = "Emptied Connection Recycle Bin.".to_string();
        } else if let Some(idx) = restore_idx {
            if idx < self.config.trashed_connections.len() {
                let mut item = self.config.trashed_connections.remove(idx);
                if item.profile.password.is_empty()
                    && let Some(sec) =
                        crate::config::get_secret(&format!("conn_pwd_{}", item.profile.id))
                {
                    item.profile.password = sec;
                }
                let name = item.profile.name.clone();
                self.config.connections.push(item.profile);
                let _ = self.config.save_preferences();
                self.status_banner = format!("Restored connection '{name}'.");
            }
        } else if let Some(idx) = purge_idx
            && idx < self.config.trashed_connections.len()
        {
            let item = self.config.trashed_connections.remove(idx);
            let _ = crate::config::delete_secret(&format!("conn_pwd_{}", item.profile.id));
            let _ = self.config.save_preferences();
            self.status_banner = format!("Permanently deleted connection '{}'.", item.profile.name);
        }
    }
}
