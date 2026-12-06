//! The bottom panel: the data table. It shows the loaded CSV/TSV file, maps its columns to
//! `{{variables}}` in the column headers, and picks the row the canvas previews.

use super::widgets::{check, icon_button, icon_text_button, select, select_bare};
use super::{App, Pending, icons};
use craft::dialogs::FileDialog;
use craft::egui::{self, Align2, Color32, Rect, Sense, TextStyle, Ui, pos2, vec2};
use rlabels_model::{Document, Variable, VariableKind};

const INDEX_W: f32 = 48.0;
const COL_W: f32 = 200.0;

/// The names a column can feed: every `{{name}}` the elements use and every data variable.
pub(super) fn variable_names(doc: &Document) -> Vec<String> {
    let mut names = doc.placeholders();
    for v in &doc.variables {
        if matches!(v.kind, VariableKind::Data { .. }) && !names.contains(&v.name) {
            names.push(v.name.clone());
        }
    }
    names
}

/// The names that read `column`: data variables mapped to it, and undefined placeholders named
/// like it.
pub(super) fn names_on_column(doc: &Document, column: &str) -> Vec<String> {
    let mut out: Vec<String> = rlabels_merge::variables_on_column(doc, column).into_iter().map(str::to_owned).collect();
    if doc.variables.iter().all(|v| v.name != column) && doc.placeholders().iter().any(|p| p == column) {
        out.push(column.to_owned());
    }
    out
}

/// Maps `name` to `column` (`None`: no column), defining it as a data variable if needed.
pub(super) fn map_variable(doc: &mut Document, name: &str, column: Option<&str>) {
    let mapped = match column {
        Some(c) if c == name => None,
        Some(c) => Some(c.to_owned()),
        // An empty mapping reads no column, so the variable shows its sample.
        None => Some(String::new()),
    };
    match doc.variables.iter_mut().find(|v| v.name == name) {
        Some(v) => match &mut v.kind {
            VariableKind::Data { column, .. } => *column = mapped,
            kind => *kind = VariableKind::Data { column: mapped, sample: String::new() },
        },
        None => {
            let mut v = Variable::data(name);
            v.kind = VariableKind::Data { column: mapped, sample: String::new() };
            doc.variables.push(v);
        }
    }
}

impl App {
    pub(super) fn data_panel(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.strong("Data");
            ui.add_space(8.0);
            if icon_text_button(ui, icons::IMPORT, "Load data…") {
                self.dialogs.ask(FileDialog::open().title("Load data").filter("CSV / TSV", &["csv", "tsv", "txt"]), Pending::MergeSource);
            }
            if let Some(m) = self.ed.doc.merge.clone() {
                if icon_button(ui, icons::REFRESH, "Reload the file") {
                    self.reload_merge();
                }
                if icon_button(ui, icons::REMOVE, "Remove the data table") {
                    self.ed.edit("Remove data", |d| d.merge = None);
                    self.reload_merge();
                }
                ui.separator();
                if let Some(v) = check(ui, "Header row", m.has_header) {
                    self.ed.edit("Data header", |d| {
                        if let Some(m) = &mut d.merge {
                            m.has_header = v;
                        }
                    });
                    self.reload_merge();
                }
                let delims =
                    vec![(None, "Detect".to_owned()), (Some(','), "Comma".into()), (Some(';'), "Semicolon".into()), (Some('\t'), "Tab".into())];
                if let Some(v) = select(ui, "Delimiter", &m.delimiter, &delims) {
                    self.ed.edit("Data delimiter", |d| {
                        if let Some(m) = &mut d.merge {
                            m.delimiter = v;
                        }
                    });
                    self.reload_merge();
                }
            }
            self.row_navigation(ui);
        });
        if let Some(e) = &self.merge.error {
            ui.colored_label(Color32::from_rgb(200, 60, 40), e);
        }
        if self.merge.data.is_none() {
            ui.add_space(6.0);
            ui.weak(
                "Load a CSV or TSV file to print one label per row. Assign its columns to the \
                 {{variables}} of your text and codes in the column headers; picking a row shows it \
                 on the label.",
            );
            return;
        }
        ui.separator();
        self.table(ui);
    }

    fn row_navigation(&mut self, ui: &mut Ui) {
        let Some(n) = self.merge.data.as_ref().map(|d| d.records.len()) else {
            return;
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if n == 0 {
                ui.weak("No rows");
                return;
            }
            // Right to left: last control first.
            let r = self.merge.record;
            ui.add_enabled_ui(r.is_some_and(|r| r + 1 < n), |ui| {
                if icon_button(ui, icons::LAST, "Last row") {
                    self.merge.record = Some(n - 1);
                }
                if icon_button(ui, icons::NEXT, "Next row") {
                    self.merge.record = r.map(|r| r + 1);
                }
            });
            match r {
                Some(r) => ui.label(format!("Row {} of {n}", r + 1)),
                None => ui.label(format!("{n} rows")),
            };
            ui.add_enabled_ui(r.is_some_and(|r| r > 0), |ui| {
                if icon_button(ui, icons::PREV, "Previous row") {
                    self.merge.record = r.map(|r| r - 1);
                }
                if icon_button(ui, icons::FIRST, "First row") {
                    self.merge.record = Some(0);
                }
            });
            if let Some(v) = check(ui, "Preview on the label", r.is_some()) {
                self.merge.record = v.then_some(0);
            }
        });
    }

    fn table(&mut self, ui: &mut Ui) {
        let Some(data) = &self.merge.data else { return };
        let fields = data.fields.clone();
        let rows = data.records.len();
        let names = variable_names(&self.ed.doc);
        let total_w = INDEX_W + COL_W * fields.len() as f32;
        let row_h = ui.text_style_height(&TextStyle::Body) + 6.0;
        let mut picked = None;
        // A header select's change: the column and the variable it now feeds (`None`: none).
        let mut mapping: Option<(String, Option<String>)> = None;

        egui::ScrollArea::horizontal().id_salt("data-table-h").auto_shrink([false, false]).show(ui, |ui| {
            ui.set_min_width(total_w);
            ui.spacing_mut().item_spacing.x = 0.0;
            // Header: column name and the variable it feeds, top-aligned in fixed-width cells.
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                ui.allocate_ui(vec2(INDEX_W, 0.0), |ui| {
                    ui.set_width(INDEX_W);
                    ui.weak("#");
                });
                for f in &fields {
                    ui.push_id(f, |ui| {
                        ui.allocate_ui_with_layout(vec2(COL_W - 8.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(COL_W - 8.0);
                            ui.vertical(|ui| {
                                ui.strong(f);
                                let current = names_on_column(&self.ed.doc, f).into_iter().next();
                                let mut options: Vec<(Option<String>, String)> = vec![(None, "Not used".to_owned())];
                                options.extend(names.iter().map(|n| (Some(n.clone()), format!("{{{{{n}}}}}"))));
                                if let Some(c) = &current
                                    && !names.contains(c)
                                {
                                    options.push((Some(c.clone()), format!("{{{{{c}}}}}")));
                                }
                                if let Some(v) = select_bare(ui, &format!("Variable for column {f}"), &current, &options) {
                                    mapping = Some((f.clone(), v));
                                }
                            });
                        });
                        ui.add_space(8.0);
                    });
                }
            });
            ui.separator();
            let Some(data) = &self.merge.data else { return };
            egui::ScrollArea::vertical().id_salt("data-table-v").auto_shrink([false, false]).show_rows(ui, row_h, rows, |ui, range| {
                let style = ui.style().clone();
                let font = TextStyle::Body.resolve(&style);
                for r in range {
                    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, row_h), Sense::click());
                    let selected = self.merge.record == Some(r);
                    let painter = ui.painter_at(rect);
                    let bg = if selected {
                        style.visuals.selection.bg_fill
                    } else if resp.hovered() {
                        style.visuals.widgets.hovered.weak_bg_fill
                    } else if r % 2 == 1 {
                        style.visuals.faint_bg_color
                    } else {
                        Color32::TRANSPARENT
                    };
                    painter.rect_filled(rect, 0.0, bg);
                    let ink = if selected { style.visuals.selection.stroke.color } else { style.visuals.text_color() };
                    let weak = style.visuals.weak_text_color();
                    painter.text(
                        pos2(rect.left() + 6.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        (r + 1).to_string(),
                        font.clone(),
                        if selected { ink } else { weak },
                    );
                    for (c, value) in data.records[r].iter().enumerate() {
                        let x = rect.left() + INDEX_W + COL_W * c as f32;
                        let cell = Rect::from_min_max(pos2(x, rect.top()), pos2(x + COL_W - 8.0, rect.bottom()));
                        painter.with_clip_rect(cell).text(
                            pos2(cell.left(), cell.center().y),
                            Align2::LEFT_CENTER,
                            value.replace('\n', " "),
                            font.clone(),
                            ink,
                        );
                    }
                    if resp.clicked() {
                        picked = Some(r);
                    }
                }
            });
        });

        if let Some(r) = picked {
            self.merge.record = Some(r);
        }
        if let Some((column, choice)) = mapping {
            self.ed.edit("Assign column", |d| match choice {
                Some(name) => map_variable(d, &name, Some(&column)),
                None => {
                    for n in names_on_column(d, &column) {
                        map_variable(d, &n, None);
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rlabels_model::{Object, ObjectKind, TextObject};

    #[test]
    fn mapping_defines_and_unmaps_variables() {
        let mut d = Document::default();
        let id = d.alloc_id();
        d.objects.push(Object::new(id, 0.0, 0.0, 5.0, 5.0, ObjectKind::Text(TextObject { text: "{{name}} {{sku}}".into(), ..Default::default() })));
        assert_eq!(variable_names(&d), ["name", "sku"]);
        // Undefined placeholders read the column of their name.
        assert_eq!(names_on_column(&d, "name"), ["name"]);
        map_variable(&mut d, "sku", Some("Article"));
        assert_eq!(names_on_column(&d, "Article"), ["sku"]);
        map_variable(&mut d, "name", None);
        assert!(names_on_column(&d, "name").is_empty());
        map_variable(&mut d, "name", Some("name"));
        assert_eq!(d.variables[1].column(), Some("name"));
    }
}
