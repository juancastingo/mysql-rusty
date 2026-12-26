use super::super::super::*;

impl MysqlRustyApp {
    pub(crate) fn render_sql_dump_modal(&mut self, ctx: &egui::Context) {
        if !self.show_sql_dump_modal {
            return;
        }
        let pal = self.effective_palette(ctx);
        let active_prof = self
            .active_profile_id
            .as_ref()
            .and_then(|id| self.config.connections.iter().find(|p| &p.id == id))
            .cloned();
        let is_read_only = active_prof.as_ref().is_some_and(|p| p.read_only);
        let is_prod = active_prof
            .as_ref()
            .is_some_and(|p| p.environment == Environment::Production);
        let dialect = self
            .active_session
            .as_ref()
            .map(|s| s.dialect())
            .unwrap_or_default();

        let mut open = self.show_sql_dump_modal;
        let esc_pressed = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut trigger_export = false;
        let mut trigger_save_file = false;
        let mut trigger_import_file = false;

        let mut window = egui::Window::new("SQL Dump Export & Import")
            .id(egui::Id::unique("sql_dump_modal_window"))
            .collapsible(false)
            .resizable(true)
            .default_width(680.0)
            .default_height(460.0);
        if !self.dump_is_busy {
            window = window.open(&mut open);
        }

        window.show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.dump_include_drop, "Include DROP TABLE IF EXISTS");
                ui.checkbox(&mut self.dump_include_data, "Include Data (INSERTs)");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let import_btn = ui
                        .add_enabled(
                            !self.dump_is_busy && !is_read_only,
                            egui::Button::new("Import / Run .sql File..."),
                        )
                        .on_disabled_hover_text(if is_read_only {
                            "Disabled on read-only connections"
                        } else {
                            "Wait for the current SQL operation to finish"
                        });
                    if import_btn.clicked() {
                        trigger_import_file = true;
                    }
                });
            });
            if is_prod {
                ui.label(
                    RichText::new(
                        "Production guard: importing a .sql file will ask for confirmation first.",
                    )
                    .small()
                    .color(pal.warning),
                );
            }
            ui.separator();

            if let Some(schema) = self.schemas.get(&self.active_database) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Select Tables:").strong());
                    if ui.small_button("All").clicked() {
                        for t in &schema.tables {
                            self.dump_selected_tables.insert(t.name.clone());
                        }
                    }
                    if ui.small_button("None").clicked() {
                        self.dump_selected_tables.clear();
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("dump_tables_list")
                    .max_height(120.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for t in &schema.tables {
                                let mut checked = self.dump_selected_tables.contains(&t.name);
                                if ui.checkbox(&mut checked, &t.name).changed() {
                                    if checked {
                                        self.dump_selected_tables.insert(t.name.clone());
                                    } else {
                                        self.dump_selected_tables.remove(&t.name);
                                    }
                                }
                            }
                        });
                    });
            }

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!self.dump_is_busy, egui::Button::new("Generate Dump"))
                    .clicked()
                {
                    trigger_export = true;
                }
                if !self.dump_preview_sql.is_empty() {
                    if ui.button("Save to .sql File...").clicked() {
                        trigger_save_file = true;
                    }
                    if ui.button("Copy All").clicked() {
                        ui.ctx().copy_text(self.dump_preview_sql.clone());
                    }
                }
                if self.dump_is_busy {
                    ui.spinner();
                    ui.label("Working...");
                }
            });

            if !self.dump_preview_sql.is_empty() {
                ui.separator();
                let dump_h = ui.available_height().max(140.0);
                egui::ScrollArea::vertical()
                    .id_salt("dump_preview_scroll")
                    .auto_shrink([false, false])
                    .max_height(dump_h)
                    .show(ui, |ui| {
                        let mut preview_view = self.dump_preview_sql.as_str();
                        ui.add(
                            egui::TextEdit::multiline(&mut preview_view)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY),
                        );
                    });
            }
            let remaining_h = ui.available_height();
            if remaining_h > 0.0 {
                ui.allocate_space(egui::vec2(0.0, remaining_h));
            }
        });

        if !self.dump_is_busy {
            self.show_sql_dump_modal = open && !esc_pressed;
        }

        if trigger_save_file {
            let default_name = format!("{}_dump.sql", self.active_database);
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(&default_name)
                .save_file()
            {
                match save_string_to_path(&path, &self.dump_preview_sql) {
                    Ok(()) => {
                        self.status_banner = format!("Saved SQL dump to {}", path.display());
                    }
                    Err(e) => {
                        self.status_banner =
                            format!("Failed to save SQL dump to {}: {e:#}", path.display());
                    }
                }
            }
        }

        if trigger_export
            && let (Some(session), Some(schema)) = (
                self.active_session.clone(),
                self.schemas.get(&self.active_database).cloned(),
            )
        {
            self.dump_is_busy = true;
            let db = self.active_database.clone();
            let selected = self.dump_selected_tables.clone();
            let inc_drop = self.dump_include_drop;
            let inc_data = self.dump_include_data;
            let tx = self.tx.clone();
            let exp_dialect = session.dialect();
            self.rt.spawn(async move {
                let mut full_dump = format!(
                    "-- MySQL-Rusty SQL Dump for {}\n",
                    exp_dialect.quote_ident(&db)
                );
                if exp_dialect.supports_use_database() {
                    full_dump.push_str(&format!("USE {};\n", exp_dialect.quote_ident(&db)));
                }
                full_dump.push('\n');
                let mut err_msg = None;
                for tbl in &schema.tables {
                    if !selected.contains(&tbl.name) {
                        continue;
                    }
                    let data_res = if inc_data {
                        let sql = format!(
                            "SELECT * FROM {} LIMIT 1000;",
                            exp_dialect.quote_qualified(&db, &tbl.name)
                        );
                        match session.execute_query(&db, &sql, None, None).await {
                            Ok(r) => Some(r),
                            Err(e) => {
                                err_msg = Some(format!("{e:#}"));
                                break;
                            }
                        }
                    } else {
                        None
                    };
                    if exp_dialect == crate::dialect::Dialect::MySql {
                        full_dump.push_str(&generate_table_dump_sql(
                            tbl,
                            data_res.as_ref(),
                            inc_drop,
                            inc_data,
                            100,
                        ));
                    } else {
                        full_dump.push_str(&format!(
                            "-- Dump for table {}\n",
                            exp_dialect.quote_ident(&tbl.name)
                        ));
                        if inc_drop {
                            full_dump.push_str(&format!(
                                "DROP TABLE IF EXISTS {};\n",
                                exp_dialect.quote_ident(&tbl.name)
                            ));
                        }
                        full_dump.push_str(&crate::export::format_table_create_ddl_with_dialect(
                            tbl,
                            exp_dialect,
                        ));
                        full_dump.push('\n');
                        if inc_data
                            && let Some(res) = data_res.as_ref()
                            && !res.rows.is_empty()
                            && !res.columns.is_empty()
                        {
                            let cols_sql = res
                                .columns
                                .iter()
                                .map(|c| exp_dialect.quote_ident(c))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let tbl_q = exp_dialect.quote_ident(&tbl.name);
                            for chunk in res.rows.chunks(100) {
                                let tuples = chunk
                                    .iter()
                                    .map(|row| {
                                        let vals = (0..res.columns.len())
                                            .map(|c_idx| match row.get(c_idx) {
                                                Some(CellValue::Null) | None => "NULL".to_string(),
                                                Some(CellValue::Integer(i)) => i.to_string(),
                                                Some(CellValue::Float(f)) if f.is_finite() => {
                                                    f.to_string()
                                                }
                                                Some(CellValue::Bytes(b)) => {
                                                    exp_dialect.bytes_literal(b)
                                                }
                                                Some(v) => {
                                                    exp_dialect.string_literal(&v.export_text())
                                                }
                                            })
                                            .collect::<Vec<_>>()
                                            .join(", ");
                                        format!("({vals})")
                                    })
                                    .collect::<Vec<_>>()
                                    .join(",\n  ");
                                full_dump.push_str(&format!(
                                    "\nINSERT INTO {tbl_q} ({cols_sql}) VALUES\n  {tuples};\n"
                                ));
                            }
                        }
                    }
                    full_dump.push('\n');
                }
                let _ = tx.send(AsyncEvent::SqlDumpLoaded {
                    sql: match err_msg {
                        Some(e) => Err(e),
                        None => Ok(full_dump),
                    },
                    suggested_name: db,
                });
            });
        }

        if trigger_import_file
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("SQL", &["sql", "txt"])
                .pick_file()
        {
            if is_read_only {
                self.status_banner = "Import blocked: connection is in Read-Only mode.".to_string();
                return;
            }
            match std::fs::read_to_string(&path) {
                Ok(content) => {
                    if is_prod {
                        self.show_sql_dump_modal = false;
                        self.execute_sql_in_current_tab(content, None);
                    } else if let Some(session) = self.active_session.clone() {
                        self.dump_is_busy = true;
                        let db = self.active_database.clone();
                        let tx = self.tx.clone();
                        self.rt.spawn(async move {
                            let reader = crate::sql_reader::SqlStatementReader::with_dialect(
                                std::io::Cursor::new(content.as_bytes()),
                                dialect,
                            );
                            let mut executed = 0usize;
                            let mut err_out = None;
                            for stmt_res in reader {
                                let stmt = match stmt_res {
                                    Ok(s) => s,
                                    Err(e) => {
                                        err_out = Some(format!("Failed reading SQL stream: {e}"));
                                        break;
                                    }
                                };
                                if let Err(e) = session.execute_query(&db, &stmt, None, None).await
                                {
                                    err_out = Some(format!("{e:#}"));
                                    break;
                                }
                                executed += 1;
                            }
                            let _ = tx.send(AsyncEvent::SqlDumpImportFinished(match err_out {
                                Some(e) => Err(e),
                                None => Ok(executed),
                            }));
                        });
                    }
                }
                Err(e) => {
                    self.status_banner = format!("Failed to read SQL file {}: {e}", path.display());
                }
            }
        }
    }
}
