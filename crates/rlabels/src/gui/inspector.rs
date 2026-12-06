//! The right panel: the label profile and the selected objects' properties.

use super::editor::{Align, TapeAlign};
use super::widgets::{check, heading, icon_button, icon_text_button, integer, number, select, text, text_lines, tool_button};
use super::{App, Pending, icons};
use craft::dialogs::FileDialog;
use craft::egui::Ui;
use rlabels_model::{
    BarcodeObject, Color, CutMode, Document, Fit, HAlign, LabelProfile, LengthMode, Monochrome, Object, ObjectId, ObjectKind, Orientation, QrEcc,
    ShapeStyle, Stroke, Symbology, TextObject, VAlign,
};

/// The two inks a P-touch tape prints: black (or the tape's ink) and none.
fn ink_options() -> Vec<(Color, String)> {
    vec![(Color::BLACK, "Ink".to_owned()), (Color::WHITE, "Tape colour (knock out)".to_owned())]
}

impl App {
    pub(super) fn inspector(&mut self, ui: &mut Ui) {
        heading(ui, "Label");
        self.profile_section(ui);

        let n = self.ed.selection.len();
        if n > 1 {
            heading(ui, &format!("{n} objects"));
            self.arrange_section(ui);
        } else if let Some(o) = self.ed.single().cloned() {
            heading(ui, o.type_name());
            self.geometry_section(ui, &o);
            self.kind_section(ui, &o);
        }
    }

    fn edit_profile(&mut self, key: &str, f: impl FnOnce(&mut LabelProfile)) {
        self.ed.edit_merged("Label", &format!("profile.{key}"), |d| f(&mut d.profile));
        self.view.fit = true;
    }

    fn profile_section(&mut self, ui: &mut Ui) {
        let p = self.ed.doc.profile.clone();

        // Saved setups: picking one replaces the whole profile.
        ui.horizontal(|ui| {
            let current = self.presets.iter().position(|pr| pr.profile == p);
            let mut entries: Vec<(Option<usize>, String)> = vec![(None, "None".to_owned())];
            entries.extend(self.presets.iter().enumerate().map(|(i, pr)| (Some(i), pr.name.clone())));
            if let Some(Some(i)) = select(ui, "Preset", &current, &entries) {
                let profile = self.presets[i].profile.clone();
                self.ed.edit("Apply preset", |d| d.profile = profile);
                self.view.fit = true;
            }
            if icon_button(ui, icons::SETTINGS, "Manage presets…") {
                self.open_settings();
            }
        });

        let media: Vec<(String, String)> = rlabels_profiles::builtin_media().into_iter().map(|m| (m.id.clone(), m.name.clone())).collect();
        if let Some(id) = select(ui, "Tape", &p.media.id, &media)
            && let Some(m) = rlabels_profiles::media_by_id(&id)
        {
            self.edit_profile("media", |p| p.media = m);
        }
        ui.weak(format!("Printable band {:.1} mm of {} mm ({} dots)", p.media.printable_width_mm(), p.media.width_mm, p.media.printable_dots));

        let orient = vec![
            (Orientation::Vertical, "Vertical (text across the tape)".to_owned()),
            (Orientation::Horizontal, "Horizontal (text along the tape)".to_owned()),
        ];
        if let Some(o) = select(ui, "Orientation", &p.orientation, &orient) {
            self.edit_profile("orientation", |p| p.orientation = o);
        }

        let auto = matches!(p.length, LengthMode::Auto { .. });
        let modes = vec![(true, "Grows with the content".to_owned()), (false, "Fixed".to_owned())];
        if let Some(a) = select(ui, "Length", &auto, &modes) {
            let len = self.ed.doc.length_mm();
            self.edit_profile("length.mode", |p| {
                p.length = if a { LengthMode::Auto { min_mm: 10.0 } } else { LengthMode::Fixed { length_mm: len.round() } };
            });
        }
        match p.length {
            LengthMode::Auto { min_mm } => {
                if let Some(v) = number(ui, "At least", min_mm, 1.0..=1000.0, 0.5, " mm") {
                    self.edit_profile("length", |p| p.length = LengthMode::Auto { min_mm: v });
                }
            }
            LengthMode::Fixed { length_mm } => {
                if let Some(v) = number(ui, "Length", length_mm, 4.0..=1000.0, 0.5, " mm") {
                    self.edit_profile("length", |p| p.length = LengthMode::Fixed { length_mm: v });
                }
            }
        }
        if let Some(v) = number(ui, "Leading margin", p.leading_mm, 0.0..=100.0, 0.1, " mm") {
            self.edit_profile("leading", |p| p.leading_mm = v);
        }
        if let Some(v) = number(ui, "Trailing margin", p.trailing_mm, 0.0..=100.0, 0.1, " mm") {
            self.edit_profile("trailing", |p| p.trailing_mm = v);
        }
        let cuts = vec![(CutMode::EachLabel, "Cut each label".to_owned()), (CutMode::Chain, "Chain (cut at the end)".to_owned())];
        if let Some(c) = select(ui, "Cutting", &p.cut, &cuts) {
            self.edit_profile("cut", |p| p.cut = c);
        }
    }

    /// Placement across the tape: start, middle or end of the printable band, and filling it.
    fn tape_row(&mut self, ui: &mut Ui) {
        let vertical = self.ed.doc.profile.orientation == Orientation::Vertical;
        let buttons = if vertical {
            [
                (TapeAlign::Start, icons::ALIGN_LEFT, "Left edge of the printable band"),
                (TapeAlign::Center, icons::ALIGN_HCENTER, "Centre of the tape"),
                (TapeAlign::End, icons::ALIGN_RIGHT, "Right edge of the printable band"),
            ]
        } else {
            [
                (TapeAlign::Start, icons::ALIGN_TOP, "Top edge of the printable band"),
                (TapeAlign::Center, icons::ALIGN_VCENTER, "Middle of the tape"),
                (TapeAlign::End, icons::ALIGN_BOTTOM, "Bottom edge of the printable band"),
            ]
        };
        ui.horizontal(|ui| {
            ui.label("On the tape");
            for (how, icon, tip) in buttons {
                if icon_button(ui, icon, tip) {
                    self.ed.align_on_tape(how);
                }
            }
            ui.separator();
            let (icon, tip) = if vertical {
                (icons::FILL_WIDTH, "Fill the tape width (printable band)")
            } else {
                (icons::FILL_HEIGHT, "Fill the tape height (printable band)")
            };
            if icon_button(ui, icon, tip) {
                self.ed.fill_tape_width();
            }
        });
    }

    /// A red note when the selection reaches past the print area.
    fn outside_note(&self, ui: &mut Ui) {
        let outside = self.ed.selected().filter(|o| self.ed.doc.outside_print_area(o)).count();
        if outside > 0 {
            ui.colored_label(
                craft::egui::Color32::from_rgb(200, 40, 40),
                "Outside the print area: this part will not print. Move or resize it, or use the \
                 buttons above.",
            );
        }
    }

    fn arrange_section(&mut self, ui: &mut Ui) {
        self.tape_row(ui);
        self.outside_note(ui);
        ui.label("Align");
        ui.horizontal_wrapped(|ui| {
            for (a, icon, tip) in [
                (Align::Left, icons::ALIGN_LEFT, "Align left edges"),
                (Align::HCenter, icons::ALIGN_HCENTER, "Align centres"),
                (Align::Right, icons::ALIGN_RIGHT, "Align right edges"),
                (Align::Top, icons::ALIGN_TOP, "Align top edges"),
                (Align::VCenter, icons::ALIGN_VCENTER, "Align middles"),
                (Align::Bottom, icons::ALIGN_BOTTOM, "Align bottom edges"),
            ] {
                if icon_button(ui, icon, tip) {
                    self.ed.align(a);
                }
            }
        });
        if self.ed.selection.len() > 2 {
            ui.label("Distribute");
            ui.horizontal(|ui| {
                if icon_text_button(ui, icons::DISTRIBUTE_H, "Horizontally") {
                    self.ed.distribute(true);
                }
                if icon_text_button(ui, icons::DISTRIBUTE_V, "Vertically") {
                    self.ed.distribute(false);
                }
            });
        }
        ui.horizontal(|ui| {
            if icon_text_button(ui, icons::DUPLICATE, "Duplicate") {
                self.ed.duplicate();
            }
            if icon_text_button(ui, icons::DELETE, "Delete") {
                self.ed.delete_selection();
            }
        });
    }

    /// Changes object `id`, merging a run of changes to the same `field`.
    fn edit_object(&mut self, id: ObjectId, field: &str, f: impl FnOnce(&mut Object)) {
        self.ed.edit_merged("Change property", &format!("{}.{field}", id.0), |d: &mut Document| {
            if let Some(o) = d.object_mut(id) {
                f(o);
            }
        });
    }

    fn geometry_section(&mut self, ui: &mut Ui, o: &Object) {
        let id = o.id;
        let name = o.name.clone().unwrap_or_default();
        if let Some(v) = text(ui, "Name", &name) {
            self.edit_object(id, "name", |o| o.name = (!v.trim().is_empty()).then_some(v));
        }
        self.tape_row(ui);
        self.outside_note(ui);
        let line = matches!(o.kind, ObjectKind::Line(_));
        let r = -1000.0..=1000.0;
        if let Some(v) = number(ui, "X", o.x, r.clone(), 0.1, " mm") {
            self.edit_object(id, "x", |o| o.x = v);
        }
        if let Some(v) = number(ui, "Y", o.y, r.clone(), 0.1, " mm") {
            self.edit_object(id, "y", |o| o.y = v);
        }
        let size = if line { r.clone() } else { 0.1..=1000.0 };
        if let Some(v) = number(ui, if line { "Δ X" } else { "Width" }, o.w, size.clone(), 0.1, " mm") {
            self.edit_object(id, "w", |o| o.w = v);
        }
        if let Some(v) = number(ui, if line { "Δ Y" } else { "Height" }, o.h, size, 0.1, " mm") {
            self.edit_object(id, "h", |o| o.h = v);
        }
        if !line && let Some(v) = number(ui, "Rotation", o.rotation, -360.0..=360.0, 1.0, "°") {
            self.edit_object(id, "rotation", |o| o.rotation = v);
        }
        ui.horizontal(|ui| {
            if let Some(v) = check(ui, "Locked", o.locked) {
                self.edit_object(id, "locked", |o| o.locked = v);
            }
            if let Some(v) = check(ui, "Visible", o.visible) {
                self.edit_object(id, "visible", |o| o.visible = v);
            }
        });
    }

    fn kind_section(&mut self, ui: &mut Ui, o: &Object) {
        let id = o.id;
        match &o.kind {
            ObjectKind::Text(t) => self.text_section(ui, id, t),
            ObjectKind::Box(s) => self.shape_section(ui, id, s, true),
            ObjectKind::Ellipse(s) => self.shape_section(ui, id, s, false),
            ObjectKind::Line(l) => {
                if let Some(v) = number(ui, "Line width", l.stroke.width_mm, 0.05..=20.0, 0.02, " mm") {
                    self.edit_object(id, "stroke", |o| {
                        if let ObjectKind::Line(l) = &mut o.kind {
                            l.stroke.width_mm = v;
                        }
                    });
                }
                if let Some(c) = select(ui, "Colour", &l.stroke.color, &ink_options()) {
                    self.edit_object(id, "color", |o| {
                        if let ObjectKind::Line(l) = &mut o.kind {
                            l.stroke.color = c;
                        }
                    });
                }
            }
            ObjectKind::Image(img) => {
                ui.weak(format!("File: {}", img.asset));
                let fits =
                    vec![(Fit::Contain, "Fit inside".to_owned()), (Fit::Cover, "Fill and crop".to_owned()), (Fit::Stretch, "Stretch".to_owned())];
                if let Some(f) = select(ui, "Fit", &img.fit, &fits) {
                    self.edit_image(id, |i| i.fit = f);
                }
                let dither = matches!(img.monochrome, Monochrome::Dither);
                let modes = vec![(true, "Dither (photos)".to_owned()), (false, "Threshold (logos, line art)".to_owned())];
                if let Some(d) = select(ui, "Black and white", &dither, &modes) {
                    self.edit_image(id, |i| i.monochrome = if d { Monochrome::Dither } else { Monochrome::Threshold { level: 128 } });
                }
                if let Monochrome::Threshold { level } = img.monochrome
                    && let Some(v) = integer(ui, "Threshold", f64::from(level), 1.0..=255.0, 1.0, "")
                {
                    self.edit_image(id, |i| i.monochrome = Monochrome::Threshold { level: v as u8 });
                }
                if icon_text_button(ui, icons::IMAGE, "Replace image…") {
                    self.dialogs.ask(
                        FileDialog::open().title("Replace image").filter("Images", &["png", "jpg", "jpeg", "bmp", "gif", "webp", "svg"]),
                        Pending::ReplaceImage(id),
                    );
                }
            }
            ObjectKind::Barcode(b) => self.barcode_section(ui, id, b),
        }
    }

    fn edit_image(&mut self, id: ObjectId, f: impl FnOnce(&mut rlabels_model::ImageObject)) {
        self.edit_object(id, "image", |o| {
            if let ObjectKind::Image(i) = &mut o.kind {
                f(i);
            }
        });
    }

    fn edit_text(&mut self, id: ObjectId, field: &str, f: impl FnOnce(&mut TextObject)) {
        self.edit_object(id, field, |o| {
            if let ObjectKind::Text(t) = &mut o.kind {
                f(t);
            }
        });
    }

    fn text_section(&mut self, ui: &mut Ui, id: ObjectId, t: &TextObject) {
        if let Some(v) = text_lines(ui, "Text", &t.text, 3) {
            self.edit_text(id, "text", |t| t.text = v);
        }
        self.element_variables(ui, id, &t.text);
        heading(ui, "Font");
        let mut fonts: Vec<(String, String)> = vec![(String::new(), "Default sans-serif".to_owned())];
        fonts.extend(self.fonts.iter().map(|f| (f.clone(), f.clone())));
        if !t.font.family.is_empty() && !self.fonts.contains(&t.font.family) {
            fonts.push((t.font.family.clone(), format!("{} (missing)", t.font.family)));
        }
        if let Some(f) = select(ui, "Font", &t.font.family, &fonts) {
            self.edit_text(id, "family", |t| t.font.family = f);
        }
        if let Some(v) = number(ui, "Size", t.font.size_pt, 2.0..=200.0, 0.2, " pt") {
            self.edit_text(id, "size", |t| t.font.size_pt = v);
        }
        ui.horizontal(|ui| {
            if let Some(v) = check(ui, "Bold", t.font.bold) {
                self.edit_text(id, "bold", |t| t.font.bold = v);
            }
            if let Some(v) = check(ui, "Italic", t.font.italic) {
                self.edit_text(id, "italic", |t| t.font.italic = v);
            }
            if let Some(v) = check(ui, "Underline", t.font.underline) {
                self.edit_text(id, "underline", |t| t.font.underline = v);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Text in the frame");
            for (v, icon, tip) in [
                (HAlign::Left, icons::TEXT_LEFT, "Align text left"),
                (HAlign::Center, icons::TEXT_CENTER, "Centre text"),
                (HAlign::Right, icons::TEXT_RIGHT, "Align text right"),
            ] {
                if tool_button(ui, icon, tip, t.align == v) {
                    self.edit_text(id, "align", |t| t.align = v);
                }
            }
            ui.separator();
            for (v, icon, tip) in [
                (VAlign::Top, icons::TEXT_TOP, "Text at the top"),
                (VAlign::Middle, icons::TEXT_MIDDLE, "Text in the middle"),
                (VAlign::Bottom, icons::TEXT_BOTTOM, "Text at the bottom"),
            ] {
                if tool_button(ui, icon, tip, t.valign == v) {
                    self.edit_text(id, "valign", |t| t.valign = v);
                }
            }
        });
        if let Some(v) = number(ui, "Line spacing", t.line_spacing, 0.5..=3.0, 0.01, "×") {
            self.edit_text(id, "spacing", |t| t.line_spacing = v);
        }
        if let Some(v) = check(ui, "Wrap at the frame", t.wrap) {
            self.edit_text(id, "wrap", |t| t.wrap = v);
        }
        if let Some(v) = check(ui, "Shrink to fit", t.auto_shrink) {
            self.edit_text(id, "shrink", |t| t.auto_shrink = v);
        }
        if let Some(c) = select(ui, "Colour", &t.color, &ink_options()) {
            self.edit_text(id, "color", |t| t.color = c);
        }
    }

    fn shape_section(&mut self, ui: &mut Ui, id: ObjectId, s: &ShapeStyle, rect: bool) {
        let edit = |app: &mut App, field: &str, f: &dyn Fn(&mut ShapeStyle)| {
            app.edit_object(id, field, |o| {
                if let ObjectKind::Box(s) | ObjectKind::Ellipse(s) = &mut o.kind {
                    f(s);
                }
            });
        };
        if let Some(v) = check(ui, "Outline", s.stroke.is_some()) {
            edit(self, "stroke", &|s| s.stroke = v.then(Stroke::default));
        }
        if let Some(st) = s.stroke
            && let Some(v) = number(ui, "Outline width", st.width_mm, 0.05..=20.0, 0.02, " mm")
        {
            edit(self, "stroke.width", &|s| {
                if let Some(st) = &mut s.stroke {
                    st.width_mm = v;
                }
            });
        }
        if let Some(v) = check(ui, "Filled", s.fill.is_some()) {
            edit(self, "fill", &|s| s.fill = v.then_some(Color::BLACK));
        }
        if let Some(fill) = s.fill
            && let Some(c) = select(ui, "Fill colour", &fill, &ink_options())
        {
            edit(self, "fill.color", &|s| s.fill = Some(c));
        }
        if rect && let Some(v) = number(ui, "Corner radius", s.corner_radius_mm, 0.0..=100.0, 0.05, " mm") {
            edit(self, "radius", &|s| s.corner_radius_mm = v);
        }
    }

    fn barcode_section(&mut self, ui: &mut Ui, id: ObjectId, b: &BarcodeObject) {
        let edit = |app: &mut App, field: &str, f: &dyn Fn(&mut BarcodeObject)| {
            app.edit_object(id, field, |o| {
                if let ObjectKind::Barcode(b) = &mut o.kind {
                    f(b);
                }
            });
        };
        let syms: Vec<(Symbology, String)> = Symbology::ALL.iter().map(|s| (*s, s.name().to_owned())).collect();
        if let Some(v) = select(ui, "Type", &b.symbology, &syms) {
            edit(self, "symbology", &|b| {
                b.symbology = v;
                b.show_text = !v.is_2d();
            });
        }
        if let Some(v) = text_lines(ui, "Data", &b.data, 2) {
            edit(self, "data", &|b| b.data = v.clone());
        }
        self.element_variables(ui, id, &b.data);
        ui.add_space(4.0);
        if b.symbology == Symbology::Qr {
            let ecc = vec![
                (QrEcc::L, "L (7%)".to_owned()),
                (QrEcc::M, "M (15%)".to_owned()),
                (QrEcc::Q, "Q (25%)".to_owned()),
                (QrEcc::H, "H (30%)".to_owned()),
            ];
            if let Some(v) = select(ui, "Error correction", &b.qr_ecc, &ecc) {
                edit(self, "ecc", &|b| b.qr_ecc = v);
            }
        }
        if !b.symbology.is_2d()
            && let Some(v) = check(ui, "Show text", b.show_text)
        {
            edit(self, "text", &|b| b.show_text = v);
        }
        ui.weak("The frame includes the blank margin (quiet zone) scanners need around the code.");
        if let Some(w) = self.render_warnings.iter().find(|w| w.contains(&format!("#{}", id.0))) {
            ui.colored_label(craft::egui::Color32::from_rgb(200, 60, 40), w);
        }
    }
}
