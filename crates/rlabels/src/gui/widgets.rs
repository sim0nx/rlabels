//! Small wrappers over the controls the panels use, so each returns the new value when the user
//! changed it. Buttons, check boxes, text fields and selects are craft components; numbers are
//! egui drag values (drag to scrub, click to type).

use craft::behavior::IconId;
use craft::egui::{self, Ui};
use craft::theme::Variant;
use craft::ui::buttons::{Button, IconButton, ToggleButton};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _};
use craft::ui::pickers::Select;
use craft::ui::text::TextField;

/// A push button; true when clicked.
pub fn button(ui: &mut Ui, label: &str) -> bool {
    Button::new(label.to_owned()).show(ui).clicks > 0
}

/// A push button with an icon in front of its label; true when clicked.
pub fn icon_text_button(ui: &mut Ui, icon: IconId, label: &str) -> bool {
    Button::new(label.to_owned()).icon(icon).show(ui).clicks > 0
}

/// The window's main action (filled in the accent colour) with an icon; true when clicked.
pub fn primary_button(ui: &mut Ui, icon: IconId, label: &str) -> bool {
    Button::new(label.to_owned()).icon(icon).variant(Variant::PRIMARY).show(ui).clicks > 0
}

/// A square toolbar button showing only `icon`, with `tip` as tooltip and accessible name; true
/// when clicked.
pub fn icon_button(ui: &mut Ui, icon: IconId, tip: &str) -> bool {
    IconButton::new(icon).label(tip.to_owned()).tooltip(tip.to_owned()).show(ui).clicks > 0
}

/// An icon button that is on while `on`, for a tool palette; true when clicked.
pub fn tool_button(ui: &mut Ui, icon: IconId, tip: &str, on: bool) -> bool {
    ToggleButton::new(tip.to_owned(), Bind::given(on)).icon(icon).icon_only().tooltip(tip.to_owned()).show(ui).value().is_some()
}

/// A check box; the new value when toggled.
pub fn check(ui: &mut Ui, label: &str, value: bool) -> Option<bool> {
    Checkbox::new(Bind::given(value)).label(label.to_owned()).show(ui).value().copied()
}

/// A one-line text field with its label in front; the new text when edited.
pub fn text(ui: &mut Ui, label: &str, value: &str) -> Option<String> {
    ui.horizontal(|ui| {
        ui.label(label);
        TextField::new(label.to_owned(), Bind::given(value.to_owned())).show(ui).value().cloned()
    })
    .inner
}

/// A multi-line text field under its label.
pub fn text_lines(ui: &mut Ui, label: &str, value: &str, lines: usize) -> Option<String> {
    ui.label(label);
    TextField::new(label.to_owned(), Bind::given(value.to_owned())).lines(lines).show(ui).value().cloned()
}

/// A select over `options` with its label in front; the picked value when it changed.
pub fn select<T: Clone + PartialEq + Send + Sync + std::fmt::Debug + 'static>(
    ui: &mut Ui,
    label: &str,
    value: &T,
    options: &[(T, String)],
) -> Option<T> {
    let entries: Vec<Entry<T>> = options.iter().map(|(v, l)| Entry::new(v.clone(), l.clone())).collect();
    let picked = ui
        .horizontal(|ui| {
            ui.label(label);
            Select::new(label.to_owned(), Bind::given(value.clone()), &entries).show(ui).value().cloned()
        })
        .inner;
    picked.filter(|p| p != value)
}

/// A select without a visible label (`name` is its accessible name); the picked value when it
/// changed.
pub fn select_bare<T: Clone + PartialEq + Send + Sync + std::fmt::Debug + 'static>(
    ui: &mut Ui,
    name: &str,
    value: &T,
    options: &[(T, String)],
) -> Option<T> {
    let entries: Vec<Entry<T>> = options.iter().map(|(v, l)| Entry::new(v.clone(), l.clone())).collect();
    Select::new(name.to_owned(), Bind::given(value.clone()), &entries).show(ui).value().cloned().filter(|p| p != value)
}

/// A labelled number in `unit`, dragged or typed; the new value when changed.
pub fn number(ui: &mut Ui, label: &str, value: f64, range: std::ops::RangeInclusive<f64>, speed: f64, unit: &str) -> Option<f64> {
    drag(ui, label, value, range, speed, unit, 2)
}

/// A labelled whole number; the new value when changed.
pub fn integer(ui: &mut Ui, label: &str, value: f64, range: std::ops::RangeInclusive<f64>, speed: f64, unit: &str) -> Option<f64> {
    drag(ui, label, value, range, speed, unit, 0).map(f64::round)
}

fn drag(ui: &mut Ui, label: &str, value: f64, range: std::ops::RangeInclusive<f64>, speed: f64, unit: &str, decimals: usize) -> Option<f64> {
    let mut v = value;
    let changed = ui
        .horizontal(|ui| {
            ui.label(label);
            ui.add(egui::DragValue::new(&mut v).range(range).speed(speed).max_decimals(decimals).suffix(unit)).changed()
        })
        .inner;
    (changed && v != value).then_some(v)
}

/// A section heading.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.strong(text);
    ui.separator();
}
