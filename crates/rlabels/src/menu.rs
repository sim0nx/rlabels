//! The menu bar with its drop-down menus, and the toolbar under it.

use crate::settings::SettingsMsg;
use crate::widgets::{INK, LINE, WEAK, icon_button, primary_button};
use crate::{App, Message, icons, printing::PrinterMsg};
use iced::widget::{Space, button, column, container, mouse_area, row, rule, space, text};
use iced::{Background, Border, Color, Element, Length, Padding, Shadow, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    Object,
    View,
}

/// The titles and their widths (so a drop-down opens under its title).
const TITLES: [(Menu, &str, f32); 4] =
    [(Menu::File, "File", 44.0), (Menu::Edit, "Edit", 44.0), (Menu::Object, "Object", 60.0), (Menu::View, "View", 50.0)];

fn flat(open: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: match status {
            button::Status::Hovered | button::Status::Pressed => Some(Background::Color(Color::from_rgb(0.88, 0.88, 0.88))),
            _ if open => Some(Background::Color(Color::from_rgb(0.88, 0.88, 0.88))),
            _ => None,
        },
        text_color: if matches!(status, button::Status::Disabled) { WEAK } else { INK },
        border: Border { radius: 4.0.into(), ..Border::default() },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn bar(app: &App) -> Element<'_, Message> {
    let mut r = row![].spacing(0).padding([2, 8]);
    for (m, title, w) in TITLES {
        let open = app.menu == Some(m);
        let next = if open { None } else { Some(m) };
        let title = button(text(title).size(13).center()).width(w).padding([4, 0]).style(flat(open)).on_press(Message::Menu(next));
        r = r.push(mouse_area(title).on_enter(Message::MenuHover(m)));
    }
    container(r).width(Length::Fill).style(crate::panel).into()
}

fn item<'a>(label: &str, keys: &str, msg: Option<Message>) -> Element<'a, Message> {
    let content = row![text(label.to_owned()).size(13), space::horizontal(), text(keys.to_owned()).size(12).color(WEAK)].spacing(16);
    button(content).width(Length::Fill).padding([4, 10]).style(flat(false)).on_press_maybe(msg.map(|m| Message::MenuCommand(Box::new(m)))).into()
}

/// A menu item with a check mark when `on`.
fn check_item<'a>(label: &str, on: bool, msg: Message) -> Element<'a, Message> {
    item(&format!("{} {label}", if on { "✓" } else { "   " }), "", Some(msg))
}

/// `s` cut in the middle to at most `max` characters.
fn shorten(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_owned();
    }
    let keep = max.saturating_sub(1) / 2;
    let head: String = s.chars().take(keep).collect();
    let tail: String = s.chars().skip(n - keep).collect();
    format!("{head}…{tail}")
}

fn divider<'a>() -> Element<'a, Message> {
    container(rule::horizontal(1)).padding([3, 0]).into()
}

pub fn dropdown(app: &App, menu: Menu) -> Element<'_, Message> {
    let sel = !app.ed.selection.is_empty();
    let some = |on: bool, m: Message| on.then_some(m);
    let items: Vec<Element<'_, Message>> = match menu {
        Menu::File => {
            let mut v = vec![item("New", "Ctrl+N", Some(Message::New)), item("Open…", "Ctrl+O", Some(Message::Open))];
            if !app.recent.is_empty() {
                v.push(divider());
                v.push(container(text("Recent").size(12).color(WEAK)).padding([2, 10]).into());
                for p in &app.recent {
                    let name = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
                    let folder = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
                    v.push(item(&name, &shorten(&folder, 34), Some(Message::OpenRecent(p.clone()))));
                }
                v.push(divider());
            }
            v.extend([
                item("Save", "Ctrl+S", Some(Message::Save)),
                item("Save As…", "Ctrl+Shift+S", Some(Message::SaveAs)),
                divider(),
                item("Load Data…", "", Some(Message::LoadData)),
                item("Export PNG…", "Ctrl+E", Some(Message::ExportPng)),
                item("Print…", "Ctrl+P", Some(Message::Printer(PrinterMsg::OpenDialog))),
                divider(),
                item("Quit", "Ctrl+Q", Some(Message::Quit)),
            ]);
            v
        }
        Menu::Edit => vec![
            item("Undo", "Ctrl+Z", some(app.ed.history.undo_label().is_some(), Message::Undo)),
            item("Redo", "Ctrl+Shift+Z", some(app.ed.history.redo_label().is_some(), Message::Redo)),
            divider(),
            item("Cut", "Ctrl+X", some(sel, Message::Cut)),
            item("Copy", "Ctrl+C", some(sel, Message::Copy)),
            item("Paste", "Ctrl+V", Some(Message::Paste)),
            item("Duplicate", "Ctrl+D", some(sel, Message::Duplicate)),
            item("Delete", "Del", some(sel, Message::Delete)),
            divider(),
            item("Select All", "Ctrl+A", Some(Message::SelectAll)),
            divider(),
            item("Settings…", "Ctrl+,", Some(Message::Settings(SettingsMsg::Open))),
        ],
        Menu::Object => vec![
            item("Bring to Front", "", some(sel, Message::Restack(true, true))),
            item("Bring Forward", "", some(sel, Message::Restack(true, false))),
            item("Send Backward", "", some(sel, Message::Restack(false, false))),
            item("Send to Back", "", some(sel, Message::Restack(false, true))),
        ],
        Menu::View => vec![
            item("Zoom In", "Ctrl++", Some(Message::ZoomIn)),
            item("Zoom Out", "Ctrl+-", Some(Message::ZoomOut)),
            item("Fit the Label", "Ctrl+0", Some(Message::ZoomFit)),
            divider(),
            check_item("Grid", app.view.grid, Message::Grid),
            check_item("Snap to Grid", app.view.snap, Message::Snap),
            check_item("Black-and-White Preview", app.view.print_preview, Message::PrintPreview),
        ],
    };
    let left: f32 = 8.0 + TITLES.iter().take_while(|(m, _, _)| *m != menu).map(|(_, _, w)| w).sum::<f32>();
    let card =
        container(column(items).width(if menu == Menu::File && !app.recent.is_empty() { 420 } else { 260 })).padding(4).style(|_| container::Style {
            background: Some(Background::Color(Color::WHITE)),
            border: Border { color: LINE, width: 1.0, radius: 6.0.into() },
            shadow: Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.18), offset: iced::Vector::new(0.0, 3.0), blur_radius: 10.0 },
            ..container::Style::default()
        });
    column![Space::new().height(30), row![Space::new().width(left), card]].padding(Padding::ZERO).into()
}

pub fn toolbar(app: &App) -> Element<'_, Message> {
    let sep = || container(rule::vertical(1)).height(20).padding([0, 4]);
    let label = match app.merge.data.as_ref().map(|d| d.records.len()) {
        Some(n) => format!("Print {n} label(s)"),
        None => "Print".to_owned(),
    };
    let r = row![
        icon_button(icons::NEW, "New (Ctrl+N)", Some(Message::New)),
        icon_button(icons::OPEN, "Open… (Ctrl+O)", Some(Message::Open)),
        icon_button(icons::SAVE, "Save (Ctrl+S)", Some(Message::Save)),
        sep(),
        icon_button(icons::UNDO, "Undo (Ctrl+Z)", app.ed.history.undo_label().is_some().then_some(Message::Undo)),
        icon_button(icons::REDO, "Redo (Ctrl+Shift+Z)", app.ed.history.redo_label().is_some().then_some(Message::Redo)),
        sep(),
        icon_button(icons::ZOOM_OUT, "Zoom out (Ctrl+-)", Some(Message::ZoomOut)),
        icon_button(icons::ZOOM_IN, "Zoom in (Ctrl+=)", Some(Message::ZoomIn)),
        icon_button(icons::FIT, "Fit the label (Ctrl+0)", Some(Message::ZoomFit)),
        sep(),
        icon_button(icons::TABLE, "Load data… (one label per row)", Some(Message::LoadData)),
        icon_button(icons::SETTINGS, "Settings (Ctrl+,)", Some(Message::Settings(SettingsMsg::Open))),
        space::horizontal(),
        primary_button(icons::PRINT, &label, app.printer.job.is_none().then_some(Message::Printer(PrinterMsg::OpenDialog))),
    ]
    .spacing(2)
    .align_y(iced::Center)
    .padding([4, 8]);
    container(r).width(Length::Fill).style(crate::panel).into()
}
