//! The variables of the selected text or code element: every `{{name}}` in its content, with the
//! kind (data column or date) and settings of each, plus adding new or existing variables.
//! Variables are shared by name, so a change here applies to every element that uses the name.

use super::widgets::{icon_text_button, integer, select, select_bare, text};
use super::{App, icons};
use craft::egui::{self, Ui};
use rlabels_model::{ObjectId, ObjectKind, Variable, VariableKind, template, valid_name};

/// The kinds a variable can be switched between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Data,
    Date,
}

impl App {
    pub(super) fn element_variables(&mut self, ui: &mut Ui, id: ObjectId, content: &str) {
        ui.add_space(4.0);
        ui.strong("Variables");
        let used = template::placeholders(content);
        if used.is_empty() {
            ui.weak("Add a variable to fill this element from the data table or with a date.");
        }
        for name in &used {
            ui.push_id(name, |ui| self.variable_editor(ui, name));
        }
        self.add_variable_row(ui, id, &used);
    }

    fn variable_editor(&mut self, ui: &mut Ui, name: &str) {
        let var = self.ed.doc.variables.iter().find(|v| v.name == name).cloned().unwrap_or_else(|| Variable::data(name));
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let kind = match var.kind {
                VariableKind::Data { .. } => Kind::Data,
                VariableKind::DateTime { .. } => Kind::Date,
            };
            let kinds = vec![(Kind::Data, "Data column".to_owned()), (Kind::Date, "Date / time".to_owned())];
            if let Some(k) = select(ui, &format!("{{{{{name}}}}}"), &kind, &kinds) {
                self.edit_variable(name, "kind", |v| {
                    *v = match k {
                        Kind::Data => Variable::data(name),
                        Kind::Date => Variable::date(name),
                    }
                });
            }
            match &var.kind {
                VariableKind::Data { sample, .. } => {
                    self.column_select(ui, &var);
                    if let Some(s) = text(ui, "Sample", sample) {
                        self.edit_variable(name, "sample", |v| {
                            if let VariableKind::Data { sample, .. } = &mut v.kind {
                                *sample = s;
                            }
                        });
                    }
                }
                VariableKind::DateTime { format, offset_days } => {
                    if let Some(f) = text(ui, "Format", format) {
                        self.edit_variable(name, "format", |v| {
                            if let VariableKind::DateTime { format, .. } = &mut v.kind {
                                *format = f;
                            }
                        });
                    }
                    if let Some(d) = integer(ui, "Offset", *offset_days as f64, -36500.0..=36500.0, 0.2, " days") {
                        self.edit_variable(name, "offset", |v| {
                            if let VariableKind::DateTime { offset_days, .. } = &mut v.kind {
                                *offset_days = d as i64;
                            }
                        });
                    }
                    let now = rlabels_merge::variable_value(&var, &chrono::Local::now()).unwrap_or_default();
                    ui.weak(format!("Today: {now}   (%Y year, %m month, %d day, %H:%M time)"));
                }
            }
        });
    }

    /// The data column a data variable reads, when a table is loaded.
    fn column_select(&mut self, ui: &mut Ui, var: &Variable) {
        let Some(data) = &self.merge.data else {
            ui.weak("Load a data table below to assign a column.");
            return;
        };
        let current = var.column().filter(|c| data.fields.iter().any(|f| f == c)).map(str::to_owned);
        let mut options: Vec<(Option<String>, String)> = vec![(None, "Not assigned".to_owned())];
        options.extend(data.fields.iter().map(|f| (Some(f.clone()), f.clone())));
        if let Some(c) = select(ui, "Column", &current, &options) {
            let name = var.name.clone();
            self.ed.edit("Assign column", |d| {
                super::datatable::map_variable(d, &name, c.as_deref());
            });
        }
    }

    fn add_variable_row(&mut self, ui: &mut Ui, id: ObjectId, used: &[String]) {
        let key = ui.scope_id().with("new-variable");
        let mut name: String = ui.data_mut(|d| d.get_temp(key)).unwrap_or_default();
        if let Some(v) = text(ui, "New variable", &name) {
            name = v;
        }
        // Variables other elements define, to use here as well.
        let others: Vec<String> = super::datatable::variable_names(&self.ed.doc)
            .into_iter()
            .chain(self.ed.doc.variables.iter().map(|v| v.name.clone()))
            .filter(|n| !used.contains(n))
            .fold(Vec::new(), |mut acc, n| {
                if !acc.contains(&n) {
                    acc.push(n);
                }
                acc
            });
        ui.horizontal(|ui| {
            ui.add_enabled_ui(valid_name(&name), |ui| {
                if icon_text_button(ui, icons::VARIABLE, "Add") {
                    let n = name.clone();
                    self.ed.edit("Add variable", |d| {
                        if d.variables.iter().all(|v| v.name != n) {
                            d.variables.push(Variable::data(n.clone()));
                        }
                    });
                    self.append_placeholder(id, &n);
                    name.clear();
                }
            });
            if !others.is_empty() {
                let mut options: Vec<(Option<String>, String)> = vec![(None, "Use existing…".to_owned())];
                options.extend(others.iter().map(|n| (Some(n.clone()), format!("{{{{{n}}}}}"))));
                if let Some(Some(n)) = select_bare(ui, "Use an existing variable", &None, &options) {
                    self.append_placeholder(id, &n);
                }
            }
        });
        if !name.is_empty() && !valid_name(&name) {
            ui.weak("A name cannot be empty, start or end with spaces, or hold braces.");
        }
        ui.data_mut(|d| d.insert_temp(key, name));
    }

    /// Appends `{{name}}` to the content of text or code element `id`.
    fn append_placeholder(&mut self, id: ObjectId, name: &str) {
        let token = format!("{{{{{name}}}}}");
        self.ed.edit("Insert variable", |d| {
            if let Some(o) = d.object_mut(id) {
                match &mut o.kind {
                    ObjectKind::Text(t) => t.text.push_str(&token),
                    ObjectKind::Barcode(b) => b.data.push_str(&token),
                    _ => {}
                }
            }
        });
    }

    /// Changes variable `name`, defining it first (as a data variable) if only a placeholder
    /// names it.
    fn edit_variable(&mut self, name: &str, field: &str, f: impl FnOnce(&mut Variable)) {
        self.ed.edit_merged("Change variable", &format!("var.{name}.{field}"), |d| {
            let at = match d.variables.iter().position(|v| v.name == name) {
                Some(at) => at,
                None => {
                    d.variables.push(Variable::data(name));
                    d.variables.len() - 1
                }
            };
            f(&mut d.variables[at]);
        });
    }
}
