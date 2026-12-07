//! The variables of the selected text or code element: every `{{name}}` in its content, with the
//! kind (data column or date) and settings of each, plus adding new or existing variables.
//! Variables are shared by name, so a change here applies to every element that uses the name.

use crate::widgets::{LINE, field, heading, icon_text_button, select, weak};
use crate::{App, Message, datatable, icons};
use iced::widget::{Column, column, container, row, text, text_input};
use iced::{Background, Border, Color, Element, Length};
use rlabels_model::{ObjectId, ObjectKind, Variable, VariableKind, template, valid_name};

#[derive(Debug, Clone)]
pub enum VarMsg {
    /// Switch a variable to a date (`true`) or a data column (`false`).
    Date(String, bool),
    Column(String, Option<String>),
    Sample(String, String),
    Format(String, String),
    Offset(String, String),
    NewName(String),
    Add,
    Use(String),
}

fn msg(m: VarMsg) -> Message {
    Message::Var(m)
}

/// The variables section for an element whose content is `content`.
pub fn section<'a>(app: &'a App, content: &str) -> Element<'a, Message> {
    let used = template::placeholders(content);
    let mut col = column![heading("Variables")].spacing(6);
    if used.is_empty() {
        col = col.push(weak("Add a variable to fill this element from the data table or with a date."));
    }
    for name in &used {
        col = col.push(editor(app, name));
    }
    col.push(add_row(app, &used)).into()
}

fn input<'a>(value: &str, on_input: impl Fn(String) -> Message + 'a) -> Element<'a, Message> {
    text_input("", value).on_input(on_input).size(13).padding([3, 8]).into()
}

fn editor<'a>(app: &'a App, name: &str) -> Element<'a, Message> {
    let var = app.ed.doc.variables.iter().find(|v| v.name == name).cloned().unwrap_or_else(|| Variable::data(name));
    let is_date = matches!(var.kind, VariableKind::DateTime { .. });
    let n = name.to_owned();
    let kinds = vec![(false, "Data column".to_owned()), (true, "Date / time".to_owned())];
    let mut col: Column<'_, Message> =
        column![field(&format!("{{{{{name}}}}}"), select(kinds, &is_date, move |d| msg(VarMsg::Date(n.clone(), d))))].spacing(6);
    match &var.kind {
        VariableKind::Data { sample, .. } => {
            col = col.push(column_select(app, &var));
            let n = name.to_owned();
            col = col.push(field("Sample", input(sample, move |s| msg(VarMsg::Sample(n.clone(), s)))));
        }
        VariableKind::DateTime { format, offset_days } => {
            let n = name.to_owned();
            col = col.push(field("Format", input(format, move |s| msg(VarMsg::Format(n.clone(), s)))));
            let shown = match &app.var_draft {
                Some((d, v)) if d == name => v.clone(),
                _ => offset_days.to_string(),
            };
            let n = name.to_owned();
            let offset = text_input("", &shown).on_input(move |s| msg(VarMsg::Offset(n.clone(), s))).size(13).padding([3, 8]).width(70);
            col = col.push(field("Offset", row![offset, text("days").size(13)].spacing(4).align_y(iced::Center)));
            let now = rlabels_merge::variable_value(&var, &chrono::Local::now()).unwrap_or_default();
            col = col.push(weak(format!("Today: {now}")));
            col = col.push(weak("%Y year, %m month, %d day, %H:%M time").size(12));
        }
    }
    container(col)
        .padding(8)
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::WHITE)),
            border: Border { color: LINE, width: 1.0, radius: 6.0.into() },
            ..container::Style::default()
        })
        .into()
}

/// The data column a data variable reads, when a table is loaded.
fn column_select<'a>(app: &'a App, var: &Variable) -> Element<'a, Message> {
    let Some(data) = &app.merge.data else {
        return weak("Load a data table below to assign a column.").into();
    };
    let current = var.column().filter(|c| data.fields.iter().any(|f| f == c)).map(str::to_owned);
    let mut options: Vec<(Option<String>, String)> = vec![(None, "Not assigned".to_owned())];
    options.extend(data.fields.iter().map(|f| (Some(f.clone()), f.clone())));
    let name = var.name.clone();
    field("Column", select(options, &current, move |c| msg(VarMsg::Column(name.clone(), c))))
}

fn add_row<'a>(app: &'a App, used: &[String]) -> Element<'a, Message> {
    let name = &app.new_variable;
    let ok = valid_name(name);
    let new = row![
        text_input("New variable name", name)
            .on_input(|s| msg(VarMsg::NewName(s)))
            .on_submit_maybe(ok.then_some(msg(VarMsg::Add)))
            .size(13)
            .padding([3, 8]),
        icon_text_button(icons::VARIABLE, "Add", ok.then_some(msg(VarMsg::Add))),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let mut col = column![new].spacing(6);
    if !name.is_empty() && !ok {
        col = col.push(weak("A name cannot be empty, start or end with spaces, or hold braces."));
    }
    // Variables other elements use, to use here as well.
    let mut others: Vec<String> = Vec::new();
    for n in datatable::variable_names(&app.ed.doc).into_iter().chain(app.ed.doc.variables.iter().map(|v| v.name.clone())) {
        if !used.contains(&n) && !others.contains(&n) {
            others.push(n);
        }
    }
    if !others.is_empty() {
        let mut options: Vec<(Option<String>, String)> = vec![(None, "Use an existing variable…".to_owned())];
        options.extend(others.iter().map(|n| (Some(n.clone()), format!("{{{{{n}}}}}"))));
        col = col.push(select(options, &None, |n| msg(VarMsg::Use(n.unwrap_or_default()))));
    }
    col.into()
}

impl App {
    pub fn variable(&mut self, m: VarMsg) {
        match m {
            VarMsg::Date(name, date) => {
                let n = name.clone();
                self.edit_variable(&name, "kind", |v| *v = if date { Variable::date(n) } else { Variable::data(n) });
            }
            VarMsg::Column(name, column) => self.ed.edit("Assign column", |d| datatable::map_variable(d, &name, column.as_deref())),
            VarMsg::Sample(name, s) => self.edit_variable(&name, "sample", |v| {
                if let VariableKind::Data { sample, .. } = &mut v.kind {
                    *sample = s;
                }
            }),
            VarMsg::Format(name, f) => self.edit_variable(&name, "format", |v| {
                if let VariableKind::DateTime { format, .. } = &mut v.kind {
                    *format = f;
                }
            }),
            VarMsg::Offset(name, s) => {
                let parsed = s.trim().parse::<i64>().ok().filter(|d| d.abs() <= 36500);
                self.var_draft = Some((name.clone(), s));
                if let Some(d) = parsed {
                    self.edit_variable(&name, "offset", |v| {
                        if let VariableKind::DateTime { offset_days, .. } = &mut v.kind {
                            *offset_days = d;
                        }
                    });
                }
            }
            VarMsg::NewName(n) => self.new_variable = n,
            VarMsg::Add => {
                let n = std::mem::take(&mut self.new_variable);
                if !valid_name(&n) {
                    return;
                }
                self.ed.edit("Add variable", |d| {
                    if d.variables.iter().all(|v| v.name != n) {
                        d.variables.push(Variable::data(n.clone()));
                    }
                });
                if let Some(id) = self.ed.single().map(|o| o.id) {
                    self.append_placeholder(id, &n);
                }
            }
            VarMsg::Use(n) => {
                if n.is_empty() {
                    return;
                }
                if let Some(id) = self.ed.single().map(|o| o.id) {
                    self.append_placeholder(id, &n);
                }
            }
        }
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
            if let Some(v) = d.variables.get_mut(at) {
                f(v);
            }
        });
    }
}
