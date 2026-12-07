//! The bottom panel: the loaded CSV/TSV file, a `{{variable}}` choice per
//! column header, and the row the canvas previews.

use crate::widgets::{ERROR, INK, icon_button, icon_text_button, select, weak};
use crate::{App, Message, icons};
use iced::widget::{Column, Row, button, checkbox, column, container, row, rule, scrollable, space, text};
use iced::{Background, Border, Color, Element, Length, Shadow, Task};
use rlabels_model::{Document, MergeSettings, Variable, VariableKind};

const INDEX_W: f32 = 48.0;
const COL_W: f32 = 200.0;

/// The names a column can feed: every `{{name}}` the elements use and every data variable.
pub(crate) fn variable_names(doc: &Document) -> Vec<String> {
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
pub(crate) fn names_on_column(doc: &Document, column: &str) -> Vec<String> {
    let mut out: Vec<String> = rlabels_merge::variables_on_column(doc, column).into_iter().map(str::to_owned).collect();
    if doc.variables.iter().all(|v| v.name != column) && doc.placeholders().iter().any(|p| p == column) {
        out.push(column.to_owned());
    }
    out
}

/// Maps `name` to `column` (`None`: no column), defining it as a data variable if needed.
pub(crate) fn map_variable(doc: &mut Document, name: &str, column: Option<&str>) {
    let mapped = match column {
        Some(c) if c == name => None,
        Some(c) => Some(c.to_owned()),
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

pub fn update(app: &mut App, message: Message) -> Task<Message> {
    match message {
        Message::LoadData => {
            let dialog = rfd::AsyncFileDialog::new().set_title("Load data").add_filter("CSV / TSV", &["csv", "tsv", "txt"]);
            return Task::perform(async move { dialog.pick_file().await.map(|f| f.path().to_owned()) }, Message::DataPicked);
        }
        Message::DataPicked(Some(path)) => {
            let source = rlabels_merge::relative_source(app.ed.path.as_deref(), &path);
            app.ed.edit("Load data", |d| d.merge = Some(MergeSettings { source, delimiter: None, has_header: true }));
            app.merge.record = Some(0);
            app.reload_merge();
        }
        Message::ReloadData => app.reload_merge(),
        Message::RemoveData => {
            app.ed.edit("Remove data", |d| d.merge = None);
            app.reload_merge();
        }
        Message::HeaderRow(v) => {
            app.ed.edit("Data header", |d| d.merge.iter_mut().for_each(|m| m.has_header = v));
            app.reload_merge();
        }
        Message::Delimiter(v) => {
            app.ed.edit("Data delimiter", |d| d.merge.iter_mut().for_each(|m| m.delimiter = v));
            app.reload_merge();
        }
        Message::PreviewRow(v) => app.merge.record = v.then_some(0),
        Message::Row(r) => app.merge.record = Some(r),
        Message::MapColumn(column, choice) => app.ed.edit("Assign column", |d| match choice {
            Some(name) => map_variable(d, &name, Some(&column)),
            None => {
                for n in names_on_column(d, &column) {
                    map_variable(d, &n, None);
                }
            }
        }),
        _ => {}
    }
    Task::none()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let mut bar =
        row![text("Data").size(14), icon_text_button(icons::IMPORT, "Load data…", Some(Message::LoadData))].spacing(8).align_y(iced::Center);
    if let Some(m) = &app.ed.doc.merge {
        bar = bar.push(icon_button(icons::REFRESH, "Reload the file", Some(Message::ReloadData)));
        bar = bar.push(icon_button(icons::REMOVE, "Remove the data table", Some(Message::RemoveData)));
        bar = bar.push(container(rule::vertical(1)).height(18));
        bar = bar.push(checkbox(m.has_header).label("Header row").text_size(13).size(16).on_toggle(Message::HeaderRow));
        let delims =
            vec![(None, "Detect".to_owned()), (Some(','), "Comma".to_owned()), (Some(';'), "Semicolon".to_owned()), (Some('\t'), "Tab".to_owned())];
        bar = bar.push(text("Delimiter").size(13)).push(container(select(delims, &m.delimiter, Message::Delimiter)).width(160));
    }
    bar = bar.push(space::horizontal());
    if let Some(n) = app.merge.data.as_ref().map(|d| d.records.len()) {
        bar = bar.push(row_navigation(app, n));
    }
    let mut col = column![bar].spacing(6);
    if let Some(e) = &app.merge.error {
        col = col.push(text(e.clone()).size(13).color(ERROR));
    }
    if app.merge.data.is_none() {
        col = col.push(weak(
            "Load a CSV or TSV file to print one label per row. Assign its columns to the {{variables}} of your text and codes in the column headers; picking a row shows it on the label.",
        ));
        return col.into();
    }
    col.push(rule::horizontal(1)).push(table(app)).into()
}

fn row_navigation(app: &App, n: usize) -> Element<'_, Message> {
    if n == 0 {
        return weak("No rows").into();
    }
    let r = app.merge.record;
    let back = r.is_some_and(|r| r > 0);
    let fwd = r.is_some_and(|r| r + 1 < n);
    row![
        checkbox(r.is_some()).label("Preview on the label").text_size(13).size(16).on_toggle(Message::PreviewRow),
        icon_button(icons::FIRST, "First row", back.then_some(Message::Row(0))),
        icon_button(icons::PREV, "Previous row", back.then(|| Message::Row(r.unwrap_or(1) - 1))),
        text(match r {
            Some(r) => format!("Row {} of {n}", r + 1),
            None => format!("{n} rows"),
        })
        .size(13),
        icon_button(icons::NEXT, "Next row", fwd.then(|| Message::Row(r.unwrap_or(0) + 1))),
        icon_button(icons::LAST, "Last row", fwd.then_some(Message::Row(n - 1))),
    ]
    .spacing(4)
    .align_y(iced::Center)
    .into()
}

fn table(app: &App) -> Element<'_, Message> {
    let Some(data) = &app.merge.data else { return space::horizontal().into() };
    let names = variable_names(&app.ed.doc);
    let mut header = Row::new().push(container(weak("#")).width(INDEX_W));
    for f in &data.fields {
        let current = names_on_column(&app.ed.doc, f).into_iter().next();
        let mut options: Vec<(Option<String>, String)> = vec![(None, "Not used".to_owned())];
        options.extend(names.iter().map(|n| (Some(n.clone()), format!("{{{{{n}}}}}"))));
        if let Some(c) = &current
            && !names.contains(c)
        {
            options.push((Some(c.clone()), format!("{{{{{c}}}}}")));
        }
        let column = f.clone();
        let pick = select(options, &current, move |v| Message::MapColumn(column.clone(), v));
        header = header.push(
            container(column![text(f.clone()).size(13), pick].spacing(2)).width(COL_W).padding(iced::Padding { right: 8.0, ..iced::Padding::ZERO }),
        );
    }
    let mut rows = Column::new();
    for (i, record) in data.records.iter().enumerate() {
        let selected = app.merge.record == Some(i);
        let mut cells =
            Row::new().push(container(text((i + 1).to_string()).size(13).color(if selected { INK } else { crate::widgets::WEAK })).width(INDEX_W));
        for value in record {
            cells = cells.push(container(text(value.replace('\n', " ")).size(13)).width(COL_W).clip(true));
        }
        rows = rows.push(button(cells).padding([2, 0]).on_press(Message::Row(i)).style(move |_, status| button::Style {
            background: match status {
                _ if selected => Some(Background::Color(Color::from_rgb(0.56, 0.80, 0.98))),
                button::Status::Hovered => Some(Background::Color(Color::from_rgb(0.92, 0.92, 0.92))),
                _ if i % 2 == 1 => Some(Background::Color(Color::from_rgb(0.95, 0.95, 0.95))),
                _ => None,
            },
            text_color: INK,
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        }));
    }
    let body = column![header, rule::horizontal(1), scrollable(rows).height(Length::Fill)].spacing(4);
    scrollable(body).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::default())).height(Length::Fill).into()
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
