//! The left panel: the tool palette, the object list and the printer.

use super::editor::Tool;
use super::widgets::{heading, icon_button, tool_button};
use super::{App, icons};
use craft::behavior::IconId;
use craft::egui::Ui;

fn tool_icon(t: Tool) -> IconId {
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

impl App {
    pub(super) fn left_panel(&mut self, ui: &mut Ui) {
        heading(ui, "Tools");
        ui.horizontal_wrapped(|ui| {
            for t in Tool::ALL {
                let tip = match t {
                    Tool::Select => "Select and move".to_owned(),
                    Tool::Barcode => "Barcode or 2D code".to_owned(),
                    Tool::Image => "Image…".to_owned(),
                    _ => t.name().to_owned(),
                };
                if tool_button(ui, tool_icon(t), &tip, self.ed.tool == t) {
                    if t == Tool::Image {
                        self.ask_image((2.0, self.ed.doc.profile.media.edge_margin_mm()));
                    } else {
                        self.ed.tool = t;
                    }
                }
            }
        });

        heading(ui, "Objects");
        self.object_list(ui);

        heading(ui, "Printer");
        self.printer_panel(ui);
    }

    fn object_list(&mut self, ui: &mut Ui) {
        if self.ed.doc.objects.is_empty() {
            ui.weak("Pick a tool and click or drag on the label.");
            return;
        }
        let mut toggle_lock = None;
        let mut toggle_visible = None;
        let mut pick = None;
        // Topmost first, as in a layer list.
        let rows: Vec<_> =
            self.ed.doc.objects.iter().rev().map(|o| (o.id, o.visible, o.locked, o.display_name(), self.ed.doc.outside_print_area(o))).collect();
        for (id, visible, locked, name, outside) in rows {
            ui.push_id(id.0, |ui| {
                ui.horizontal(|ui| {
                    let (icon, tip) = if visible { (icons::SHOWN, "Hide") } else { (icons::HIDDEN, "Show") };
                    if icon_button(ui, icon, tip) {
                        toggle_visible = Some(id);
                    }
                    let (icon, tip) = if locked { (icons::LOCKED, "Unlock") } else { (icons::UNLOCKED, "Lock") };
                    if icon_button(ui, icon, tip) {
                        toggle_lock = Some(id);
                    }
                    let selected = self.ed.selection.contains(&id);
                    let name =
                        if outside { craft::egui::RichText::new(name).color(super::canvas::OUTSIDE) } else { craft::egui::RichText::new(name) };
                    let resp = ui.selectable_label(selected, name);
                    let resp = if outside { resp.on_hover_text("Outside the print area: this part will not print") } else { resp };
                    if resp.clicked() {
                        pick = Some(id);
                    }
                });
            });
        }
        if let Some(id) = pick {
            let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            if add {
                if let Some(i) = self.ed.selection.iter().position(|s| *s == id) {
                    self.ed.selection.remove(i);
                } else {
                    self.ed.selection.push(id);
                }
            } else {
                self.ed.selection = vec![id];
            }
        }
        if let Some(id) = toggle_lock {
            self.ed.edit("Lock", |d| {
                if let Some(o) = d.object_mut(id) {
                    o.locked = !o.locked;
                }
            });
        }
        if let Some(id) = toggle_visible {
            self.ed.edit("Show or hide", |d| {
                if let Some(o) = d.object_mut(id) {
                    o.visible = !o.visible;
                }
            });
        }
        let has = !self.ed.selection.is_empty();
        ui.add_enabled_ui(has, |ui| {
            ui.horizontal(|ui| {
                if icon_button(ui, icons::UP, "Bring forward") {
                    self.ed.restack(true, false);
                }
                if icon_button(ui, icons::DOWN, "Send backward") {
                    self.ed.restack(false, false);
                }
                if icon_button(ui, icons::DUPLICATE, "Duplicate") {
                    self.ed.duplicate();
                }
                if icon_button(ui, icons::DELETE, "Delete") {
                    self.ed.delete_selection();
                }
            });
        });
    }
}
