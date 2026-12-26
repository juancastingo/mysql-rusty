use crate::db::{ColumnInfo, ForeignKeyInfo, IndexInfo, TableSchema};
use egui::{RichText, Ui};

#[derive(Debug, Clone)]
pub struct TableDraft {
    pub original_table: Option<TableSchema>,
    pub table_name: String,
    pub engine: String,
    pub charset: String,
    pub columns: Vec<ColumnInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
    pub indexes: Vec<IndexInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableDesignerAction {
    None,
    ApplyDdl(String),
    OpenInQueryTab(String),
    Close,
}

impl TableDraft {
    pub fn new_empty(table_name: impl Into<String>) -> Self {
        Self {
            original_table: None,
            table_name: table_name.into(),
            engine: "InnoDB".to_string(),
            charset: "utf8mb4".to_string(),
            columns: vec![
                ColumnInfo {
                    name: "id".to_string(),
                    data_type: "INT".to_string(),
                    is_nullable: false,
                    is_primary_key: true,
                    default_value: None,
                    extra: "auto_increment".to_string(),
                },
                ColumnInfo {
                    name: "created_at".to_string(),
                    data_type: "DATETIME".to_string(),
                    is_nullable: false,
                    is_primary_key: false,
                    default_value: Some("CURRENT_TIMESTAMP".to_string()),
                    extra: String::new(),
                },
            ],
            foreign_keys: Vec::new(),
            indexes: Vec::new(),
        }
    }

    pub fn from_table(table: &TableSchema) -> Self {
        Self {
            original_table: Some(table.clone()),
            table_name: table.name.clone(),
            engine: if table.engine.is_empty() {
                "InnoDB".to_string()
            } else {
                table.engine.clone()
            },
            charset: "utf8mb4".to_string(),
            columns: table.columns.clone(),
            foreign_keys: table.foreign_keys.clone(),
            indexes: table.indexes.clone(),
        }
    }

    pub fn is_create_mode(&self) -> bool {
        self.original_table.is_none()
    }

    pub fn generate_ddl_diff(&self) -> String {
        self.generate_ddl_diff_with_dialect(crate::dialect::Dialect::MySql)
    }

    pub fn generate_ddl_diff_with_dialect(&self, dialect: crate::dialect::Dialect) -> String {
        match &self.original_table {
            None => self.generate_create_table_ddl_with_dialect(dialect),
            Some(old) => self.generate_alter_table_ddl_with_dialect(old, dialect),
        }
    }

    fn format_col_def(c: &ColumnInfo) -> String {
        Self::format_col_def_with_dialect(c, crate::dialect::Dialect::MySql)
    }

    fn format_col_def_with_dialect(c: &ColumnInfo, dialect: crate::dialect::Dialect) -> String {
        let mut def = format!("{} {}", dialect.quote_ident(&c.name), c.data_type);
        if c.is_nullable {
            def.push_str(" NULL");
        } else {
            def.push_str(" NOT NULL");
        }

        if let Some(def_val) = &c.default_value {
            def.push_str(&crate::export::format_sql_default_clause(def_val, dialect));
        }

        if !c.extra.trim().is_empty() {
            def.push_str(&format!(" {}", c.extra.trim().to_uppercase()));
        }

        def
    }

    fn generate_create_table_ddl_with_dialect(&self, dialect: crate::dialect::Dialect) -> String {
        let mut elements: Vec<String> = Vec::new();

        for col in &self.columns {
            elements.push(format!(
                "  {}",
                Self::format_col_def_with_dialect(col, dialect)
            ));
        }

        let pks: Vec<String> = self
            .columns
            .iter()
            .filter(|c| c.is_primary_key)
            .map(|c| dialect.quote_ident(&c.name))
            .collect();

        if !pks.is_empty() {
            elements.push(format!("  PRIMARY KEY ({})", pks.join(", ")));
        }

        // Group composite indexes by index_name deterministically
        let mut grouped_indexes: std::collections::BTreeMap<&str, (bool, Vec<&str>)> =
            std::collections::BTreeMap::new();
        for idx in &self.indexes {
            if idx.index_name.eq_ignore_ascii_case("PRIMARY") {
                continue;
            }
            let entry = grouped_indexes
                .entry(idx.index_name.as_str())
                .or_insert((idx.non_unique, Vec::new()));
            if !entry.1.contains(&idx.column_name.as_str()) {
                entry.1.push(idx.column_name.as_str());
            }
        }
        if dialect == crate::dialect::Dialect::MySql {
            for (idx_name, (non_unique, cols)) in &grouped_indexes {
                let q_name = dialect.quote_ident(idx_name);
                let q_cols = cols
                    .iter()
                    .map(|c| dialect.quote_ident(c))
                    .collect::<Vec<_>>()
                    .join(", ");
                if !*non_unique {
                    elements.push(format!("  UNIQUE KEY {q_name} ({q_cols})"));
                } else {
                    elements.push(format!("  KEY {q_name} ({q_cols})"));
                }
            }
        }

        for fk in &self.foreign_keys {
            elements.push(format!(
                "  CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})",
                dialect.quote_ident(&fk.constraint_name),
                dialect.quote_ident(&fk.column_name),
                dialect.quote_ident(&fk.referenced_table),
                dialect.quote_ident(&fk.referenced_column)
            ));
        }

        let q_tbl = dialect.quote_ident(&self.table_name);
        if dialect == crate::dialect::Dialect::MySql {
            format!(
                "CREATE TABLE {q_tbl} (\n{}\n) ENGINE={} DEFAULT CHARSET={};",
                elements.join(",\n"),
                if self.engine.is_empty() {
                    "InnoDB"
                } else {
                    &self.engine
                },
                if self.charset.is_empty() {
                    "utf8mb4"
                } else {
                    &self.charset
                }
            )
        } else {
            let mut out = format!("CREATE TABLE {q_tbl} (\n{}\n);", elements.join(",\n"));
            for (idx_name, (non_unique, cols)) in grouped_indexes {
                let uniq = if !non_unique { "UNIQUE " } else { "" };
                let q_cols = cols
                    .iter()
                    .map(|c| dialect.quote_ident(c))
                    .collect::<Vec<_>>()
                    .join(", ");
                out.push_str(&format!(
                    "\nCREATE {uniq}INDEX {} ON {q_tbl} ({q_cols});",
                    dialect.quote_ident(idx_name)
                ));
            }
            out
        }
    }

    fn generate_alter_table_ddl_with_dialect(
        &self,
        old: &TableSchema,
        dialect: crate::dialect::Dialect,
    ) -> String {
        let mut stmts: Vec<String> = Vec::new();
        let q_target_tbl = dialect.quote_ident(&self.table_name);

        // Table rename
        if old.name != self.table_name {
            stmts.push(format!(
                "ALTER TABLE {} RENAME TO {q_target_tbl};",
                dialect.quote_ident(&old.name)
            ));
        }

        // Columns diff
        let old_col_map: std::collections::HashMap<&str, &ColumnInfo> =
            old.columns.iter().map(|c| (c.name.as_str(), c)).collect();
        let new_col_map: std::collections::HashMap<&str, &ColumnInfo> =
            self.columns.iter().map(|c| (c.name.as_str(), c)).collect();

        // Added columns
        for col in &self.columns {
            if !old_col_map.contains_key(col.name.as_str()) {
                stmts.push(format!(
                    "ALTER TABLE {q_target_tbl} ADD COLUMN {};",
                    Self::format_col_def_with_dialect(col, dialect)
                ));
            }
        }

        // Modified columns
        for col in &self.columns {
            if let Some(old_col) = old_col_map.get(col.name.as_str()) {
                let changed = old_col.data_type != col.data_type
                    || old_col.is_nullable != col.is_nullable
                    || old_col.default_value != col.default_value
                    || old_col.extra != col.extra;
                if changed {
                    match dialect {
                        crate::dialect::Dialect::MySql => {
                            stmts.push(format!(
                                "ALTER TABLE {q_target_tbl} MODIFY COLUMN {};",
                                Self::format_col_def_with_dialect(col, dialect)
                            ));
                        }
                        crate::dialect::Dialect::Postgres => {
                            stmts.push(format!(
                                "ALTER TABLE {q_target_tbl} ALTER COLUMN {} TYPE {};",
                                dialect.quote_ident(&col.name),
                                col.data_type
                            ));
                            if old_col.is_nullable != col.is_nullable {
                                stmts.push(format!(
                                    "ALTER TABLE {q_target_tbl} ALTER COLUMN {} {} NOT NULL;",
                                    dialect.quote_ident(&col.name),
                                    if col.is_nullable { "DROP" } else { "SET" }
                                ));
                            }
                        }
                        crate::dialect::Dialect::Sqlite => {
                            stmts.push(format!(
                                "-- SQLite does not support ALTER COLUMN; rebuild {q_target_tbl} to modify {}",
                                dialect.quote_ident(&col.name)
                            ));
                        }
                    }
                }
            }
        }

        // Dropped columns
        for old_col in &old.columns {
            if !new_col_map.contains_key(old_col.name.as_str()) {
                stmts.push(format!(
                    "ALTER TABLE {q_target_tbl} DROP COLUMN {};",
                    dialect.quote_ident(&old_col.name)
                ));
            }
        }

        // Indexes diff (grouped deterministically)
        let mut old_idx_map: std::collections::BTreeMap<&str, (bool, Vec<&str>)> =
            std::collections::BTreeMap::new();
        for i in &old.indexes {
            if i.index_name.eq_ignore_ascii_case("PRIMARY") {
                continue;
            }
            let e = old_idx_map
                .entry(i.index_name.as_str())
                .or_insert((i.non_unique, Vec::new()));
            if !e.1.contains(&i.column_name.as_str()) {
                e.1.push(i.column_name.as_str());
            }
        }
        let mut new_idx_map: std::collections::BTreeMap<&str, (bool, Vec<&str>)> =
            std::collections::BTreeMap::new();
        for i in &self.indexes {
            if i.index_name.eq_ignore_ascii_case("PRIMARY") {
                continue;
            }
            let e = new_idx_map
                .entry(i.index_name.as_str())
                .or_insert((i.non_unique, Vec::new()));
            if !e.1.contains(&i.column_name.as_str()) {
                e.1.push(i.column_name.as_str());
            }
        }

        // Dropped indexes
        for old_name in old_idx_map.keys() {
            if !new_idx_map.contains_key(old_name) {
                if dialect == crate::dialect::Dialect::MySql {
                    stmts.push(format!(
                        "ALTER TABLE {q_target_tbl} DROP INDEX {};",
                        dialect.quote_ident(old_name)
                    ));
                } else {
                    stmts.push(format!(
                        "DROP INDEX IF EXISTS {};",
                        dialect.quote_ident(old_name)
                    ));
                }
            }
        }

        // Added indexes
        for (idx_name, (non_unique, cols)) in new_idx_map {
            if !old_idx_map.contains_key(idx_name) {
                let uniq = if !non_unique { "UNIQUE " } else { "" };
                let q_cols = cols
                    .iter()
                    .map(|c| dialect.quote_ident(c))
                    .collect::<Vec<_>>()
                    .join(", ");
                if dialect == crate::dialect::Dialect::MySql {
                    stmts.push(format!(
                        "ALTER TABLE {q_target_tbl} ADD {uniq}INDEX {} ({q_cols});",
                        dialect.quote_ident(idx_name)
                    ));
                } else {
                    stmts.push(format!(
                        "CREATE {uniq}INDEX {} ON {q_target_tbl} ({q_cols});",
                        dialect.quote_ident(idx_name)
                    ));
                }
            }
        }

        // Foreign keys diff
        let old_fk_map: std::collections::BTreeMap<&str, &ForeignKeyInfo> = old
            .foreign_keys
            .iter()
            .map(|f| (f.constraint_name.as_str(), f))
            .collect();
        let new_fk_map: std::collections::BTreeMap<&str, &ForeignKeyInfo> = self
            .foreign_keys
            .iter()
            .map(|f| (f.constraint_name.as_str(), f))
            .collect();

        if dialect != crate::dialect::Dialect::Sqlite {
            // Dropped FKs
            for old_fk in old_fk_map.values() {
                if !new_fk_map.contains_key(old_fk.constraint_name.as_str()) {
                    let drop_kw = if dialect == crate::dialect::Dialect::MySql {
                        "DROP FOREIGN KEY"
                    } else {
                        "DROP CONSTRAINT"
                    };
                    stmts.push(format!(
                        "ALTER TABLE {q_target_tbl} {drop_kw} {};",
                        dialect.quote_ident(&old_fk.constraint_name)
                    ));
                }
            }

            // Added FKs
            for fk in new_fk_map.values() {
                if !old_fk_map.contains_key(fk.constraint_name.as_str()) {
                    stmts.push(format!(
                        "ALTER TABLE {q_target_tbl} ADD CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({});",
                        dialect.quote_ident(&fk.constraint_name),
                        dialect.quote_ident(&fk.column_name),
                        dialect.quote_ident(&fk.referenced_table),
                        dialect.quote_ident(&fk.referenced_column)
                    ));
                }
            }
        }

        if stmts.is_empty() {
            format!("-- No changes detected for table `{}`", self.table_name)
        } else {
            stmts.join("\n")
        }
    }

    pub fn generate_up_down_migration(&self) -> (String, String) {
        let up = self.generate_ddl_diff();
        let down = if let Some(old) = &self.original_table {
            let dialect = crate::dialect::Dialect::MySql;
            let mut stmts = Vec::new();
            let q_target_tbl = dialect.quote_ident(&self.table_name);
            let old_col_map: std::collections::HashMap<&str, &ColumnInfo> =
                old.columns.iter().map(|c| (c.name.as_str(), c)).collect();
            let new_col_map: std::collections::HashMap<&str, &ColumnInfo> =
                self.columns.iter().map(|c| (c.name.as_str(), c)).collect();

            // Reverse added columns -> DROP COLUMN
            for col in &self.columns {
                if !old_col_map.contains_key(col.name.as_str()) {
                    stmts.push(format!(
                        "ALTER TABLE {q_target_tbl} DROP COLUMN {};",
                        dialect.quote_ident(&col.name)
                    ));
                }
            }
            // Reverse modified columns -> revert to old col definition
            for col in &self.columns {
                if let Some(old_col) = old_col_map.get(col.name.as_str()) {
                    let changed = old_col.data_type != col.data_type
                        || old_col.is_nullable != col.is_nullable
                        || old_col.default_value != col.default_value
                        || old_col.extra != col.extra;
                    if changed {
                        stmts.push(format!(
                            "ALTER TABLE {q_target_tbl} MODIFY COLUMN {};",
                            Self::format_col_def(old_col)
                        ));
                    }
                }
            }
            // Reverse dropped columns -> ADD COLUMN back
            for old_col in &old.columns {
                if !new_col_map.contains_key(old_col.name.as_str()) {
                    stmts.push(format!(
                        "ALTER TABLE {q_target_tbl} ADD COLUMN {};",
                        Self::format_col_def(old_col)
                    ));
                }
            }
            if old.name != self.table_name {
                stmts.push(format!(
                    "ALTER TABLE {q_target_tbl} RENAME TO {};",
                    dialect.quote_ident(&old.name)
                ));
            }
            if stmts.is_empty() {
                "-- No rollback operations required".to_string()
            } else {
                stmts.join("\n")
            }
        } else {
            format!(
                "DROP TABLE IF EXISTS {};",
                crate::dialect::Dialect::MySql.quote_ident(&self.table_name)
            )
        };

        (up, down)
    }

    pub fn generate_migration_file_content(&self) -> String {
        let (up, down) = self.generate_up_down_migration();
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        format!(
            "-- ========================================================\n-- Migration for `{}` generated at {}\n-- ========================================================\n\n-- >>> UP MIGRATION (APPLY)\n{}\n\n-- <<< DOWN MIGRATION (ROLLBACK)\n{}\n",
            self.table_name, now, up, down
        )
    }

    pub fn render_editor(
        &mut self,
        ui: &mut Ui,
        pal: &crate::theme::Palette,
        dialect: crate::dialect::Dialect,
    ) -> TableDesignerAction {
        let mut action = TableDesignerAction::None;

        ui.horizontal(|ui| {
            let mode_str = if self.is_create_mode() {
                "CREATE TABLE"
            } else {
                "ALTER TABLE"
            };
            ui.heading(
                RichText::new(format!("{mode_str}: `{}`", self.table_name))
                    .color(pal.accent_text)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    action = TableDesignerAction::Close;
                }
            });
        });
        ui.separator();

        // Table metadata
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Table Name:").strong());
            ui.add(egui::TextEdit::singleline(&mut self.table_name).desired_width(180.0));

            if dialect == crate::dialect::Dialect::MySql {
                ui.add_space(12.0);
                ui.label(RichText::new("Engine:").strong());
                egui::ComboBox::from_id_salt("designer_engine_select")
                    .selected_text(&self.engine)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.engine, "InnoDB".to_string(), "InnoDB");
                        ui.selectable_value(&mut self.engine, "MyISAM".to_string(), "MyISAM");
                        ui.selectable_value(&mut self.engine, "MEMORY".to_string(), "MEMORY");
                    });

                ui.add_space(12.0);
                ui.label(RichText::new("Charset:").strong());
                egui::ComboBox::from_id_salt("designer_charset_select")
                    .selected_text(&self.charset)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.charset, "utf8mb4".to_string(), "utf8mb4");
                        ui.selectable_value(&mut self.charset, "utf8".to_string(), "utf8");
                        ui.selectable_value(&mut self.charset, "latin1".to_string(), "latin1");
                    });
            }
        });
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("table_designer_body_scroll")
            .max_height((ui.available_height() - 220.0).max(160.0))
            .show(ui, |ui| {
                // Stable IDs on dynamic-title CollapsingHeaders
                egui::CollapsingHeader::new(
                    RichText::new(format!("Columns ({})", self.columns.len())).strong(),
                )
                .id_salt("designer_columns_section")
                .default_open(true)
                .show(ui, |ui| {
                    let mut remove_idx = None;
                    egui::ScrollArea::horizontal()
                        .id_salt("designer_columns_hscroll")
                        .show(ui, |ui| {
                            egui::Grid::new("designer_columns_grid")
                                .striped(true)
                                .min_col_width(60.0)
                                .show(ui, |ui| {
                                    ui.strong("Name");
                                    ui.strong("Type");
                                    ui.strong("PK");
                                    ui.strong("Nullable");
                                    ui.strong("Default Value");
                                    ui.strong("Extra");
                                    ui.strong("Actions");
                                    ui.end_row();

                                    for (idx, col) in self.columns.iter_mut().enumerate() {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut col.name)
                                                .desired_width(130.0),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut col.data_type)
                                                .desired_width(115.0),
                                        );
                                        ui.checkbox(&mut col.is_primary_key, "");
                                        ui.checkbox(&mut col.is_nullable, "");

                                        let mut def_buf =
                                            col.default_value.clone().unwrap_or_default();
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(&mut def_buf)
                                                    .desired_width(95.0),
                                            )
                                            .changed()
                                        {
                                            col.default_value = if def_buf.trim().is_empty() {
                                                None
                                            } else {
                                                Some(def_buf)
                                            };
                                        }

                                        ui.add(
                                            egui::TextEdit::singleline(&mut col.extra)
                                                .desired_width(95.0),
                                        );
                                        if ui
                                            .small_button("Del")
                                            .on_hover_text("Remove column")
                                            .clicked()
                                        {
                                            remove_idx = Some(idx);
                                        }
                                        ui.end_row();
                                    }
                                });
                        });

                    if let Some(idx) = remove_idx
                        && self.columns.len() > 1
                    {
                        self.columns.remove(idx);
                    }

                    if ui.button("+ Add Column").clicked() {
                        let n = self.columns.len() + 1;
                        self.columns.push(ColumnInfo {
                            name: format!("col_{n}"),
                            data_type: "VARCHAR(255)".to_string(),
                            is_nullable: true,
                            is_primary_key: false,
                            default_value: None,
                            extra: String::new(),
                        });
                    }
                });

                ui.add_space(4.0);
                egui::CollapsingHeader::new(
                    RichText::new(format!("Indexes ({})", self.indexes.len())).strong(),
                )
                .id_salt("designer_indexes_section")
                .default_open(false)
                .show(ui, |ui| {
                    let mut remove_idx = None;
                    egui::Grid::new("designer_indexes_grid")
                        .striped(true)
                        .min_col_width(80.0)
                        .show(ui, |ui| {
                            ui.strong("Index Name");
                            ui.strong("Column");
                            ui.strong("Unique");
                            ui.strong("Actions");
                            ui.end_row();

                            for (idx, item) in self.indexes.iter_mut().enumerate() {
                                ui.add(
                                    egui::TextEdit::singleline(&mut item.index_name)
                                        .desired_width(150.0),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut item.column_name)
                                        .desired_width(130.0),
                                );
                                let mut is_unique = !item.non_unique;
                                if ui.checkbox(&mut is_unique, "").changed() {
                                    item.non_unique = !is_unique;
                                }
                                if ui.small_button("Del").clicked() {
                                    remove_idx = Some(idx);
                                }
                                ui.end_row();
                            }
                        });

                    if let Some(idx) = remove_idx {
                        self.indexes.remove(idx);
                    }

                    if ui.button("+ Add Index").clicked() {
                        let n = self.indexes.len() + 1;
                        self.indexes.push(IndexInfo {
                            index_name: format!("idx_{n}"),
                            column_name: self
                                .columns
                                .first()
                                .map(|c| c.name.clone())
                                .unwrap_or_default(),
                            non_unique: true,
                            index_type: "BTREE".to_string(),
                        });
                    }
                });

                ui.add_space(4.0);
                egui::CollapsingHeader::new(
                    RichText::new(format!("Foreign Keys ({})", self.foreign_keys.len())).strong(),
                )
                .id_salt("designer_fks_section")
                .default_open(false)
                .show(ui, |ui| {
                    let mut remove_idx = None;
                    egui::Grid::new("designer_fks_grid")
                        .striped(true)
                        .min_col_width(80.0)
                        .show(ui, |ui| {
                            ui.strong("Constraint Name");
                            ui.strong("Source Column");
                            ui.strong("Ref Table");
                            ui.strong("Ref Column");
                            ui.strong("Actions");
                            ui.end_row();

                            for (idx, fk) in self.foreign_keys.iter_mut().enumerate() {
                                ui.add(
                                    egui::TextEdit::singleline(&mut fk.constraint_name)
                                        .desired_width(130.0),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut fk.column_name)
                                        .desired_width(115.0),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut fk.referenced_table)
                                        .desired_width(115.0),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut fk.referenced_column)
                                        .desired_width(115.0),
                                );
                                if ui.small_button("Del").clicked() {
                                    remove_idx = Some(idx);
                                }
                                ui.end_row();
                            }
                        });

                    if let Some(idx) = remove_idx {
                        self.foreign_keys.remove(idx);
                    }

                    if ui.button("+ Add Foreign Key").clicked() {
                        let n = self.foreign_keys.len() + 1;
                        self.foreign_keys.push(ForeignKeyInfo {
                            constraint_name: format!("fk_{}_{n}", self.table_name),
                            column_name: "user_id".to_string(),
                            referenced_table: "users".to_string(),
                            referenced_column: "id".to_string(),
                        });
                    }
                });
            });

        ui.separator();

        // Live DDL preview section
        let ddl = self.generate_ddl_diff_with_dialect(dialect);
        ui.label(
            RichText::new("Live DDL Preview:")
                .strong()
                .color(pal.success),
        );
        egui::ScrollArea::vertical()
            .id_salt("designer_ddl_preview_scroll")
            .max_height(130.0)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut ddl.as_str())
                        .font(egui::TextStyle::Monospace)
                        .code_editor()
                        .desired_width(f32::INFINITY),
                );
            });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add(pal.success_button("Apply DDL")).clicked() {
                action = TableDesignerAction::ApplyDdl(ddl.clone());
            }

            if ui
                .add(
                    egui::Button::new(RichText::new("Open in Query Tab").color(pal.accent_text))
                        .fill(pal.accent_bg)
                        .stroke(egui::Stroke::new(1.0, pal.border_active)),
                )
                .clicked()
            {
                action = TableDesignerAction::OpenInQueryTab(ddl.clone());
            }

            if ui
                .add(
                    egui::Button::new(
                        RichText::new("Generate Migration (Up/Down)").color(pal.purple),
                    )
                    .fill(pal.purple_bg)
                    .stroke(egui::Stroke::new(1.0, pal.purple.gamma_multiply(0.5))),
                )
                .on_hover_text(
                    "Generate structured UP/DOWN migration script in a new SQL query tab",
                )
                .clicked()
            {
                action =
                    TableDesignerAction::OpenInQueryTab(self.generate_migration_file_content());
            }

            if ui.button("Cancel").clicked() {
                action = TableDesignerAction::Close;
            }
        });

        action
    }
}

#[cfg(test)]
mod tests {
    use crate::demo::build_demo_schema;
    #[test]
    fn test_table_designer_create_and_alter_ddl() {
        use crate::db::{ColumnInfo, ForeignKeyInfo, IndexInfo};
        use crate::table_designer::TableDraft;

        // 1. CREATE TABLE mode
        let mut create_draft = TableDraft::new_empty("products");
        create_draft.columns.push(ColumnInfo {
            name: "title".to_string(),
            data_type: "VARCHAR(255)".to_string(),
            is_nullable: false,
            is_primary_key: false,
            default_value: None,
            extra: String::new(),
        });
        create_draft.indexes.push(IndexInfo {
            index_name: "idx_title".to_string(),
            column_name: "title".to_string(),
            non_unique: true,
            index_type: "BTREE".to_string(),
        });
        create_draft.foreign_keys.push(ForeignKeyInfo {
            constraint_name: "fk_prod_cat".to_string(),
            column_name: "category_id".to_string(),
            referenced_table: "categories".to_string(),
            referenced_column: "id".to_string(),
        });

        let create_ddl = create_draft.generate_ddl_diff();
        assert!(create_ddl.contains("CREATE TABLE `products`"));
        assert!(create_ddl.contains("PRIMARY KEY (`id`)"));
        assert!(create_ddl.contains("KEY `idx_title` (`title`)"));
        assert!(create_ddl.contains(
            "CONSTRAINT `fk_prod_cat` FOREIGN KEY (`category_id`) REFERENCES `categories` (`id`)"
        ));
        assert!(create_ddl.contains("ENGINE=InnoDB"));

        // 2. ALTER TABLE mode
        let schema = build_demo_schema("ecommerce_prod");
        let users_tbl = schema.tables.iter().find(|t| t.name == "users").unwrap();
        let mut alter_draft = TableDraft::from_table(users_tbl);

        // Add a new column
        alter_draft.columns.push(ColumnInfo {
            name: "phone_number".to_string(),
            data_type: "VARCHAR(30)".to_string(),
            is_nullable: true,
            is_primary_key: false,
            default_value: None,
            extra: String::new(),
        });

        // Modify email column
        if let Some(email_col) = alter_draft.columns.iter_mut().find(|c| c.name == "email") {
            email_col.data_type = "VARCHAR(320)".to_string();
        }

        // Drop country column
        alter_draft.columns.retain(|c| c.name != "country");

        let alter_ddl = alter_draft.generate_ddl_diff();
        assert!(
            alter_ddl.contains("ALTER TABLE `users` ADD COLUMN `phone_number` VARCHAR(30) NULL;")
        );
        assert!(
            alter_ddl.contains("ALTER TABLE `users` MODIFY COLUMN `email` VARCHAR(320) NOT NULL;")
        );
        assert!(alter_ddl.contains("ALTER TABLE `users` DROP COLUMN `country`;"));
    }
    #[test]
    fn test_table_designer_up_down_migration() {
        use crate::db::ColumnInfo;
        use crate::table_designer::TableDraft;

        let mut draft = TableDraft::new_empty("audit_logs");
        draft.columns.push(ColumnInfo {
            name: "action".to_string(),
            data_type: "VARCHAR(100)".to_string(),
            is_nullable: false,
            default_value: None,
            extra: String::new(),
            is_primary_key: false,
        });

        let (up, down) = draft.generate_up_down_migration();
        assert!(up.contains("CREATE TABLE `audit_logs`"));
        assert!(down.contains("DROP TABLE IF EXISTS `audit_logs`"));

        let migration_content = draft.generate_migration_file_content();
        assert!(migration_content.contains(">>> UP MIGRATION (APPLY)"));
        assert!(migration_content.contains("<<< DOWN MIGRATION (ROLLBACK)"));
    }

    #[test]
    fn snapshot_table_designer_create_mode() {
        use crate::db::ColumnInfo;
        use crate::table_designer::TableDraft;
        let mut draft = TableDraft::new_empty("t");
        draft.columns.push(ColumnInfo {
            name: "title".to_string(),
            data_type: "VARCHAR(120)".to_string(),
            is_nullable: false,
            default_value: None,
            extra: String::new(),
            is_primary_key: false,
        });
        insta::assert_snapshot!(draft.generate_ddl_diff());
    }

    #[test]
    fn snapshot_table_designer_alter_mode_and_up_down() {
        use crate::db::ColumnInfo;
        use crate::table_designer::TableDraft;
        use crate::test_fixtures::users_table;
        let mut state = TableDraft::from_table(&users_table());
        state.columns[2].name = "display_name".to_string();
        state.columns.push(ColumnInfo {
            name: "role".to_string(),
            data_type: "VARCHAR(32)".to_string(),
            is_nullable: false,
            default_value: Some("'member'".to_string()),
            extra: String::new(),
            is_primary_key: false,
        });
        let diff = state.generate_ddl_diff();
        let (up, down) = state.generate_up_down_migration();
        insta::assert_snapshot!(format!("{diff}\n--- UP ---\n{up}\n--- DOWN ---\n{down}"));
    }
}
