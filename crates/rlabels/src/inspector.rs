//! The right panel: the label setup, then the selected element's settings.

use crate::settings::SettingsMsg;
use crate::widgets::{ERROR, field, heading, icon_button, icon_text_button, number, select, text_button, tool_button, weak};
use crate::{App, Message, Num, ObjEdit, ProfileEdit, icons, variables};
use iced::widget::{Column, checkbox, column, container, row, rule, text, text_editor, text_input};
use iced::{Element, Length};
use rlabels_editor::{Align, Anchor};
use rlabels_model::{
    BarcodeObject, CutMode, Fit, HAlign, ImageObject, LengthMode, Monochrome, Object, ObjectKind, Orientation, ShapeStyle, Stroke, Symbology,
    TextObject, VAlign,
};

pub fn view(app: &App) -> Element<'_, Message> {
    let mut col = column![heading("Label"), profile(app)].spacing(6);
    let n = app.ed.selection.len();
    if n > 1 {
        col = col.push(heading(&format!("{n} objects")));
        col = col.push(arrange(app));
    } else if let Some(o) = app.ed.single() {
        col = col.push(heading(o.type_name()));
        col = col.push(geometry(app, o));
        col = col.push(kind(app, o));
    }
    col.width(Length::Fill).into()
}

fn num<'a>(app: &'a App, label: &str, key: Num, value: f64, unit: &str) -> Element<'a, Message> {
    number(label, value, app.drafts.get(&key), unit, key)
}

fn check<'a>(label: &str, on: bool, f: fn(bool) -> ObjEdit) -> Element<'a, Message> {
    checkbox(on).label(label.to_owned()).text_size(13).size(16).on_toggle(move |v| Message::Object(f(v))).into()
}

fn profile(app: &App) -> Element<'_, Message> {
    let p = &app.ed.doc.profile;
    let mut presets: Vec<(Option<usize>, String)> = vec![(None, "None".to_owned())];
    presets.extend(app.presets.iter().enumerate().map(|(i, pr)| (Some(i), pr.name.clone())));
    let current = app.presets.iter().position(|pr| &pr.profile == p);
    let preset = row![
        container(field(
            "Preset",
            select(presets, &current, |i| i.map_or(Message::Profile(ProfileEdit::Preset(usize::MAX)), |i| Message::Profile(ProfileEdit::Preset(i))))
        ))
        .width(Length::Fill),
        icon_button(icons::SETTINGS, "Manage presets…", Some(Message::Settings(SettingsMsg::Open))),
    ]
    .spacing(4)
    .align_y(iced::Center);
    let mut models: Vec<(String, String)> = rlabels_profiles::printer_models().into_iter().map(|m| (m.name.clone(), m.name)).collect();
    if !models.iter().any(|(n, _)| n == &p.printer) {
        models.push((p.printer.clone(), format!("{} (unknown)", p.printer)));
    }
    let media: Vec<(String, String)> = rlabels_profiles::media_for(&p.printer).into_iter().map(|m| (m.id.clone(), m.name.clone())).collect();
    let orient = vec![
        (Orientation::Vertical, "Vertical (text across the tape)".to_owned()),
        (Orientation::Horizontal, "Horizontal (text along the tape)".to_owned()),
    ];
    let auto = matches!(p.length, LengthMode::Auto { .. });
    let modes = vec![(true, "Grows with the content".to_owned()), (false, "Fixed".to_owned())];
    let length = match p.length {
        LengthMode::Auto { min_mm } => num(app, "At least", Num::MinLength, min_mm, "mm"),
        LengthMode::Fixed { length_mm } => num(app, "Length", Num::FixedLength, length_mm, "mm"),
    };
    let cuts = vec![(CutMode::EachLabel, "Cut each label".to_owned()), (CutMode::Chain, "Chain (cut at the end)".to_owned())];
    column![
        preset,
        field("Printer model", select(models, &p.printer, |m| Message::Profile(ProfileEdit::Model(m)))),
        field("Tape", select(media, &p.media.id, |id| Message::Profile(ProfileEdit::Tape(id)))),
        weak(format!("Printable band {:.1} mm of {} mm ({} dots)", p.media.printable_width_mm(), p.media.width_mm, p.media.printable_dots)),
        field("Orientation", select(orient, &p.orientation, |o| Message::Profile(ProfileEdit::Orientation(o)))),
        field("Length", select(modes, &auto, |a| Message::Profile(ProfileEdit::Grows(a)))),
        length,
        num(app, "Leading margin", Num::Leading, p.leading_mm, "mm"),
        num(app, "Trailing margin", Num::Trailing, p.trailing_mm, "mm"),
        field("Cutting", select(cuts, &p.cut, |c| Message::Profile(ProfileEdit::Cut(c)))),
    ]
    .spacing(6)
    .into()
}

/// Where the selection sits in the print area: one axis (left, centre, right, top, middle,
/// bottom), a corner or the centre; and "fill the tape".
fn tape_row(app: &App) -> Element<'_, Message> {
    use Anchor::{Center, End, Start};
    let vertical = app.ed.doc.profile.orientation == Orientation::Vertical;
    let place = |(x, y): (Option<Anchor>, Option<Anchor>), icon, tip| icon_button(icon, tip, Some(Message::Place(x, y)));
    let mut axes = row![text("Position").size(13)].spacing(2).align_y(iced::Center);
    for (at, icon, tip) in [
        ((Some(Start), None), icons::ALIGN_LEFT, "Left of the print area"),
        ((Some(Center), None), icons::ALIGN_HCENTER, "Centre horizontally"),
        ((Some(End), None), icons::ALIGN_RIGHT, "Right of the print area"),
        ((None, Some(Start)), icons::ALIGN_TOP, "Top of the print area"),
        ((None, Some(Center)), icons::ALIGN_VCENTER, "Centre vertically"),
        ((None, Some(End)), icons::ALIGN_BOTTOM, "Bottom of the print area"),
    ] {
        axes = axes.push(place(at, icon, tip));
    }
    let mut corners = row![].spacing(2).align_y(iced::Center);
    for (at, icon, tip) in [
        ((Some(Start), Some(Start)), icons::PLACE_TOP_LEFT, "Top left corner of the print area"),
        ((Some(End), Some(Start)), icons::PLACE_TOP_RIGHT, "Top right corner of the print area"),
        ((Some(Start), Some(End)), icons::PLACE_BOTTOM_LEFT, "Bottom left corner of the print area"),
        ((Some(End), Some(End)), icons::PLACE_BOTTOM_RIGHT, "Bottom right corner of the print area"),
        ((Some(Center), Some(Center)), icons::PLACE_CENTER, "Centre of the print area"),
    ] {
        corners = corners.push(place(at, icon, tip));
    }
    let (icon, tip) = if vertical {
        (icons::FILL_WIDTH, "Fill the tape width (printable band)")
    } else {
        (icons::FILL_HEIGHT, "Fill the tape height (printable band)")
    };
    corners = corners.push(container(rule::vertical(1)).height(18).padding([0, 4])).push(icon_button(icon, tip, Some(Message::FillTape)));
    column![axes, corners].spacing(2).into()
}

fn outside_note(app: &App) -> Option<Element<'_, Message>> {
    let outside = app.ed.selected().filter(|o| app.ed.doc.outside_print_area(o)).count();
    (outside > 0)
        .then(|| text("Outside the print area: this part will not print. Move or resize it, or use the buttons above.").size(13).color(ERROR).into())
}

fn arrange(app: &App) -> Element<'_, Message> {
    let mut col = column![tape_row(app)].spacing(6);
    if let Some(n) = outside_note(app) {
        col = col.push(n);
    }
    let mut align = row![].spacing(2);
    for (a, icon, tip) in [
        (Align::Left, icons::ALIGN_LEFT, "Align left edges"),
        (Align::HCenter, icons::ALIGN_HCENTER, "Align centres"),
        (Align::Right, icons::ALIGN_RIGHT, "Align right edges"),
        (Align::Top, icons::ALIGN_TOP, "Align top edges"),
        (Align::VCenter, icons::ALIGN_VCENTER, "Align middles"),
        (Align::Bottom, icons::ALIGN_BOTTOM, "Align bottom edges"),
    ] {
        align = align.push(icon_button(icon, tip, Some(Message::Align(a))));
    }
    col = col.push(text("Align").size(13)).push(align);
    if app.ed.selection.len() > 2 {
        col = col.push(
            row![
                text_button("Distribute horizontally", Some(Message::Distribute(true))),
                text_button("Vertically", Some(Message::Distribute(false)))
            ]
            .spacing(6),
        );
    }
    col.push(row![text_button("Duplicate", Some(Message::Duplicate)), text_button("Delete", Some(Message::Delete))].spacing(6)).into()
}

fn geometry<'a>(app: &'a App, o: &'a Object) -> Element<'a, Message> {
    let line = matches!(o.kind, ObjectKind::Line(_));
    let name = text_input("", o.name.as_deref().unwrap_or("")).on_input(|s| Message::Object(ObjEdit::Name(s))).size(13).padding([3, 8]);
    let mut col = column![field("Name", name), tape_row(app)].spacing(6);
    if let Some(n) = outside_note(app) {
        col = col.push(n);
    }
    col = col
        .push(num(app, "X", Num::X, o.x, "mm"))
        .push(num(app, "Y", Num::Y, o.y, "mm"))
        .push(num(app, if line { "Δ X" } else { "Width" }, Num::W, o.w, "mm"))
        .push(num(app, if line { "Δ Y" } else { "Height" }, Num::H, o.h, "mm"));
    if !line {
        col = col.push(num(app, "Rotation", Num::Rotation, o.rotation, "°"));
    }
    col.push(row![check("Locked", o.locked, ObjEdit::Locked), check("Visible", o.visible, ObjEdit::Visible)].spacing(16)).into()
}

fn kind<'a>(app: &'a App, o: &'a Object) -> Element<'a, Message> {
    match &o.kind {
        ObjectKind::Text(t) => text_section(app, t),
        ObjectKind::Barcode(b) => code_section(app, b),
        ObjectKind::Box(s) => shape_section(app, s, true),
        ObjectKind::Ellipse(s) => shape_section(app, s, false),
        ObjectKind::Line(l) => num(app, "Line width", Num::LineWidth, l.stroke.width_mm, "mm"),
        ObjectKind::Image(i) => image_section(app, i),
    }
}

fn text_section<'a>(app: &'a App, t: &'a TextObject) -> Element<'a, Message> {
    let editor = text_editor(&app.text).on_action(Message::TextAction).size(13).height(70);
    let mut fonts: Vec<(String, String)> = vec![(String::new(), "Default sans-serif".to_owned())];
    fonts.extend(app.fonts.iter().map(|f| (f.clone(), f.clone())));
    if !t.font.family.is_empty() && !app.fonts.contains(&t.font.family) {
        fonts.push((t.font.family.clone(), format!("{} (missing)", t.font.family)));
    }
    let mut halign = row![text("Text in the frame").size(13)].spacing(2).align_y(iced::Center);
    for (v, icon, tip) in [
        (HAlign::Left, icons::TEXT_LEFT, "Align text left"),
        (HAlign::Center, icons::TEXT_CENTER, "Centre text"),
        (HAlign::Right, icons::TEXT_RIGHT, "Align text right"),
    ] {
        halign = halign.push(tool_button(icon, tip, t.align == v, Message::Object(ObjEdit::HAlign(v))));
    }
    halign = halign.push(container(rule::vertical(1)).height(18).padding([0, 4]));
    for (v, icon, tip) in [
        (VAlign::Top, icons::TEXT_TOP, "Text at the top"),
        (VAlign::Middle, icons::TEXT_MIDDLE, "Text in the middle"),
        (VAlign::Bottom, icons::TEXT_BOTTOM, "Text at the bottom"),
    ] {
        halign = halign.push(tool_button(icon, tip, t.valign == v, Message::Object(ObjEdit::VAlign(v))));
    }
    column![
        text("Text").size(13),
        editor,
        variables::section(app, &t.text),
        heading("Font"),
        field("Font", select(fonts, &t.font.family, |f| Message::Object(ObjEdit::Family(f)))),
        num(app, "Size", Num::FontSize, t.font.size_pt, "pt"),
        row![
            check("Bold", t.font.bold, ObjEdit::Bold),
            check("Italic", t.font.italic, ObjEdit::Italic),
            check("Underline", t.font.underline, ObjEdit::Underline)
        ]
        .spacing(12),
        halign,
        num(app, "Line spacing", Num::LineSpacing, t.line_spacing, "×"),
        check("Wrap at the frame", t.wrap, ObjEdit::Wrap),
        check("Shrink to fit", t.auto_shrink, ObjEdit::Shrink),
    ]
    .spacing(6)
    .into()
}

fn code_section<'a>(app: &'a App, b: &'a BarcodeObject) -> Element<'a, Message> {
    let kinds: Vec<(Symbology, String)> = Symbology::ALL.iter().map(|s| (*s, s.name().to_owned())).collect();
    let data = text_input("", &b.data).on_input(|s| Message::Object(ObjEdit::Data(s))).size(13).padding([3, 8]);
    let mut col: Column<'_, Message> =
        column![field("Type", select(kinds, &b.symbology, |s| Message::Object(ObjEdit::Symbology(s)))), field("Content", data)].spacing(6);
    if !b.symbology.is_2d() {
        col = col.push(check("Show the text", b.show_text, ObjEdit::ShowText));
    }
    col.push(weak("The quiet zone around the code is always kept.")).push(variables::section(app, &b.data)).into()
}

fn image_section<'a>(app: &'a App, i: &'a ImageObject) -> Element<'a, Message> {
    let fits = vec![(Fit::Contain, "Fit inside".to_owned()), (Fit::Cover, "Fill and crop".to_owned()), (Fit::Stretch, "Stretch".to_owned())];
    let dither = matches!(i.monochrome, Monochrome::Dither);
    let modes = vec![(true, "Dither (photos)".to_owned()), (false, "Threshold (logos, line art)".to_owned())];
    let mut col = column![
        weak(format!("File: {}", i.asset)),
        field("Fit", select(fits, &i.fit, |f| Message::Object(ObjEdit::Fit(f)))),
        field("Black and white", select(modes, &dither, |d| Message::Object(ObjEdit::Dither(d)))),
    ]
    .spacing(6);
    if let Monochrome::Threshold { level } = i.monochrome {
        col = col.push(num(app, "Threshold", Num::Threshold, f64::from(level), ""));
    }
    col.push(icon_text_button(icons::IMAGE, "Replace image…", Some(Message::ReplaceImage))).into()
}

fn shape_section<'a>(app: &'a App, s: &'a ShapeStyle, rect: bool) -> Element<'a, Message> {
    let mut col = column![check("Outline", s.stroke.is_some(), ObjEdit::Outline)].spacing(6);
    if let Some(st) = s.stroke {
        col = col.push(num(app, "Outline width", Num::OutlineWidth, st.width_mm, "mm"));
    }
    col = col.push(check("Filled", s.fill.is_some(), ObjEdit::Filled));
    if rect {
        col = col.push(num(app, "Corner radius", Num::Radius, s.corner_radius_mm, "mm"));
    }
    col.into()
}

// --- Edits -----------------------------------------------------------------------------------

impl App {
    fn edit_selected(&mut self, field: &str, f: impl FnOnce(&mut Object)) {
        let Some(id) = self.ed.single().map(|o| o.id) else { return };
        self.ed.edit_merged("Change property", &format!("{}.{field}", id.0), |d| {
            if let Some(o) = d.object_mut(id) {
                f(o);
            }
        });
    }

    fn edit_text(&mut self, field: &str, f: impl FnOnce(&mut TextObject)) {
        self.edit_selected(field, |o| {
            if let ObjectKind::Text(t) = &mut o.kind {
                f(t);
            }
        });
    }

    fn edit_shape(&mut self, field: &str, f: impl FnOnce(&mut ShapeStyle)) {
        self.edit_selected(field, |o| {
            if let ObjectKind::Box(s) | ObjectKind::Ellipse(s) = &mut o.kind {
                f(s);
            }
        });
    }

    fn edit_code(&mut self, field: &str, f: impl FnOnce(&mut BarcodeObject)) {
        self.edit_selected(field, |o| {
            if let ObjectKind::Barcode(b) = &mut o.kind {
                f(b);
            }
        });
    }

    fn edit_image(&mut self, field: &str, f: impl FnOnce(&mut ImageObject)) {
        self.edit_selected(field, |o| {
            if let ObjectKind::Image(i) = &mut o.kind {
                f(i);
            }
        });
    }

    fn edit_profile(&mut self, key: &str, f: impl FnOnce(&mut rlabels_model::LabelProfile)) {
        self.ed.edit_merged("Label", &format!("profile.{key}"), |d| f(&mut d.profile));
        self.view.fit = true;
    }

    pub fn number(&mut self, field: Num, value: String) {
        let parsed = value.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite());
        self.drafts.insert(field, value);
        if let Some(v) = parsed {
            self.set_number(field, v);
        }
    }

    /// Changes `field` by `steps` of its step, scaled by the held modifiers, and snaps the result
    /// to that step.
    pub fn step_number(&mut self, field: Num, steps: f64) {
        let Some(current) = self.number_value(field) else { return };
        let step = field.step(self.modifiers);
        let v = ((current + steps * step) / step).round() * step;
        self.drafts.remove(&field);
        self.set_number(field, v);
    }

    /// The value a number field shows.
    fn number_value(&self, field: Num) -> Option<f64> {
        let p = &self.ed.doc.profile;
        let o = self.ed.single();
        let text = o.and_then(|o| if let ObjectKind::Text(t) = &o.kind { Some(t) } else { None });
        let shape = o.and_then(|o| if let ObjectKind::Box(s) | ObjectKind::Ellipse(s) = &o.kind { Some(s) } else { None });
        Some(match field {
            Num::X => o?.x,
            Num::Y => o?.y,
            Num::W => o?.w,
            Num::H => o?.h,
            Num::Rotation => o?.rotation,
            Num::FontSize => text?.font.size_pt,
            Num::LineSpacing => text?.line_spacing,
            Num::MinLength => match p.length {
                LengthMode::Auto { min_mm } => min_mm,
                LengthMode::Fixed { .. } => return None,
            },
            Num::FixedLength => match p.length {
                LengthMode::Fixed { length_mm } => length_mm,
                LengthMode::Auto { .. } => return None,
            },
            Num::Leading => p.leading_mm,
            Num::Trailing => p.trailing_mm,
            Num::LineWidth => match &o?.kind {
                ObjectKind::Line(l) => l.stroke.width_mm,
                _ => return None,
            },
            Num::OutlineWidth => shape?.stroke?.width_mm,
            Num::Radius => shape?.corner_radius_mm,
            Num::Threshold => match &o?.kind {
                ObjectKind::Image(ImageObject { monochrome: Monochrome::Threshold { level }, .. }) => f64::from(*level),
                _ => return None,
            },
            Num::Copies => f64::from(self.printer.dialog.as_ref()?.copies),
        })
    }

    fn set_number(&mut self, field: Num, v: f64) {
        match field {
            Num::X => self.edit_selected("x", |o| o.x = v),
            Num::Y => self.edit_selected("y", |o| o.y = v),
            Num::W => self.edit_selected("w", |o| o.w = if matches!(o.kind, ObjectKind::Line(_)) { v } else { v.max(0.1) }),
            Num::H => self.edit_selected("h", |o| o.h = if matches!(o.kind, ObjectKind::Line(_)) { v } else { v.max(0.1) }),
            Num::Rotation => self.edit_selected("rotation", |o| o.rotation = v.clamp(-360.0, 360.0)),
            Num::FontSize => self.edit_text("size", |t| t.font.size_pt = v.clamp(2.0, 200.0)),
            Num::LineSpacing => self.edit_text("spacing", |t| t.line_spacing = v.clamp(0.5, 3.0)),
            Num::MinLength => self.edit_profile("length", |p| p.length = LengthMode::Auto { min_mm: v.clamp(1.0, 1000.0) }),
            Num::FixedLength => self.edit_profile("length", |p| p.length = LengthMode::Fixed { length_mm: v.clamp(4.0, 1000.0) }),
            Num::Leading => self.edit_profile("leading", |p| p.leading_mm = v.clamp(0.0, 100.0)),
            Num::Trailing => self.edit_profile("trailing", |p| p.trailing_mm = v.clamp(0.0, 100.0)),
            Num::LineWidth => self.edit_selected("stroke", |o| {
                if let ObjectKind::Line(l) = &mut o.kind {
                    l.stroke.width_mm = v.clamp(0.05, 20.0);
                }
            }),
            Num::OutlineWidth => self.edit_shape("stroke.width", |s| {
                if let Some(st) = &mut s.stroke {
                    st.width_mm = v.clamp(0.05, 20.0);
                }
            }),
            Num::Radius => self.edit_shape("radius", |s| s.corner_radius_mm = v.clamp(0.0, 100.0)),
            Num::Threshold => self.edit_selected("threshold", |o| {
                if let ObjectKind::Image(i) = &mut o.kind {
                    i.monochrome = Monochrome::Threshold { level: v.clamp(1.0, 255.0) as u8 };
                }
            }),
            Num::Copies => {
                if let Some(d) = &mut self.printer.dialog {
                    d.copies = v.clamp(1.0, 999.0) as u32;
                }
            }
        }
    }

    pub fn profile(&mut self, e: ProfileEdit) {
        match e {
            ProfileEdit::Preset(i) => {
                if let Some(p) = self.presets.get(i).map(|p| p.profile.clone()) {
                    self.ed.edit("Apply preset", |d| d.profile = p);
                    self.view.fit = true;
                }
            }
            ProfileEdit::Model(name) => {
                if let Some(profile) = rlabels_profiles::retarget(&self.ed.doc.profile, &name) {
                    self.ed.edit("Printer model", |d| d.profile = profile);
                    self.view.fit = true;
                }
            }
            ProfileEdit::Tape(id) => {
                if let Some(m) = rlabels_profiles::media_by_id(&self.ed.doc.profile.printer, &id) {
                    self.edit_profile("media", |p| p.media = m);
                }
            }
            ProfileEdit::Orientation(o) => self.edit_profile("orientation", |p| p.orientation = o),
            ProfileEdit::Grows(a) => {
                let len = self.ed.doc.length_mm();
                self.edit_profile("length.mode", |p| {
                    p.length = if a { LengthMode::Auto { min_mm: 10.0 } } else { LengthMode::Fixed { length_mm: len.round() } }
                });
            }
            ProfileEdit::Cut(c) => self.edit_profile("cut", |p| p.cut = c),
        }
    }

    pub fn object(&mut self, e: ObjEdit) {
        match e {
            ObjEdit::Name(v) => self.edit_selected("name", |o| o.name = (!v.trim().is_empty()).then_some(v)),
            ObjEdit::Locked(v) => self.edit_selected("locked", |o| o.locked = v),
            ObjEdit::Visible(v) => self.edit_selected("visible", |o| o.visible = v),
            ObjEdit::Family(f) => self.edit_text("family", |t| t.font.family = f),
            ObjEdit::Bold(v) => self.edit_text("bold", |t| t.font.bold = v),
            ObjEdit::Italic(v) => self.edit_text("italic", |t| t.font.italic = v),
            ObjEdit::Underline(v) => self.edit_text("underline", |t| t.font.underline = v),
            ObjEdit::HAlign(v) => self.edit_text("align", |t| t.align = v),
            ObjEdit::VAlign(v) => self.edit_text("valign", |t| t.valign = v),
            ObjEdit::Wrap(v) => self.edit_text("wrap", |t| t.wrap = v),
            ObjEdit::Shrink(v) => self.edit_text("shrink", |t| t.auto_shrink = v),
            ObjEdit::Symbology(s) => self.edit_code("symbology", |b| b.symbology = s),
            ObjEdit::Data(s) => self.edit_code("data", |b| b.data = s),
            ObjEdit::ShowText(v) => self.edit_code("show_text", |b| b.show_text = v),
            ObjEdit::Outline(v) => self.edit_shape("stroke", |s| s.stroke = v.then(Stroke::default)),
            ObjEdit::Filled(v) => self.edit_shape("fill", |s| s.fill = v.then_some(rlabels_model::Color::BLACK)),
            ObjEdit::Fit(f) => self.edit_image("fit", |i| i.fit = f),
            ObjEdit::Dither(d) => {
                self.edit_image("monochrome", |i| i.monochrome = if d { Monochrome::Dither } else { Monochrome::Threshold { level: 128 } })
            }
        }
    }

    pub fn text_action(&mut self, action: text_editor::Action) {
        let edit = action.is_edit();
        self.text.perform(action);
        if edit {
            let value = self.text.text();
            self.edit_text("text", |t| t.text = value);
        }
    }
}
