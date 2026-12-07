//! Small widgets: flat icon buttons with tooltips, pill buttons,
//! section headings, labelled fields and number inputs.

use crate::Message;
use crate::icons::Icon;
use iced::widget::{button, column, container, mouse_area, pick_list, row, rule, svg, text, text_input, tooltip};
use iced::{Background, Border, Color, Element, Length, Shadow, Theme, mouse};
use std::fmt;

pub const ACCENT: Color = Color::from_rgb(0.12, 0.47, 0.88);
pub const INK: Color = Color::from_rgb(0.13, 0.13, 0.13);
pub const WEAK: Color = Color::from_rgb(0.52, 0.52, 0.52);
pub const LINE: Color = Color::from_rgb(0.84, 0.84, 0.84);
pub const PANEL: Color = Color::from_rgb(0.97, 0.97, 0.97);
pub const ERROR: Color = Color::from_rgb(0.82, 0.18, 0.16);
pub const WARN: Color = Color::from_rgb(0.80, 0.47, 0.0);
const HOVER: Color = Color::from_rgb(0.90, 0.90, 0.90);
const SELECTED: Color = Color::from_rgb(0.85, 0.91, 0.98);

/// An icon at `size` pixels, in `color`.
pub fn icon<'a>(i: Icon, size: f32, color: Color) -> svg::Svg<'a> {
    svg(i.handle()).width(size).height(size).style(move |_, _| svg::Style { color: Some(color) })
}

fn flat(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let background = match status {
            button::Status::Hovered | button::Status::Pressed => Some(Background::Color(if selected { SELECTED } else { HOVER })),
            _ if selected => Some(Background::Color(SELECTED)),
            _ => None,
        };
        button::Style {
            background,
            text_color: INK,
            border: Border { color: if selected { ACCENT } else { Color::TRANSPARENT }, width: if selected { 1.0 } else { 0.0 }, radius: 4.0.into() },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Wraps `content` in a tooltip showing `tip`.
pub fn tip<'a>(content: impl Into<Element<'a, Message>>, tip: &str) -> Element<'a, Message> {
    let bubble = container(text(tip.to_owned()).size(12)).padding([3, 6]).style(|_| container::Style {
        background: Some(Background::Color(Color::from_rgb(0.2, 0.2, 0.2))),
        text_color: Some(Color::WHITE),
        border: Border { radius: 4.0.into(), ..Border::default() },
        ..container::Style::default()
    });
    tooltip(content, bubble, tooltip::Position::Bottom).gap(4).into()
}

/// A flat icon button; disabled when `msg` is `None`.
pub fn icon_button<'a>(i: Icon, hint: &str, msg: Option<Message>) -> Element<'a, Message> {
    let color = if msg.is_some() { INK } else { LINE };
    tip(button(icon(i, 15.0, color)).padding(5).style(flat(false)).on_press_maybe(msg), hint)
}

/// A flat icon button that shows whether it is on.
pub fn tool_button<'a>(i: Icon, hint: &str, active: bool, msg: Message) -> Element<'a, Message> {
    tip(button(icon(i, 15.0, if active { ACCENT } else { INK })).padding(5).style(flat(active)).on_press(msg), hint)
}

fn pill(primary: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let (bg, fg, border) = match (primary, status) {
            (_, button::Status::Disabled) => (PANEL, WEAK, LINE),
            (true, button::Status::Hovered | button::Status::Pressed) => (Color::from_rgb(0.08, 0.40, 0.80), Color::WHITE, Color::TRANSPARENT),
            (true, _) => (ACCENT, Color::WHITE, Color::TRANSPARENT),
            (false, button::Status::Hovered | button::Status::Pressed) => (HOVER, INK, Color::from_rgb(0.4, 0.4, 0.4)),
            (false, _) => (Color::WHITE, INK, Color::from_rgb(0.45, 0.45, 0.45)),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border { color: border, width: 1.0, radius: 14.0.into() },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// A rounded button with a label.
pub fn text_button<'a>(label: &str, msg: Option<Message>) -> Element<'a, Message> {
    button(text(label.to_owned()).size(13)).padding([3, 12]).style(pill(false)).on_press_maybe(msg).into()
}

/// A rounded button with an icon and a label.
pub fn icon_text_button<'a>(i: Icon, label: &str, msg: Option<Message>) -> Element<'a, Message> {
    let color = if msg.is_some() { INK } else { WEAK };
    let content = row![icon(i, 14.0, color), text(label.to_owned()).size(13)].spacing(6).align_y(iced::Center);
    button(content).padding([3, 12]).style(pill(false)).on_press_maybe(msg).into()
}

/// The blue call-to-action button.
pub fn primary_button<'a>(i: Icon, label: &str, msg: Option<Message>) -> Element<'a, Message> {
    let content = row![icon(i, 15.0, Color::WHITE), text(label.to_owned()).size(13)].spacing(6).align_y(iced::Center);
    button(content).padding([5, 16]).style(pill(true)).on_press_maybe(msg).into()
}

/// A panel section title with a line under it.
pub fn heading<'a>(title: &str) -> Element<'a, Message> {
    column![text(title.to_owned()).size(14), rule::horizontal(1)].spacing(4).padding(iced::Padding { top: 6.0, ..iced::Padding::ZERO }).into()
}

/// Weak (grey) text.
pub fn weak<'a>(t: impl ToString) -> iced::widget::Text<'a> {
    text(t.to_string()).size(13).color(WEAK)
}

/// A label in front of a control.
pub fn field<'a>(label: &str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![text(label.to_owned()).size(13).color(Color::from_rgb(0.3, 0.3, 0.3)), control.into()].spacing(6).align_y(iced::Center).into()
}

/// A number field: shows `draft` while the user types, else `value`. Dragging the label
/// sideways, the mouse wheel over the field and Up/Down while it has focus change the value in
/// steps (Shift: ten steps, Ctrl/Alt: a tenth).
pub fn number<'a>(label: &str, value: f64, draft: Option<&String>, unit: &str, key: crate::Num) -> Element<'a, Message> {
    let shown = draft.cloned().unwrap_or_else(|| if value.fract() == 0.0 && unit.is_empty() { format!("{value:.0}") } else { format!("{value:.1}") });
    let input = text_input("", &shown).id(key.widget_id()).on_input(move |s| Message::Number(key, s)).size(13).padding([2, 8]).width(70).style(
        |theme, status| {
            let mut s = text_input::default(theme, status);
            s.border.radius = 12.0.into();
            s.background = Background::Color(Color::from_rgb(0.92, 0.92, 0.92));
            s.border.color = Color::TRANSPARENT;
            s
        },
    );
    let input = mouse_area(input).on_scroll(move |d| {
        let lines = match d {
            mouse::ScrollDelta::Lines { y, .. } => y,
            mouse::ScrollDelta::Pixels { y, .. } => y / 40.0,
        };
        Message::NumWheel(key, lines)
    });
    let name = mouse_area(text(label.to_owned()).size(13).color(Color::from_rgb(0.3, 0.3, 0.3)))
        .on_press(Message::ScrubStart(key))
        .interaction(mouse::Interaction::ResizingHorizontally);
    row![name, input, text(unit.to_owned()).size(13)].spacing(6).align_y(iced::Center).into()
}

/// A choice in a drop-down list: the value and its label.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice<T> {
    pub value: T,
    pub label: String,
}

impl<T> fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// A drop-down list over `(value, label)` pairs.
pub fn select<'a, T>(options: Vec<(T, String)>, current: &T, on_pick: impl Fn(T) -> Message + 'a) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
{
    let choices: Vec<Choice<T>> = options.into_iter().map(|(value, label)| Choice { value, label }).collect();
    let selected = choices.iter().find(|c| &c.value == current).cloned();
    pick_list(choices, selected, move |c: Choice<T>| on_pick(c.value)).text_size(13).padding([3, 8]).width(Length::Fill).into()
}
