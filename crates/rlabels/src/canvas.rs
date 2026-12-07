//! The design canvas: rulers, the label drawn by the renderer that prints,
//! the print area and margins, a dot grid, object frames, selection handles, and the mouse tools.

use crate::{App, Message};
use iced::mouse::{self, Cursor, Interaction};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, Path, Program, Stroke, Text};
use iced::widget::image::Handle as ImageHandle;
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme, Vector, keyboard};
use rlabels_editor::{Tool, to_label, to_local};
use rlabels_model::{Document, Object, ObjectId, ObjectKind, Orientation, TextObject};
use rlabels_render::RenderOptions;

const RULER: f64 = 22.0;
const MARGIN: f64 = 30.0;
const GRID_MM: f64 = 1.0;
const HANDLE: f32 = 3.5;

const FRAME: Color = Color::from_rgb(0.62, 0.75, 0.92);
const SELECT: Color = Color::from_rgb(0.12, 0.47, 0.88);
pub const OUTSIDE: Color = Color::from_rgb(0.86, 0.16, 0.16);
const MARGIN_LINE: Color = Color::from_rgb(0.93, 0.36, 0.62);

/// The user's zoom and scroll.
pub struct View {
    pub zoom: f64,
    pub offset: (f64, f64),
    /// Keep the label fitted into the canvas.
    pub fit: bool,
    pub grid: bool,
    /// Snap moves and resizes to the grid (Alt drags freely either way).
    pub snap: bool,
    /// Show the label in black and white, as the printer prints it.
    pub print_preview: bool,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: 8.0, offset: (RULER + MARGIN, RULER + MARGIN), fit: true, grid: true, snap: true, print_preview: false }
    }
}

/// Where the label is drawn: pixels per mm and the label's origin in the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub zoom: f64,
    pub ox: f64,
    pub oy: f64,
}

impl Default for Placement {
    fn default() -> Self {
        Placement { zoom: 8.0, ox: RULER + MARGIN, oy: RULER + MARGIN }
    }
}

impl Placement {
    fn screen(&self, x: f64, y: f64) -> Point {
        Point::new((self.ox + x * self.zoom) as f32, (self.oy + y * self.zoom) as f32)
    }

    fn mm(&self, p: Point) -> (f64, f64) {
        ((f64::from(p.x) - self.ox) / self.zoom, (f64::from(p.y) - self.oy) / self.zoom)
    }

    fn corners(&self, o: &Object) -> [Point; 4] {
        let (x, y, w, h) = o.frame();
        [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(px, py)| {
            let (lx, ly) = to_label(o, px, py);
            self.screen(lx, ly)
        })
    }

    fn handles(&self, o: &Object) -> Vec<(Handle, Point)> {
        if let ObjectKind::Line(_) = o.kind {
            return vec![(Handle::Start, self.screen(o.x, o.y)), (Handle::End, self.screen(o.x + o.w, o.y + o.h))];
        }
        let (x, y, w, h) = o.frame();
        [
            (Handle::NW, x, y),
            (Handle::N, x + w / 2.0, y),
            (Handle::NE, x + w, y),
            (Handle::E, x + w, y + h / 2.0),
            (Handle::SE, x + w, y + h),
            (Handle::S, x + w / 2.0, y + h),
            (Handle::SW, x, y + h),
            (Handle::W, x, y + h / 2.0),
        ]
        .into_iter()
        .map(|(hd, px, py)| {
            let (lx, ly) = to_label(o, px, py);
            (hd, self.screen(lx, ly))
        })
        .collect()
    }
}

/// The rendered label, kept until the document, the row or the zoom changes.
pub struct Preview {
    key: (u64, u64, Option<usize>, u64, bool),
    handle: ImageHandle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
    Start,
    End,
}

/// What a drag on the canvas is doing. Points are in mm.
#[derive(Default)]
pub enum Gesture {
    #[default]
    None,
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

/// Mouse input from the canvas, already in mm.
#[derive(Debug, Clone)]
pub enum Input {
    Press { at: (f64, f64), handle: Option<Handle>, tolerance: f64, add: bool },
    Drag { at: (f64, f64), alt: bool, keep_ratio: bool },
    Release { alt: bool },
    Zoom { factor: f64, at: Point },
    Pan(f64, f64),
}

/// The canvas widget's own state: the button and the modifier keys.
#[derive(Default)]
pub struct Pointer {
    pressed: bool,
    mods: keyboard::Modifiers,
}

/// The canvas is two layers: the label image below, the marks and the mouse handling above
/// (iced draws images above the shapes of the same layer).
struct LabelCanvas<'a> {
    app: &'a App,
    marks: bool,
}

pub fn view(app: &App) -> Element<'_, Message> {
    let layer = |marks| canvas::Canvas::new(LabelCanvas { app, marks }).width(Length::Fill).height(Length::Fill);
    iced::widget::stack![layer(false), layer(true)].width(Length::Fill).height(Length::Fill).into()
}

/// Where the label goes in a canvas of `size`.
fn placement(app: &App, size: Size) -> Placement {
    if !app.view.fit {
        return Placement { zoom: app.view.zoom, ox: app.view.offset.0, oy: app.view.offset.1 };
    }
    let (lw, lh) = app.ed.doc.size_mm();
    let (w, h) = (f64::from(size.width) - RULER, f64::from(size.height) - RULER);
    let zoom = ((w - 2.0 * MARGIN) / lw).min((h - 2.0 * MARGIN) / lh).clamp(0.5, 200.0);
    Placement { zoom, ox: RULER + (w - lw * zoom) / 2.0, oy: RULER + (h - lh * zoom) / 2.0 }
}

fn handle_at(app: &App, place: &Placement, p: Point) -> Option<Handle> {
    let o = app.ed.single().filter(|o| !o.locked)?;
    place.handles(o).into_iter().find(|(_, h)| (h.x - p.x).abs() <= HANDLE + 2.0 && (h.y - p.y).abs() <= HANDLE + 2.0).map(|(h, _)| h)
}

impl Program<Message> for LabelCanvas<'_> {
    type State = Pointer;

    fn update(&self, state: &mut Pointer, event: &Event, bounds: Rectangle, cursor: Cursor) -> Option<Action<Message>> {
        if !self.marks {
            return None;
        }
        let place = placement(self.app, bounds.size());
        let input = |i: Input| Some(Action::publish(Message::Canvas(i)).and_capture());
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                state.mods = *m;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                state.pressed = true;
                let add = state.mods.shift() || state.mods.command();
                input(Input::Press { at: place.mm(p), handle: handle_at(self.app, &place, p), tolerance: 3.0 / place.zoom, add })
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.pressed => {
                let p = cursor.position_in(bounds).or_else(|| cursor.position().map(|p| p - Vector::new(bounds.x, bounds.y)))?;
                input(Input::Drag { at: place.mm(p), alt: state.mods.alt(), keep_ratio: state.mods.shift() })
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                state.pressed = false;
                input(Input::Release { alt: state.mods.alt() })
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let p = cursor.position_in(bounds)?;
                let (dx, dy) = match delta {
                    mouse::ScrollDelta::Lines { x, y } => (f64::from(*x) * 30.0, f64::from(*y) * 30.0),
                    mouse::ScrollDelta::Pixels { x, y } => (f64::from(*x), f64::from(*y)),
                };
                if state.mods.command() {
                    input(Input::Zoom { factor: if dy > 0.0 { 1.1 } else { 1.0 / 1.1 }, at: p })
                } else if state.mods.shift() && dx == 0.0 {
                    // Shift turns the wheel sideways (some systems already send it as horizontal).
                    input(Input::Pan(dy, 0.0))
                } else {
                    input(Input::Pan(dx, dy))
                }
            }
            _ => None,
        }
    }

    fn draw(&self, _state: &Pointer, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: Cursor) -> Vec<Geometry> {
        let app = self.app;
        let place = placement(app, bounds.size());
        app.placed.set(place);
        let mut frame = Frame::new(renderer, bounds.size());
        if self.marks {
            draw_label(app, &mut frame, &place);
            draw_objects(app, &mut frame, &place);
            draw_gesture(app, &mut frame, &place);
            draw_rulers(&mut frame, &place, bounds.size());
        } else {
            frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::WHITE);
            let (lw, lh) = app.ed.doc.size_mm();
            let (a, b) = (place.screen(0.0, 0.0), place.screen(lw, lh));
            frame.draw_image(Rectangle::new(a, Size::new(b.x - a.x, b.y - a.y)), &preview(app, place.zoom));
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &Pointer, bounds: Rectangle, cursor: Cursor) -> Interaction {
        if !self.marks {
            return Interaction::default();
        }
        let Some(p) = cursor.position_in(bounds) else { return Interaction::default() };
        if self.app.ed.tool != Tool::Select {
            return Interaction::Crosshair;
        }
        if state.pressed {
            return Interaction::Grabbing;
        }
        let place = placement(self.app, bounds.size());
        match handle_at(self.app, &place, p) {
            Some(Handle::N | Handle::S) => Interaction::ResizingVertically,
            Some(Handle::E | Handle::W) => Interaction::ResizingHorizontally,
            Some(Handle::NW | Handle::SE) => Interaction::ResizingDiagonallyDown,
            Some(Handle::NE | Handle::SW) => Interaction::ResizingDiagonallyUp,
            Some(Handle::Start | Handle::End) => Interaction::Grab,
            None => {
                let (x, y) = place.mm(p);
                if self.app.ed.hit(x, y, 3.0 / place.zoom).is_some() { Interaction::Grab } else { Interaction::default() }
            }
        }
    }
}

/// The rendered label at `zoom` pixels per mm, cached.
fn preview(app: &App, zoom: f64) -> ImageHandle {
    let key = (app.ed.revision, zoom.to_bits(), app.preview_record(), app.merge.generation, app.view.print_preview);
    if let Some(p) = app.preview.borrow().as_ref()
        && p.key == key
    {
        return p.handle.clone();
    }
    let values = app.values();
    let dpi = zoom * rlabels_model::MM_PER_INCH;
    let opts = if app.view.print_preview {
        RenderOptions { background: Some(rlabels_model::Color::WHITE), ..RenderOptions::print(dpi) }
    } else {
        RenderOptions::preview(dpi)
    };
    let out = app.renderer.borrow_mut().render(&app.ed.doc, &values, opts);
    let handle = ImageHandle::from_rgba(out.pixmap.width(), out.pixmap.height(), out.to_rgba());
    *app.preview.borrow_mut() = Some(Preview { key, handle: handle.clone() });
    handle
}

fn rect(frame: &mut Frame, a: Point, b: Point, color: Color) {
    frame.fill_rectangle(Point::new(a.x.min(b.x), a.y.min(b.y)), Size::new((b.x - a.x).abs(), (b.y - a.y).abs()), color);
}

fn draw_label(app: &App, frame: &mut Frame, place: &Placement) {
    let doc = &app.ed.doc;
    let (lw, lh) = doc.size_mm();
    let (a, b) = (place.screen(0.0, 0.0), place.screen(lw, lh));
    frame.stroke_rectangle(
        a - Vector::new(0.5, 0.5),
        Size::new(b.x - a.x + 1.0, b.y - a.y + 1.0),
        Stroke::default().with_color(Color::from_rgb(0.35, 0.35, 0.35)).with_width(1.0),
    );

    // The tape edges the head cannot reach.
    let shade = Color::from_rgba(0.35, 0.35, 0.45, 0.22);
    let (x0, y0, x1, y1) = doc.print_area();
    rect(frame, a, place.screen(x0, lh), shade);
    rect(frame, place.screen(x1, 0.0), b, shade);
    rect(frame, a, place.screen(lw, y0), shade);
    rect(frame, place.screen(0.0, y1), b, shade);

    // The leading and trailing margins along the tape.
    let p = &doc.profile;
    let dashed =
        Stroke { line_dash: canvas::LineDash { segments: &[4.0, 3.0], offset: 0 }, ..Stroke::default().with_color(MARGIN_LINE).with_width(1.0) };
    let len = doc.length_mm();
    for at in [p.leading_mm, len - p.trailing_mm] {
        let line = match p.orientation {
            Orientation::Vertical => Path::line(place.screen(0.0, at), place.screen(lw, at)),
            Orientation::Horizontal => Path::line(place.screen(at, 0.0), place.screen(at, lh)),
        };
        frame.stroke(&line, dashed);
    }

    if app.view.grid && GRID_MM * place.zoom >= 8.0 && lw * lh / (GRID_MM * GRID_MM) < 40_000.0 {
        let dot = Color::from_rgb(0.72, 0.72, 0.78);
        let (nx, ny) = ((lw / GRID_MM) as i32, (lh / GRID_MM) as i32);
        for i in 1..=nx {
            for j in 1..=ny {
                let q = place.screen(f64::from(i) * GRID_MM, f64::from(j) * GRID_MM);
                frame.fill_rectangle(Point::new(q.x - 0.5, q.y - 0.5), Size::new(1.2, 1.2), dot);
            }
        }
    }
}

fn polygon(points: &[Point]) -> Path {
    Path::new(|b| {
        for (i, p) in points.iter().enumerate() {
            if i == 0 {
                b.move_to(*p);
            } else {
                b.line_to(*p);
            }
        }
        b.close();
    })
}

fn draw_objects(app: &App, frame: &mut Frame, place: &Placement) {
    let doc = &app.ed.doc;
    for o in doc.objects.iter().filter(|o| o.visible) {
        let outside = doc.outside_print_area(o);
        let selected = app.ed.selection.contains(&o.id);
        let color = if outside {
            OUTSIDE
        } else if selected {
            SELECT
        } else {
            FRAME
        };
        let path = if let ObjectKind::Line(_) = o.kind {
            Path::line(place.screen(o.x, o.y), place.screen(o.x + o.w, o.y + o.h))
        } else {
            polygon(&place.corners(o))
        };
        if outside {
            frame.fill(&path, Color { a: 0.15, ..OUTSIDE });
        }
        frame.stroke(&path, Stroke::default().with_color(color).with_width(if selected { 1.5 } else { 1.0 }));
    }
    if let Some(o) = app.ed.single().filter(|o| !o.locked && app.ed.selection.len() == 1) {
        for (_, h) in place.handles(o) {
            let tl = Point::new(h.x - HANDLE, h.y - HANDLE);
            let size = Size::new(2.0 * HANDLE, 2.0 * HANDLE);
            frame.fill_rectangle(tl, size, Color::WHITE);
            frame.stroke_rectangle(tl, size, Stroke::default().with_color(SELECT).with_width(1.0));
        }
    }
}

fn draw_gesture(app: &App, frame: &mut Frame, place: &Placement) {
    let (start, now, line) = match &app.gesture {
        Gesture::Create { tool, start, now } => (*start, *now, *tool == Tool::Line),
        Gesture::Band { start, now, .. } => (*start, *now, false),
        _ => return,
    };
    let (a, b) = (place.screen(start.0, start.1), place.screen(now.0, now.1));
    let path = if line {
        Path::line(a, b)
    } else {
        Path::rectangle(Point::new(a.x.min(b.x), a.y.min(b.y)), Size::new((b.x - a.x).abs(), (b.y - a.y).abs()))
    };
    let dashed = Stroke { line_dash: canvas::LineDash { segments: &[4.0, 3.0], offset: 0 }, ..Stroke::default().with_color(SELECT).with_width(1.0) };
    frame.stroke(&path, dashed);
}

fn draw_rulers(frame: &mut Frame, place: &Placement, size: Size) {
    let r = RULER as f32;
    let bg = Color::from_rgb(0.95, 0.95, 0.95);
    let ink = Color::from_rgb(0.45, 0.45, 0.45);
    frame.fill_rectangle(Point::ORIGIN, Size::new(size.width, r), bg);
    frame.fill_rectangle(Point::ORIGIN, Size::new(r, size.height), bg);
    frame.stroke(&Path::line(Point::new(r, r), Point::new(size.width, r)), Stroke::default().with_color(Color::from_rgb(0.8, 0.8, 0.8)));
    frame.stroke(&Path::line(Point::new(r, r), Point::new(r, size.height)), Stroke::default().with_color(Color::from_rgb(0.8, 0.8, 0.8)));
    // Label every `step` mm, with ticks at each mm when there is room.
    let step = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0].into_iter().find(|s| s * place.zoom >= 40.0).unwrap_or(100.0);
    let tick = if place.zoom >= 4.0 { 1.0 } else { step / 5.0 };
    let first_x = ((RULER - place.ox) / place.zoom / tick).floor() as i64;
    let last_x = ((f64::from(size.width) - place.ox) / place.zoom / tick).ceil() as i64;
    for i in first_x..=last_x {
        let mm = i as f64 * tick;
        let x = (place.ox + mm * place.zoom) as f32;
        let major = (mm / step).round() * step == mm;
        let h = if major { 8.0 } else { 4.0 };
        frame.stroke(&Path::line(Point::new(x, r - h), Point::new(x, r)), Stroke::default().with_color(ink));
        if major {
            frame.fill_text(Text { content: format!("{mm}"), position: Point::new(x + 2.0, 2.0), color: ink, size: 10.0.into(), ..Text::default() });
        }
    }
    let first_y = ((RULER - place.oy) / place.zoom / tick).floor() as i64;
    let last_y = ((f64::from(size.height) - place.oy) / place.zoom / tick).ceil() as i64;
    for i in first_y..=last_y {
        let mm = i as f64 * tick;
        let y = (place.oy + mm * place.zoom) as f32;
        let major = (mm / step).round() * step == mm;
        let w = if major { 8.0 } else { 4.0 };
        frame.stroke(&Path::line(Point::new(r - w, y), Point::new(r, y)), Stroke::default().with_color(ink));
        if major {
            frame.fill_text(Text { content: format!("{mm}"), position: Point::new(2.0, y + 2.0), color: ink, size: 10.0.into(), ..Text::default() });
        }
    }
    frame.fill_rectangle(Point::ORIGIN, Size::new(r, r), bg);
}

// --- Editing ---------------------------------------------------------------------------------

fn snap(v: f64, alt: bool) -> f64 {
    if alt { (v * 100.0).round() / 100.0 } else { (v / GRID_MM).round() * GRID_MM }
}

/// Zooms by `factor` around `at` (canvas pixels), or the label's centre.
pub fn zoom(app: &mut App, factor: f64, at: Option<Point>) {
    let p = app.placed.get();
    let (lw, lh) = app.ed.doc.size_mm();
    let (px, py) = at.map_or((p.ox + lw * p.zoom / 2.0, p.oy + lh * p.zoom / 2.0), |a| (f64::from(a.x), f64::from(a.y)));
    let z = (p.zoom * factor).clamp(0.5, 200.0);
    let k = z / p.zoom;
    (app.view.zoom, app.view.offset, app.view.fit) = (z, (px - (px - p.ox) * k, py - (py - p.oy) * k), false);
}

pub fn input(app: &mut App, input: Input) {
    match input {
        Input::Press { at, handle, tolerance, add } => begin(app, at, handle, tolerance, add),
        Input::Drag { at, alt, keep_ratio } => drag(app, at, alt, keep_ratio),
        Input::Release { alt } => end(app, alt),
        Input::Zoom { factor, at } => zoom(app, factor, Some(at)),
        Input::Pan(dx, dy) => {
            let p = app.placed.get();
            (app.view.zoom, app.view.offset, app.view.fit) = (p.zoom, (p.ox + dx, p.oy + dy), false);
        }
    }
}

fn begin(app: &mut App, (x, y): (f64, f64), handle: Option<Handle>, tolerance: f64, add: bool) {
    if app.ed.tool != Tool::Select {
        let start = (snap(x, !app.view.snap), snap(y, !app.view.snap));
        app.gesture = Gesture::Create { tool: app.ed.tool, start, now: start };
        return;
    }
    if let Some(handle) = handle
        && let Some(o) = app.ed.single().cloned()
    {
        app.gesture = Gesture::Resize { before: Box::new(app.ed.doc.clone()), original: Box::new(o), handle };
        return;
    }
    match app.ed.hit(x, y, tolerance) {
        Some(id) => {
            if add {
                if let Some(i) = app.ed.selection.iter().position(|s| *s == id) {
                    app.ed.selection.remove(i);
                    return;
                }
                app.ed.selection.push(id);
            } else if !app.ed.selection.contains(&id) {
                app.ed.selection = vec![id];
            }
            let origins = app.ed.selected().filter(|o| !o.locked).map(|o| (o.id, o.x, o.y)).collect();
            app.gesture = Gesture::Move { before: Box::new(app.ed.doc.clone()), start: (x, y), origins };
        }
        None => app.gesture = Gesture::Band { start: (x, y), now: (x, y), add },
    }
}

fn drag(app: &mut App, now: (f64, f64), alt: bool, keep_ratio: bool) {
    let alt = alt || !app.view.snap;
    match &mut app.gesture {
        Gesture::Create { now: n, .. } | Gesture::Band { now: n, .. } => *n = now,
        Gesture::Move { start, origins, .. } => {
            let (dx, dy) = (now.0 - start.0, now.1 - start.1);
            let Some(&(_, fx, fy)) = origins.first() else { return };
            let (sx, sy) = (snap(fx + dx, alt) - fx, snap(fy + dy, alt) - fy);
            for &(id, ox, oy) in origins.iter() {
                if let Some(o) = app.ed.doc.object_mut(id) {
                    o.x = ox + sx;
                    o.y = oy + sy;
                }
            }
            app.ed.revision = app.ed.revision.wrapping_add(1);
        }
        Gesture::Resize { original, handle, .. } => {
            let (o, handle) = ((**original).clone(), *handle);
            if let Some(target) = app.ed.doc.object_mut(o.id) {
                resize(target, &o, handle, now, alt, keep_ratio);
            }
            app.ed.revision = app.ed.revision.wrapping_add(1);
        }
        Gesture::None => {}
    }
}

/// Sets `target`'s frame from `o`'s with `handle` dragged to `now`.
fn resize(target: &mut Object, o: &Object, handle: Handle, now: (f64, f64), alt: bool, keep_ratio: bool) {
    let free = alt || o.rotation != 0.0;
    if matches!(handle, Handle::Start | Handle::End) {
        let (nx, ny) = (snap(now.0, free), snap(now.1, free));
        if handle == Handle::Start {
            let end = (o.x + o.w, o.y + o.h);
            (target.x, target.y, target.w, target.h) = (nx, ny, end.0 - nx, end.1 - ny);
        } else {
            (target.w, target.h) = (nx - o.x, ny - o.y);
        }
        return;
    }
    let (lx, ly) = to_local(o, now.0, now.1);
    let (lx, ly) = (snap(lx, free), snap(ly, free));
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
        let k = ((x1 - x0) / w).max((y1 - y0) / h);
        if matches!(handle, Handle::NW | Handle::SW) {
            x0 = x1 - w * k;
        } else {
            x1 = x0 + w * k;
        }
        if matches!(handle, Handle::NW | Handle::NE) {
            y0 = y1 - h * k;
        } else {
            y1 = y0 + h * k;
        }
    }
    (target.x, target.y, target.w, target.h) = (x0, y0, x1 - x0, y1 - y0);
}

fn end(app: &mut App, alt: bool) {
    let alt = alt || !app.view.snap;
    match std::mem::take(&mut app.gesture) {
        Gesture::Move { before, .. } => app.ed.commit_from("Move", *before),
        Gesture::Resize { before, .. } => app.ed.commit_from("Resize", *before),
        Gesture::Create { tool, start, now } => create(app, tool, start, (snap(now.0, alt), snap(now.1, alt))),
        Gesture::Band { start, now, add } => {
            let (x0, x1) = (start.0.min(now.0), start.0.max(now.0));
            let (y0, y1) = (start.1.min(now.1), start.1.max(now.1));
            let inside: Vec<ObjectId> = app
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
            if !add {
                app.ed.selection.clear();
            }
            for id in inside {
                if !app.ed.selection.contains(&id) {
                    app.ed.selection.push(id);
                }
            }
        }
        Gesture::None => {}
    }
}

fn create(app: &mut App, tool: Tool, start: (f64, f64), end: (f64, f64)) {
    if tool == Tool::Image {
        // The image file is picked first; it is placed at the click.
        app.place_image = Some(start);
        app.ed.tool = Tool::Select;
        return;
    }
    let Some(mut kind) = tool.new_kind() else { return };
    let band = app.ed.doc.profile.media.printable_width_mm();
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let frame = if tool == Tool::Line && (dx.abs() > 0.2 || dy.abs() > 0.2) {
        (start.0, start.1, dx, dy)
    } else if dx.abs() > 0.5 && dy.abs() > 0.5 {
        (start.0.min(end.0), start.1.min(end.1), dx.abs(), dy.abs())
    } else {
        let (w, h) = match &mut kind {
            ObjectKind::Text(t) => text_frame(app, t, band),
            ObjectKind::Line(_) => (15.0, 0.0),
            ObjectKind::Barcode(_) => ((band * 0.8).max(5.0), (band * 0.8).max(5.0)),
            _ => (10.0, (band * 0.5).max(2.0)),
        };
        (start.0, start.1, w, h)
    };
    app.ed.add_object(kind, frame);
    app.ed.tool = Tool::Select;
}

/// A new text object's frame for a single click: just around its text, with the font made
/// smaller when it would not fit across the printable band.
fn text_frame(app: &App, t: &mut TextObject, band: f64) -> (f64, f64) {
    const PAD: f64 = 0.4;
    let vertical = app.ed.doc.profile.orientation == Orientation::Vertical;
    let mut r = app.renderer.borrow_mut();
    let (w, h) = r.measure_text(t, &rlabels_render::no_values);
    let across = if vertical { w } else { h } + 2.0 * PAD;
    let room = (band * 0.8).max(1.0);
    if across > room {
        // Half-point steps, so the inspector shows a tidy size.
        t.font.size_pt = ((t.font.size_pt * room / across) * 2.0).floor().max(2.0) / 2.0;
    }
    let (w, h) = r.measure_text(t, &rlabels_render::no_values);
    (w + 2.0 * PAD, h + 2.0 * PAD)
}
