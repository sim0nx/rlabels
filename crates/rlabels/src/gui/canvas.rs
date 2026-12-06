//! The design canvas: the label preview (drawn by the same renderer that prints), rulers, grid,
//! printable area, selection and the mouse tools.

use super::editor::{Tool, to_label, to_local};
use super::{App, values_for};
use craft::egui::{self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, Vec2};
use rlabels_model::{Document, ImageObject, Object, ObjectId, ObjectKind};
use rlabels_render::RenderOptions;

const RULER: f32 = 22.0;
const HANDLE: f32 = 7.0;

/// Where the label sits on screen.
pub struct View {
    /// Screen points per mm.
    pub zoom: f32,
    /// Screen position of the label's origin, relative to the canvas area's top left.
    pub offset: Vec2,
    /// Fit the label into the area on the next frame.
    pub fit: bool,
    pub show_grid: bool,
    pub snap: bool,
    /// Grid step in mm.
    pub grid_mm: f64,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: 8.0, offset: Vec2::new(40.0, 40.0), fit: true, show_grid: true, snap: true, grid_mm: 1.0 }
    }
}

/// The rendered label as a texture, redrawn when the document, the record or the zoom changes.
#[derive(Default)]
pub struct Preview {
    texture: Option<TextureHandle>,
    key: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Handle {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
    /// A line's start or end.
    Start,
    End,
}

/// What a drag on the canvas is doing.
#[derive(Default)]
pub enum Gesture {
    #[default]
    None,
    Pan,
    Move {
        before: Box<Document>,
        start: (f64, f64),
        origins: Vec<(ObjectId, f64, f64)>,
    },
    Resize {
        before: Box<Document>,
        original: Box<Object>,
        handle: Handle,
    },
    Create {
        tool: Tool,
        start: (f64, f64),
        now: (f64, f64),
    },
    Band {
        start: (f64, f64),
        now: (f64, f64),
        add: bool,
    },
}

/// Objects outside the print area.
pub(super) const OUTSIDE: Color32 = Color32::from_rgb(220, 40, 40);

impl App {
    /// The canvas fills `ui`.
    pub(super) fn canvas_ui(&mut self, ui: &mut Ui) {
        let full = ui.available_rect_before_wrap();
        let (resp, painter) = ui.allocate_painter(full.size(), Sense::click_and_drag());
        craft::ui::runtime::focus::host_canvas(ui.ctx(), resp.id, craft::ui::runtime::focus::KeyUse::CANVAS);
        let area = Rect::from_min_max(full.min + Vec2::splat(RULER), full.max);
        let (lw, lh) = self.ed.doc.size_mm();

        // Fit once the canvas has its real size (the first frames may lay out smaller).
        if self.view.fit && area.width() > 100.0 && area.height() > 60.0 {
            self.fit_view(area, lw, lh);
            self.view.fit = false;
        }

        // Zoom with Ctrl+wheel around the pointer, pan with the wheel.
        if resp.hovered() {
            let (scroll, zoom, pointer) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
            if zoom != 1.0
                && let Some(p) = pointer
            {
                self.zoom_at(area, p, zoom);
            } else if scroll != Vec2::ZERO {
                self.view.offset += scroll;
            }
        }

        let to_screen = |v: &View, x: f64, y: f64| area.min + v.offset + Vec2::new(x as f32, y as f32) * v.zoom;
        let label_rect = Rect::from_min_max(to_screen(&self.view, 0.0, 0.0), to_screen(&self.view, lw, lh));

        // Background and tape.
        let visuals = ui.visuals().clone();
        painter.rect_filled(full, 0.0, visuals.extreme_bg_color);
        let painter = painter.with_clip_rect(area);
        painter.rect_filled(label_rect.translate(Vec2::new(3.0, 3.0)), 2.0, Color32::from_black_alpha(60));
        painter.rect_filled(label_rect, 0.0, Color32::WHITE);
        self.paint_preview(ui, &painter, label_rect);

        // Unprintable strips at the tape edges.
        let (px, py, pw, ph) = self.ed.doc.profile.printable_rect(self.ed.doc.length_mm());
        let printable = Rect::from_min_max(to_screen(&self.view, px, py), to_screen(&self.view, px + pw, py + ph));
        let shade = Color32::from_rgba_unmultiplied(120, 120, 140, 70);
        for r in [
            Rect::from_min_max(label_rect.min, Pos2::new(label_rect.max.x, printable.min.y)),
            Rect::from_min_max(Pos2::new(label_rect.min.x, printable.max.y), label_rect.max),
            Rect::from_min_max(label_rect.min, Pos2::new(printable.min.x, label_rect.max.y)),
            Rect::from_min_max(Pos2::new(printable.max.x, label_rect.min.y), label_rect.max),
        ] {
            if r.width() > 0.5 && r.height() > 0.5 {
                painter.rect_filled(r, 0.0, shade);
            }
        }
        self.paint_margins(&painter, area, lw, lh);
        if self.view.show_grid {
            self.paint_grid(&painter, label_rect);
        }
        painter.rect_stroke(label_rect, 0.0, Stroke::new(1.0, Color32::from_gray(90)), StrokeKind::Outside);

        // Frames of every object, selection and handles.
        let accent = visuals.selection.bg_fill;
        for o in self.ed.doc.objects.iter().filter(|o| o.visible) {
            let selected = self.ed.selection.contains(&o.id);
            if self.ed.doc.outside_print_area(o) {
                // Red until it is moved or resized into the print area.
                if !matches!(o.kind, ObjectKind::Line(_)) {
                    let c = self.corners(area, o);
                    painter.add(Shape::convex_polygon(c.to_vec(), OUTSIDE.linear_multiply(0.18), Stroke::NONE));
                }
                self.paint_frame(&painter, area, o, Stroke::new(if selected { 2.5 } else { 2.0 }, OUTSIDE));
                continue;
            }
            let color = if selected { accent } else { Color32::from_rgba_unmultiplied(80, 140, 220, 90) };
            self.paint_frame(&painter, area, o, Stroke::new(if selected { 1.5 } else { 1.0 }, color));
        }
        if let Some(o) = self.ed.single().cloned()
            && !o.locked
        {
            for (_, p) in self.handles(area, &o) {
                let r = Rect::from_center_size(p, Vec2::splat(HANDLE));
                painter.rect_filled(r, 1.0, Color32::WHITE);
                painter.rect_stroke(r, 1.0, Stroke::new(1.0, accent), StrokeKind::Inside);
            }
        }

        self.interact(ui, &resp, area);

        // Creation and band rectangles.
        match &self.gesture {
            Gesture::Create { start, now, tool } => {
                let r = Rect::from_two_pos(to_screen(&self.view, start.0, start.1), to_screen(&self.view, now.0, now.1));
                if *tool == Tool::Line {
                    painter.line_segment([r.min, r.max], Stroke::new(1.0, accent));
                } else {
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0, accent), StrokeKind::Middle);
                }
            }
            Gesture::Band { start, now, .. } => {
                let r = Rect::from_two_pos(to_screen(&self.view, start.0, start.1), to_screen(&self.view, now.0, now.1));
                painter.rect_filled(r, 0.0, accent.linear_multiply(0.15));
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, accent), StrokeKind::Middle);
            }
            _ => {}
        }

        self.paint_rulers(ui, full, area);
    }

    fn fit_view(&mut self, area: Rect, lw: f64, lh: f64) {
        let margin = 30.0;
        let zx = (area.width() - 2.0 * margin) / lw as f32;
        let zy = (area.height() - 2.0 * margin) / lh as f32;
        self.view.zoom = zx.min(zy).clamp(1.0, 60.0);
        let size = Vec2::new(lw as f32, lh as f32) * self.view.zoom;
        self.view.offset = (area.size() - size) / 2.0;
    }

    pub(super) fn zoom_by(&mut self, factor: f32) {
        let center = self.last_canvas_area.center();
        self.zoom_at(self.last_canvas_area, center, factor);
    }

    fn zoom_at(&mut self, area: Rect, p: Pos2, factor: f32) {
        let old = self.view.zoom;
        let new = (old * factor).clamp(0.5, 120.0);
        let rel = p - area.min - self.view.offset;
        self.view.offset += rel - rel * (new / old);
        self.view.zoom = new;
    }

    fn paint_preview(&mut self, ui: &Ui, painter: &egui::Painter, label_rect: Rect) {
        let ppp = ui.ctx().pixels_per_point();
        // Render at screen resolution, capped at about 8 megapixels.
        let (lw, lh) = self.ed.doc.size_mm();
        let mut px_per_mm = f64::from(self.view.zoom * ppp);
        let max = (8_000_000.0 / (lw * lh)).sqrt();
        px_per_mm = px_per_mm.min(max).max(1.0);
        let dpi = (px_per_mm * rlabels_model::MM_PER_INCH).round();
        let record = self.preview_record();
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (self.ed.revision, dpi as u64, record, self.merge.generation, self.print_preview).hash(&mut h);
            h.finish()
        };
        if self.preview.key != key || self.preview.texture.is_none() {
            let values = values_for(&self.ed.doc, self.merge.data.as_ref(), record);
            let opts = if self.print_preview {
                RenderOptions { background: Some(rlabels_model::Color::WHITE), ..RenderOptions::print(dpi) }
            } else {
                RenderOptions::preview(dpi)
            };
            let out = self.renderer.render(&self.ed.doc, &|n: &str| values(n), opts);
            self.render_warnings = out.warnings.iter().map(|w| w.message.clone()).collect();
            let rgba = out.to_rgba();
            let size = [out.pixmap.width() as usize, out.pixmap.height() as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
            let filter = if self.print_preview { egui::TextureOptions::NEAREST } else { egui::TextureOptions::LINEAR };
            match &mut self.preview.texture {
                Some(t) => t.set(image, filter),
                None => self.preview.texture = Some(ui.ctx().load_texture("label-preview", image, filter)),
            }
            self.preview.key = key;
        }
        if let Some(t) = &self.preview.texture {
            painter.image(t.id(), label_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
    }

    fn paint_margins(&self, painter: &egui::Painter, area: Rect, lw: f64, lh: f64) {
        let p = &self.ed.doc.profile;
        let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(220, 60, 160, 160));
        let s = |x: f64, y: f64| area.min + self.view.offset + Vec2::new(x as f32, y as f32) * self.view.zoom;
        let lines: Vec<[Pos2; 2]> = match p.orientation {
            rlabels_model::Orientation::Horizontal => {
                vec![[s(p.leading_mm, 0.0), s(p.leading_mm, lh)], [s(lw - p.trailing_mm, 0.0), s(lw - p.trailing_mm, lh)]]
            }
            rlabels_model::Orientation::Vertical => {
                vec![[s(0.0, p.leading_mm), s(lw, p.leading_mm)], [s(0.0, lh - p.trailing_mm), s(lw, lh - p.trailing_mm)]]
            }
        };
        for l in lines {
            painter.extend(Shape::dashed_line(&l, stroke, 4.0, 3.0));
        }
    }

    fn paint_grid(&self, painter: &egui::Painter, label_rect: Rect) {
        let step = self.view.grid_mm as f32 * self.view.zoom;
        if step < 6.0 {
            return;
        }
        let color = Color32::from_rgba_unmultiplied(100, 120, 160, 90);
        let mut x = label_rect.min.x;
        while x <= label_rect.max.x + 0.5 {
            let mut y = label_rect.min.y;
            while y <= label_rect.max.y + 0.5 {
                painter.rect_filled(Rect::from_center_size(Pos2::new(x, y), Vec2::splat(1.5)), 0.0, color);
                y += step;
            }
            x += step;
        }
    }

    fn corners(&self, area: Rect, o: &Object) -> [Pos2; 4] {
        let (x, y, w, h) = o.frame();
        [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(px, py)| {
            let (lx, ly) = to_label(o, px, py);
            self.screen(area, lx, ly)
        })
    }

    fn screen(&self, area: Rect, x: f64, y: f64) -> Pos2 {
        area.min + self.view.offset + Vec2::new(x as f32, y as f32) * self.view.zoom
    }

    fn mm(&self, area: Rect, p: Pos2) -> (f64, f64) {
        let v = (p - area.min - self.view.offset) / self.view.zoom;
        (f64::from(v.x), f64::from(v.y))
    }

    fn paint_frame(&self, painter: &egui::Painter, area: Rect, o: &Object, stroke: Stroke) {
        if let ObjectKind::Line(_) = o.kind {
            painter.line_segment([self.screen(area, o.x, o.y), self.screen(area, o.x + o.w, o.y + o.h)], stroke);
            return;
        }
        let c = self.corners(area, o);
        painter.add(Shape::closed_line(c.to_vec(), stroke));
    }

    fn handles(&self, area: Rect, o: &Object) -> Vec<(Handle, Pos2)> {
        if let ObjectKind::Line(_) = o.kind {
            return vec![(Handle::Start, self.screen(area, o.x, o.y)), (Handle::End, self.screen(area, o.x + o.w, o.y + o.h))];
        }
        let (x, y, w, h) = o.frame();
        let pts = [
            (Handle::NW, x, y),
            (Handle::N, x + w / 2.0, y),
            (Handle::NE, x + w, y),
            (Handle::E, x + w, y + h / 2.0),
            (Handle::SE, x + w, y + h),
            (Handle::S, x + w / 2.0, y + h),
            (Handle::SW, x, y + h),
            (Handle::W, x, y + h / 2.0),
        ];
        pts.iter()
            .map(|&(hd, px, py)| {
                let (lx, ly) = to_label(o, px, py);
                (hd, self.screen(area, lx, ly))
            })
            .collect()
    }

    fn snap(&self, v: f64, alt: bool) -> f64 {
        if self.view.snap && !alt && self.view.grid_mm > 0.0 {
            (v / self.view.grid_mm).round() * self.view.grid_mm
        } else {
            (v * 100.0).round() / 100.0
        }
    }

    fn interact(&mut self, ui: &Ui, resp: &egui::Response, area: Rect) {
        self.last_canvas_area = area;
        let (mods, pointer) = ui.input(|i| (i.modifiers, i.pointer.clone()));
        let alt = mods.alt;
        let pos = pointer.interact_pos().or(pointer.hover_pos());

        // Cursor feedback.
        if let Some(p) = pos
            && resp.hovered()
            && matches!(self.gesture, Gesture::None)
        {
            if self.ed.tool != Tool::Select {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            } else if self.handle_at(area, p).is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            } else {
                let (x, y) = self.mm(area, p);
                if self.ed.hit(x, y, 3.0 / f64::from(self.view.zoom)).is_some() {
                    ui.ctx().set_cursor_icon(CursorIcon::Move);
                }
            }
        }

        // Middle button or Space+drag pans.
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        if resp.drag_started_by(egui::PointerButton::Middle) || (resp.drag_started_by(egui::PointerButton::Primary) && space) {
            self.gesture = Gesture::Pan;
        }

        if resp.drag_started_by(egui::PointerButton::Primary)
            && !space
            && let Some(p) = pointer.press_origin()
        {
            self.begin_drag(area, p, mods.shift || mods.command);
        }

        if resp.dragged() {
            let delta = resp.drag_delta();
            let now = pos.map(|p| self.mm(area, p));
            match &mut self.gesture {
                Gesture::Pan => self.view.offset += delta,
                Gesture::Create { now: n, .. } | Gesture::Band { now: n, .. } => {
                    if let Some(m) = now {
                        *n = m;
                    }
                }
                Gesture::Move { .. } => {
                    if let Some(m) = now {
                        self.drag_move(m, alt);
                    }
                }
                Gesture::Resize { .. } => {
                    if let Some(m) = now {
                        self.drag_resize(m, alt, mods.shift);
                    }
                }
                Gesture::None => {}
            }
        }

        if resp.drag_stopped() {
            self.end_drag(alt);
        }

        // A click without a drag.
        if resp.clicked()
            && let Some(p) = pos
        {
            let (x, y) = self.mm(area, p);
            match self.ed.tool {
                Tool::Select => {
                    let hit = self.ed.hit(x, y, 3.0 / f64::from(self.view.zoom));
                    match hit {
                        Some(id) if mods.shift || mods.command => {
                            if let Some(i) = self.ed.selection.iter().position(|s| *s == id) {
                                self.ed.selection.remove(i);
                            } else {
                                self.ed.selection.push(id);
                            }
                        }
                        Some(id) => self.ed.selection = vec![id],
                        None if !(mods.shift || mods.command) => self.ed.selection.clear(),
                        None => {}
                    }
                }
                Tool::Image => self.ask_image((self.snap(x, alt), self.snap(y, alt))),
                tool => {
                    let (x, y) = (self.snap(x, alt), self.snap(y, alt));
                    self.create(tool, (x, y), None);
                }
            }
        }

        if resp.secondary_clicked()
            && let Some(p) = pos
        {
            let (x, y) = self.mm(area, p);
            if let Some(id) = self.ed.hit(x, y, 3.0 / f64::from(self.view.zoom))
                && !self.ed.selection.contains(&id)
            {
                self.ed.selection = vec![id];
            }
        }
        resp.context_menu(|ui| self.context_menu(ui));

        // Keys while the canvas has the focus or the pointer.
        if resp.has_focus() || resp.hovered() {
            let (left, right, up, down, esc) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            let step = if mods.shift { 1.0 } else { 0.1 };
            let (dx, dy) = (f64::from(i8::from(right) - i8::from(left)) * step, f64::from(i8::from(down) - i8::from(up)) * step);
            if (dx != 0.0 || dy != 0.0) && !self.ed.selection.is_empty() {
                self.ed.nudge(dx, dy);
            }
            if esc {
                self.ed.tool = Tool::Select;
                self.ed.selection.clear();
                self.gesture = Gesture::None;
            }
        }
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
    }

    fn handle_at(&self, area: Rect, p: Pos2) -> Option<Handle> {
        let o = self.ed.single()?;
        if o.locked {
            return None;
        }
        self.handles(area, o).into_iter().find(|(_, hp)| hp.distance(p) <= HANDLE).map(|(h, _)| h)
    }

    fn begin_drag(&mut self, area: Rect, p: Pos2, add: bool) {
        let (x, y) = self.mm(area, p);
        let alt = false;
        if self.ed.tool != Tool::Select {
            if self.ed.tool == Tool::Image {
                return;
            }
            let start = (self.snap(x, alt), self.snap(y, alt));
            self.gesture = Gesture::Create { tool: self.ed.tool, start, now: start };
            return;
        }
        if let Some(handle) = self.handle_at(area, p)
            && let Some(o) = self.ed.single().cloned()
        {
            self.gesture = Gesture::Resize { before: Box::new(self.ed.doc.clone()), original: Box::new(o), handle };
            return;
        }
        match self.ed.hit(x, y, 3.0 / f64::from(self.view.zoom)) {
            Some(id) => {
                if !self.ed.selection.contains(&id) {
                    if add {
                        self.ed.selection.push(id);
                    } else {
                        self.ed.selection = vec![id];
                    }
                }
                let origins = self.ed.selected().filter(|o| !o.locked).map(|o| (o.id, o.x, o.y)).collect();
                self.gesture = Gesture::Move { before: Box::new(self.ed.doc.clone()), start: (x, y), origins };
            }
            None => self.gesture = Gesture::Band { start: (x, y), now: (x, y), add },
        }
    }

    fn drag_move(&mut self, now: (f64, f64), alt: bool) {
        let Gesture::Move { start, origins, .. } = &self.gesture else {
            return;
        };
        let (dx, dy) = (now.0 - start.0, now.1 - start.1);
        // Snap the first object's corner; move the rest with it.
        let Some(&(_, fx, fy)) = origins.first() else { return };
        let (sx, sy) = (self.snap(fx + dx, alt) - fx, self.snap(fy + dy, alt) - fy);
        let origins = origins.clone();
        for (id, ox, oy) in origins {
            if let Some(o) = self.ed.doc.object_mut(id) {
                o.x = ox + sx;
                o.y = oy + sy;
            }
        }
        self.ed.revision = self.ed.revision.wrapping_add(1);
    }

    fn drag_resize(&mut self, now: (f64, f64), alt: bool, keep_ratio: bool) {
        let Gesture::Resize { original, handle, .. } = &self.gesture else {
            return;
        };
        let o = (**original).clone();
        let handle = *handle;
        let (grid, g) = (self.view.snap && !alt && o.rotation == 0.0, self.view.grid_mm);
        let snap = |v: f64| {
            if grid && g > 0.0 { (v / g).round() * g } else { (v * 100.0).round() / 100.0 }
        };
        let Some(target) = self.ed.doc.object_mut(o.id) else {
            return;
        };
        if matches!(handle, Handle::Start | Handle::End) {
            let (nx, ny) = (snap(now.0), snap(now.1));
            let end = (o.x + o.w, o.y + o.h);
            if handle == Handle::Start {
                target.x = nx;
                target.y = ny;
                target.w = end.0 - nx;
                target.h = end.1 - ny;
            } else {
                target.w = nx - o.x;
                target.h = ny - o.y;
            }
        } else {
            let (lx, ly) = to_local(&o, now.0, now.1);
            let (lx, ly) = (snap(lx), snap(ly));
            let (mut x0, mut y0, w, h) = o.frame();
            let (mut x1, mut y1) = (x0 + w, y0 + h);
            let min = 0.5;
            if matches!(handle, Handle::W | Handle::NW | Handle::SW) {
                x0 = lx.min(x1 - min);
            }
            if matches!(handle, Handle::E | Handle::NE | Handle::SE) {
                x1 = lx.max(x0 + min);
            }
            if matches!(handle, Handle::N | Handle::NW | Handle::NE) {
                y0 = ly.min(y1 - min);
            }
            if matches!(handle, Handle::S | Handle::SW | Handle::SE) {
                y1 = ly.max(y0 + min);
            }
            if keep_ratio && w > 0.0 && h > 0.0 && matches!(handle, Handle::NE | Handle::NW | Handle::SE | Handle::SW) {
                let s = ((x1 - x0) / w).max((y1 - y0) / h);
                let (nw, nh) = (w * s, h * s);
                if matches!(handle, Handle::NW | Handle::SW) {
                    x0 = x1 - nw;
                } else {
                    x1 = x0 + nw;
                }
                if matches!(handle, Handle::NW | Handle::NE) {
                    y0 = y1 - nh;
                } else {
                    y1 = y0 + nh;
                }
            }
            target.x = x0;
            target.y = y0;
            target.w = x1 - x0;
            target.h = y1 - y0;
        }
        self.ed.revision = self.ed.revision.wrapping_add(1);
    }

    fn end_drag(&mut self, alt: bool) {
        match std::mem::take(&mut self.gesture) {
            Gesture::Move { before, .. } => self.ed.commit_from("Move", *before),
            Gesture::Resize { before, .. } => self.ed.commit_from("Resize", *before),
            Gesture::Create { tool, start, now } => {
                let now = (self.snap(now.0, alt), self.snap(now.1, alt));
                self.create(tool, start, Some(now));
            }
            Gesture::Band { start, now, add } => {
                let (x0, x1) = (start.0.min(now.0), start.0.max(now.0));
                let (y0, y1) = (start.1.min(now.1), start.1.max(now.1));
                let inside: Vec<ObjectId> = self
                    .ed
                    .doc
                    .objects
                    .iter()
                    .filter(|o| o.visible && !o.locked)
                    .filter(|o| {
                        let (a, b, c, d) = o.bounds();
                        a >= x0 && c <= x1 && b >= y0 && d <= y1
                    })
                    .map(|o| o.id)
                    .collect();
                if add {
                    for id in inside {
                        if !self.ed.selection.contains(&id) {
                            self.ed.selection.push(id);
                        }
                    }
                } else {
                    self.ed.selection = inside;
                }
            }
            Gesture::Pan | Gesture::None => {}
        }
    }

    /// Adds an object of `tool` from `start`, to `end` when dragged, else at a default size.
    fn create(&mut self, tool: Tool, start: (f64, f64), end: Option<(f64, f64)>) {
        let Some(kind) = tool.new_kind() else { return };
        let band = self.ed.doc.profile.media.printable_width_mm();
        let default = match tool {
            Tool::Text => (20.0, (band * 0.6).max(3.0)),
            Tool::Line => (15.0, 0.0),
            Tool::Barcode => ((band * 0.8).max(5.0), (band * 0.8).max(5.0)),
            _ => (10.0, (band * 0.5).max(2.0)),
        };
        let frame = match end {
            Some(e) if tool == Tool::Line && ((e.0 - start.0).abs() > 0.2 || (e.1 - start.1).abs() > 0.2) => {
                (start.0, start.1, e.0 - start.0, e.1 - start.1)
            }
            Some(e) if (e.0 - start.0).abs() > 0.5 && (e.1 - start.1).abs() > 0.5 => {
                (start.0.min(e.0), start.1.min(e.1), (e.0 - start.0).abs(), (e.1 - start.1).abs())
            }
            _ => (start.0, start.1, default.0, default.1),
        };
        self.ed.add_object(kind, frame);
        self.ed.tool = Tool::Select;
    }

    /// Adds an image object from `bytes` with its top left at `at`.
    pub(super) fn add_image(&mut self, file_name: &str, bytes: Vec<u8>, at: (f64, f64)) {
        let band = self.ed.doc.profile.media.printable_width_mm();
        let side = (band * 0.8).max(3.0);
        let mut key = String::new();
        self.ed.edit("Add image", |doc| key = doc.add_asset(file_name, bytes));
        let kind = ObjectKind::Image(ImageObject { asset: key, fit: rlabels_model::Fit::Contain, monochrome: rlabels_model::Monochrome::Dither });
        self.ed.add_object(kind, (at.0, at.1, side, side));
        self.ed.tool = Tool::Select;
    }

    fn context_menu(&mut self, ui: &mut Ui) {
        let has = !self.ed.selection.is_empty();
        if ui.add_enabled(has, egui::Button::new("Cut")).clicked() {
            self.ed.cut();
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new("Copy")).clicked() {
            self.ed.copy();
            ui.close();
        }
        if ui.button("Paste").clicked() {
            self.ed.paste();
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new("Duplicate")).clicked() {
            self.ed.duplicate();
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new("Delete")).clicked() {
            self.ed.delete_selection();
            ui.close();
        }
        ui.separator();
        for (label, up, all) in
            [("Bring to front", true, true), ("Bring forward", true, false), ("Send backward", false, false), ("Send to back", false, true)]
        {
            if ui.add_enabled(has, egui::Button::new(label)).clicked() {
                self.ed.restack(up, all);
                ui.close();
            }
        }
    }

    fn paint_rulers(&self, ui: &Ui, full: Rect, area: Rect) {
        let painter = ui.painter_at(full);
        let bg = ui.visuals().panel_fill;
        let ink = ui.visuals().text_color();
        let top = Rect::from_min_max(Pos2::new(area.min.x, full.min.y), Pos2::new(full.max.x, area.min.y));
        let left = Rect::from_min_max(Pos2::new(full.min.x, area.min.y), Pos2::new(area.min.x, full.max.y));
        painter.rect_filled(top, 0.0, bg);
        painter.rect_filled(left, 0.0, bg);
        painter.rect_filled(Rect::from_min_max(full.min, area.min), 0.0, bg);
        let z = self.view.zoom;
        // A labelled tick every 1, 5, 10, 50 or 100 mm, whichever leaves room for the text.
        let label_step = [1.0f32, 5.0, 10.0, 50.0, 100.0].into_iter().find(|s| s * z >= 40.0).unwrap_or(100.0);
        let minor = if z >= 4.0 { 1.0 } else { label_step / 5.0 };
        let font = FontId::proportional(9.0);
        let origin = area.min + self.view.offset;
        let first = ((area.min.x - origin.x) / z / minor).floor() as i64;
        let last = ((area.max.x - origin.x) / z / minor).ceil() as i64;
        for i in first..=last {
            let mm = i as f32 * minor;
            let x = origin.x + mm * z;
            let major = (mm / label_step).fract().abs() < 1e-4;
            let len = if major {
                10.0
            } else if (mm / 5.0).fract().abs() < 1e-4 {
                6.0
            } else {
                3.0
            };
            painter.line_segment([Pos2::new(x, area.min.y - len), Pos2::new(x, area.min.y)], Stroke::new(1.0, ink));
            if major {
                painter.text(Pos2::new(x + 2.0, top.min.y + 1.0), Align2::LEFT_TOP, format!("{mm:.0}"), font.clone(), ink);
            }
        }
        let first = ((area.min.y - origin.y) / z / minor).floor() as i64;
        let last = ((area.max.y - origin.y) / z / minor).ceil() as i64;
        for i in first..=last {
            let mm = i as f32 * minor;
            let y = origin.y + mm * z;
            let major = (mm / label_step).fract().abs() < 1e-4;
            let len = if major {
                10.0
            } else if (mm / 5.0).fract().abs() < 1e-4 {
                6.0
            } else {
                3.0
            };
            painter.line_segment([Pos2::new(area.min.x - len, y), Pos2::new(area.min.x, y)], Stroke::new(1.0, ink));
            if major {
                painter.text(Pos2::new(left.min.x + 1.0, y + 1.0), Align2::LEFT_TOP, format!("{mm:.0}"), font.clone(), ink);
            }
        }
        // The pointer's position on both rulers.
        if let Some(p) = ui.input(|i| i.pointer.hover_pos())
            && area.contains(p)
        {
            let accent = ui.visuals().selection.bg_fill;
            painter.line_segment([Pos2::new(p.x, top.min.y), Pos2::new(p.x, top.max.y)], Stroke::new(1.0, accent));
            painter.line_segment([Pos2::new(left.min.x, p.y), Pos2::new(left.max.x, p.y)], Stroke::new(1.0, accent));
        }
    }
}
