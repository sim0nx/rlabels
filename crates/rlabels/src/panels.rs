//! The left panel: tool palette, object list and printer.

use crate::widgets::{ACCENT, ERROR, INK, heading, icon_button, tool_button};
use crate::{App, Message, icons, printing};
use iced::widget::{Column, button, column, row, text};
use iced::{Background, Border, Color, Element, Length, Shadow};
use rlabels_editor::Tool;

fn tool_icon(t: Tool) -> icons::Icon {
    match t {
        Tool::Select => icons::SELECT,
        Tool::Text => icons::TEXT,
        Tool::Box => icons::BOX,
        Tool::Ellipse => icons::ELLIPSE,
        Tool::Line => icons::LINE,
        Tool::Barcode => icons::CODE,
        Tool::Image => icons::IMAGE,
    }
}

pub fn left(app: &App) -> Element<'_, Message> {
    let mut tools = row![].spacing(2);
    for t in Tool::ALL {
        let hint = match t {
            Tool::Select => "Select and move",
            Tool::Barcode => "Barcode or 2D code",
            Tool::Image => "Image: click on the label, then pick the file",
            _ => t.name(),
        };
        tools = tools.push(tool_button(tool_icon(t), hint, app.ed.tool == t, Message::Tool(t)));
    }
    column![heading("Tools"), tools, heading("Objects"), objects(app), heading("Printer"), printing::panel(app)].spacing(6).width(Length::Fill).into()
}

fn objects(app: &App) -> Element<'_, Message> {
    let doc = &app.ed.doc;
    if doc.objects.is_empty() {
        return crate::widgets::weak("Pick a tool and click or drag on the label.").into();
    }
    let mut list = Column::new().spacing(0);
    // Topmost first, as in a layer list.
    for o in doc.objects.iter().rev() {
        let selected = app.ed.selection.contains(&o.id);
        let outside = doc.outside_print_area(o);
        let (eye, eye_tip) = if o.visible { (icons::SHOWN, "Hide") } else { (icons::HIDDEN, "Show") };
        let (lock, lock_tip) = if o.locked { (icons::LOCKED, "Unlock") } else { (icons::UNLOCKED, "Lock") };
        let name = text(o.display_name()).size(13).color(if outside { ERROR } else { INK });
        let pick = button(name).width(Length::Fill).padding([3, 6]).on_press(Message::Pick(o.id)).style(move |_, status| button::Style {
            background: match status {
                _ if selected => Some(Background::Color(Color::from_rgb(0.85, 0.91, 0.98))),
                button::Status::Hovered => Some(Background::Color(Color::from_rgb(0.92, 0.92, 0.92))),
                _ => None,
            },
            text_color: INK,
            border: Border { radius: 4.0.into(), color: if selected { ACCENT } else { Color::TRANSPARENT }, width: 0.0 },
            shadow: Shadow::default(),
            snap: true,
        });
        let pick: Element<'_, Message> =
            if outside { crate::widgets::tip(pick, "Outside the print area: this part will not print") } else { pick.into() };
        list = list.push(
            row![icon_button(eye, eye_tip, Some(Message::ToggleVisible(o.id))), icon_button(lock, lock_tip, Some(Message::ToggleLock(o.id))), pick]
                .spacing(2)
                .align_y(iced::Center),
        );
    }
    let has = !app.ed.selection.is_empty();
    let actions = row![
        icon_button(icons::UP, "Bring forward", has.then_some(Message::Restack(true, false))),
        icon_button(icons::DOWN, "Send backward", has.then_some(Message::Restack(false, false))),
        icon_button(icons::DUPLICATE, "Duplicate", has.then_some(Message::Duplicate)),
        icon_button(icons::DELETE, "Delete", has.then_some(Message::Delete)),
    ]
    .spacing(2);
    column![list, actions].spacing(4).into()
}
