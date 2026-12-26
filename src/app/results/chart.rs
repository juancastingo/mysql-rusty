use super::super::*;

impl MysqlRustyApp {
    pub(crate) fn draw_results_chart(
        ui: &mut Ui,
        tab: &mut QueryTab,
        result: &QueryResult,
        pal: &crate::theme::Palette,
    ) {
        if result.columns.is_empty() || result.rows.is_empty() {
            ui.label(
                RichText::new("No query result data available to chart.").color(pal.muted_text),
            );
            return;
        }

        let col_count = result.columns.len();
        let auto_key = egui::Id::unique(("chart_auto_result_id", &tab.id));
        let prev_result_id = ui.ctx().data(|d| d.get_temp::<u64>(auto_key));
        if prev_result_id != Some(result.result_id) {
            ui.ctx()
                .data_mut(|d| d.insert_temp(auto_key, result.result_id));
            let first_numeric = (0..col_count).find(|&c_idx| {
                tab.cached_filtered_indices.iter().take(50).any(|&r_idx| {
                    result
                        .rows
                        .get(r_idx)
                        .and_then(|r| r.get(c_idx))
                        .is_some_and(|cell| match cell {
                            crate::db::CellValue::Integer(_) => true,
                            crate::db::CellValue::Float(v) => v.is_finite(),
                            crate::db::CellValue::Text(s) => {
                                s.trim().parse::<f64>().is_ok_and(|v| v.is_finite())
                            }
                            _ => false,
                        })
                })
            });
            if let Some(y) = first_numeric {
                tab.chart_y_col = y;
                if tab.chart_x_col >= col_count || (col_count > 1 && tab.chart_x_col == y) {
                    tab.chart_x_col = (0..col_count).find(|&i| i != y).unwrap_or(0);
                }
            }
        }
        tab.chart_x_col = tab.chart_x_col.min(col_count - 1);
        tab.chart_y_col = tab.chart_y_col.min(col_count - 1);

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Chart Type:")
                    .strong()
                    .color(pal.text_primary),
            );
            ui.selectable_value(&mut tab.chart_type, ChartType::Bar, "Bar");
            ui.selectable_value(&mut tab.chart_type, ChartType::Line, "Line");

            ui.separator();
            ui.label(
                RichText::new("X Axis (Label):")
                    .strong()
                    .color(pal.text_primary),
            );
            let current_x = result
                .columns
                .get(tab.chart_x_col)
                .cloned()
                .unwrap_or_default();
            egui::ComboBox::from_id_salt(("chart_x_axis_cb", &tab.id))
                .selected_text(current_x)
                .show_ui(ui, |ui| {
                    for (i, col) in result.columns.iter().enumerate() {
                        ui.selectable_value(&mut tab.chart_x_col, i, col);
                    }
                });

            ui.separator();
            ui.label(
                RichText::new("Y Axis (Metric):")
                    .strong()
                    .color(pal.text_primary),
            );
            let current_y = result
                .columns
                .get(tab.chart_y_col)
                .cloned()
                .unwrap_or_default();
            egui::ComboBox::from_id_salt(("chart_y_axis_cb", &tab.id))
                .selected_text(current_y)
                .show_ui(ui, |ui| {
                    for (i, col) in result.columns.iter().enumerate() {
                        ui.selectable_value(&mut tab.chart_y_col, i, col);
                    }
                });
        });
        ui.separator();

        let filtered_indices = &tab.cached_filtered_indices;
        if filtered_indices.is_empty() {
            ui.label(RichText::new("No matching rows to chart.").color(pal.muted_text));
            return;
        }

        let y_col = tab.chart_y_col;
        let x_col = tab.chart_x_col;
        let chart_type = tab.chart_type;
        let col_name = result.columns.get(y_col).cloned().unwrap_or_default();

        let parse_finite = |cell: &crate::db::CellValue| -> Option<f64> {
            let v = match cell {
                crate::db::CellValue::Integer(n) => *n as f64,
                crate::db::CellValue::Float(f) => *f,
                crate::db::CellValue::Text(s) => s.trim().parse::<f64>().ok()?,
                crate::db::CellValue::Null | crate::db::CellValue::Bytes(_) => return None,
            };
            v.is_finite().then_some(v)
        };

        let mut x_labels: Vec<String> = Vec::new();
        let mut bars: Vec<Bar> = Vec::new();
        let mut pts: Vec<[f64; 2]> = Vec::new();
        for &r_idx in filtered_indices {
            let Some(row) = result.rows.get(r_idx) else {
                continue;
            };
            let Some(cell) = row.get(y_col) else {
                continue;
            };
            let Some(val) = parse_finite(cell) else {
                continue;
            };
            let label = row.get(x_col).map(|c| c.display_text()).unwrap_or_default();
            let x = x_labels.len() as f64;
            if chart_type == ChartType::Bar {
                bars.push(Bar::new(x, val).width(0.65).name(label.clone()));
            } else {
                pts.push([x, val]);
            }
            x_labels.push(label);
        }

        if x_labels.is_empty() {
            ui.label(
                RichText::new(format!(
                    "Column `{col_name}` has no finite numeric values to chart."
                ))
                .color(pal.muted_text),
            );
            return;
        }

        let x_labels_arc = std::sync::Arc::new(x_labels);
        let x_labels_fmt = std::sync::Arc::clone(&x_labels_arc);

        let plot = Plot::new(("chart_plot", &tab.id))
            .legend(egui_plot::Legend::default())
            .height(ui.available_height().max(250.0))
            .x_axis_formatter(move |mark, _range| {
                let idx_f = mark.value.round();
                if (mark.value - idx_f).abs() < 1e-3 && idx_f >= 0.0 {
                    let idx = idx_f as usize;
                    if let Some(lbl) = x_labels_fmt.get(idx) {
                        return lbl.clone();
                    }
                }
                String::new()
            });

        plot.show(ui, |plot_ui| {
            if chart_type == ChartType::Bar {
                plot_ui.bar_chart(BarChart::new(&col_name, bars).color(pal.accent));
            } else {
                plot_ui.line(
                    Line::new(&col_name, PlotPoints::new(pts))
                        .color(pal.success)
                        .width(2.5),
                );
            }
        });
    }
}
