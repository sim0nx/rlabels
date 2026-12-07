//! The open document and the edits the designer makes to it: selection, undo, clipboard, z-order,
//! alignment. No UI code here.

use rlabels_model::{BarcodeObject, Document, History, LineObject, Object, ObjectId, ObjectKind, Orientation, ShapeStyle, Symbology, TextObject};
use std::path::PathBuf;

/// The creation tools and the selection tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Text,
    Box,
    Ellipse,
    Line,
    Barcode,
    Image,
}

impl Tool {
    pub const ALL: [Tool; 7] = [Tool::Select, Tool::Text, Tool::Box, Tool::Ellipse, Tool::Line, Tool::Barcode, Tool::Image];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Text => "Text",
            Tool::Box => "Box",
            Tool::Ellipse => "Ellipse",
            Tool::Line => "Line",
            Tool::Barcode => "Code",
            Tool::Image => "Image",
        }
    }

    /// The object a creation tool makes, without its frame.
    pub fn new_kind(self) -> Option<ObjectKind> {
        Some(match self {
            Tool::Select | Tool::Image => return None,
            Tool::Text => ObjectKind::Text(TextObject::default()),
            Tool::Box => ObjectKind::Box(ShapeStyle::default()),
            Tool::Ellipse => ObjectKind::Ellipse(ShapeStyle::default()),
            Tool::Line => ObjectKind::Line(LineObject::default()),
            Tool::Barcode => ObjectKind::Barcode(BarcodeObject::new(Symbology::Qr, "rlabels")),
        })
    }
}

/// A position on one axis of the print area: its start, centre or end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Center,
    End,
}

impl Anchor {
    pub const ALL: [Anchor; 3] = [Anchor::Start, Anchor::Center, Anchor::End];

    /// The shift that puts the span `lo..hi` at this anchor of `a0..a1`.
    fn shift(self, (lo, hi): (f64, f64), (a0, a1): (f64, f64)) -> f64 {
        match self {
            Anchor::Start => a0 - lo,
            Anchor::Center => (a0 + a1) / 2.0 - (lo + hi) / 2.0,
            Anchor::End => a1 - hi,
        }
    }
}

/// How selected objects line up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    HCenter,
    Right,
    Top,
    VCenter,
    Bottom,
}

/// The open document with its file, selection and history.
pub struct Editor {
    pub doc: Document,
    pub path: Option<PathBuf>,
    pub history: History,
    pub selection: Vec<ObjectId>,
    pub tool: Tool,
    /// Changes whenever the document changes, so views know to redraw.
    pub revision: u64,
    clipboard: Vec<Object>,
    paste_count: u32,
}

impl Editor {
    pub fn new(doc: Document, path: Option<PathBuf>) -> Self {
        Editor {
            doc,
            path,
            history: History::default(),
            selection: Vec::new(),
            tool: Tool::Select,
            revision: 1,
            clipboard: Vec::new(),
            paste_count: 0,
        }
    }

    /// The window title's document name.
    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            None => "Untitled".into(),
        }
    }

    /// Makes an edit named `label` as one undo step.
    pub fn edit(&mut self, label: &str, f: impl FnOnce(&mut Document)) {
        let before = self.doc.clone();
        f(&mut self.doc);
        if self.doc != before {
            self.history.record(label, before);
            self.touch();
        }
    }

    /// Makes an edit that merges with the edits before it under `key` (typing, dragging).
    pub fn edit_merged(&mut self, label: &str, key: &str, f: impl FnOnce(&mut Document)) {
        let before = self.doc.clone();
        f(&mut self.doc);
        if self.doc != before {
            self.history.record_merged(label, key, before);
            self.touch();
        }
    }

    /// Records `before` as the state an edit made outside `edit` started from (a canvas drag).
    pub fn commit_from(&mut self, label: &str, before: Document) {
        if self.doc != before {
            self.history.record(label, before);
            self.touch();
        }
    }

    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        let doc = &self.doc;
        self.selection.retain(|id| doc.object(*id).is_some());
    }

    pub fn undo(&mut self) {
        if self.history.undo(&mut self.doc) {
            self.touch();
        }
    }

    pub fn redo(&mut self) {
        if self.history.redo(&mut self.doc) {
            self.touch();
        }
    }

    pub fn selected(&self) -> impl Iterator<Item = &Object> {
        self.doc.objects.iter().filter(|o| self.selection.contains(&o.id))
    }

    /// The one selected object.
    pub fn single(&self) -> Option<&Object> {
        match self.selection.as_slice() {
            [id] => self.doc.object(*id),
            _ => None,
        }
    }

    /// Adds `kind` in the frame and selects it.
    pub fn add_object(&mut self, kind: ObjectKind, frame: (f64, f64, f64, f64)) -> ObjectId {
        let mut id = ObjectId(0);
        self.edit("Add object", |doc| {
            id = doc.alloc_id();
            doc.objects.push(Object::new(id, frame.0, frame.1, frame.2, frame.3, kind));
        });
        self.selection = vec![id];
        id
    }

    pub fn delete_selection(&mut self) {
        let sel = self.selection.clone();
        self.edit("Delete", |doc| {
            doc.objects.retain(|o| !sel.contains(&o.id) || o.locked);
            doc.prune_assets();
        });
    }

    pub fn select_all(&mut self) {
        self.selection = self.doc.objects.iter().filter(|o| o.visible && !o.locked).map(|o| o.id).collect();
    }

    pub fn copy(&mut self) {
        self.clipboard = self.selected().cloned().collect();
        self.paste_count = 0;
    }

    pub fn cut(&mut self) {
        self.copy();
        self.delete_selection();
    }

    /// Pastes the clipboard, offset a little more each time.
    pub fn paste(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        self.paste_count += 1;
        let offset = 1.0 * f64::from(self.paste_count);
        let items = self.clipboard.clone();
        let mut ids = Vec::new();
        self.edit("Paste", |doc| {
            for mut o in items {
                o.id = doc.alloc_id();
                o.x += offset;
                o.y += offset;
                o.locked = false;
                ids.push(o.id);
                doc.objects.push(o);
            }
        });
        self.selection = ids;
    }

    pub fn duplicate(&mut self) {
        self.copy();
        self.paste();
    }

    /// Moves the selection by `(dx, dy)` mm.
    pub fn nudge(&mut self, dx: f64, dy: f64) {
        let sel = self.selection.clone();
        self.edit_merged("Move", "nudge", |doc| {
            for o in doc.objects.iter_mut().filter(|o| sel.contains(&o.id) && !o.locked) {
                o.x += dx;
                o.y += dy;
            }
        });
    }

    /// Raises (`up`) or lowers the selection one step, or to the top/bottom with `all`.
    pub fn restack(&mut self, up: bool, all: bool) {
        let sel = self.selection.clone();
        self.edit(if up { "Raise" } else { "Lower" }, |doc| {
            let objs = &mut doc.objects;
            if all {
                let (picked, rest): (Vec<Object>, Vec<Object>) = std::mem::take(objs).into_iter().partition(|o| sel.contains(&o.id));
                *objs = if up { rest.into_iter().chain(picked).collect() } else { picked.into_iter().chain(rest).collect() };
                return;
            }
            let n = objs.len();
            if up {
                for i in (0..n.saturating_sub(1)).rev() {
                    if sel.contains(&objs[i].id) && !sel.contains(&objs[i + 1].id) {
                        objs.swap(i, i + 1);
                    }
                }
            } else {
                for i in 1..n {
                    if sel.contains(&objs[i].id) && !sel.contains(&objs[i - 1].id) {
                        objs.swap(i, i - 1);
                    }
                }
            }
        });
    }

    /// Lines the selection up; a single object lines up with the label.
    pub fn align(&mut self, how: Align) {
        let sel = self.selection.clone();
        if sel.is_empty() {
            return;
        }
        let (lw, lh) = self.doc.size_mm();
        self.edit("Align", |doc| {
            let bounds: Vec<(f64, f64, f64, f64)> = doc.objects.iter().filter(|o| sel.contains(&o.id)).map(Object::bounds).collect();
            let target = if bounds.len() == 1 {
                (0.0, 0.0, lw, lh)
            } else {
                bounds.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
            };
            for o in doc.objects.iter_mut().filter(|o| sel.contains(&o.id) && !o.locked) {
                let (x0, y0, x1, y1) = o.bounds();
                let (dx, dy) = match how {
                    Align::Left => (target.0 - x0, 0.0),
                    Align::HCenter => ((target.0 + target.2) / 2.0 - (x0 + x1) / 2.0, 0.0),
                    Align::Right => (target.2 - x1, 0.0),
                    Align::Top => (0.0, target.1 - y0),
                    Align::VCenter => (0.0, (target.1 + target.3) / 2.0 - (y0 + y1) / 2.0),
                    Align::Bottom => (0.0, target.3 - y1),
                };
                o.x += dx;
                o.y += dy;
            }
        });
    }

    /// Moves the selection, as one block, to a corner, an edge or the centre of the print area
    /// (the printable band across the tape, the label length along it). `x` and `y` are on the
    /// design axes; `None` leaves that axis alone.
    pub fn place(&mut self, x: Option<Anchor>, y: Option<Anchor>) {
        let sel = self.selection.clone();
        let movable: Vec<(f64, f64, f64, f64)> = self.doc.objects.iter().filter(|o| sel.contains(&o.id) && !o.locked).map(Object::bounds).collect();
        if movable.is_empty() {
            return;
        }
        let b = movable.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
        let (ax0, ay0, ax1, ay1) = self.doc.print_area();
        let dx = x.map_or(0.0, |a| a.shift((b.0, b.2), (ax0, ax1)));
        let dy = y.map_or(0.0, |a| a.shift((b.1, b.3), (ay0, ay1)));
        self.edit("Place in the print area", |doc| {
            for o in doc.objects.iter_mut().filter(|o| sel.contains(&o.id) && !o.locked) {
                o.x += dx;
                o.y += dy;
            }
        });
    }

    /// Resizes each selected object to span the printable band across the tape, then moves it to
    /// the band's start. 2D codes and images keep their aspect ratio; other objects stretch along
    /// the band only (rotated ones by a multiple of 90 degrees; others scale evenly).
    pub fn fill_tape_width(&mut self) {
        let sel = self.selection.clone();
        if sel.is_empty() {
            return;
        }
        let (b0, b1) = self.doc.band();
        let band = b1 - b0;
        let across_x = self.doc.profile.orientation == Orientation::Vertical;
        self.edit("Fill the tape width", |doc| {
            for o in doc.objects.iter_mut().filter(|o| sel.contains(&o.id) && !o.locked) {
                let (x0, y0, x1, y1) = o.bounds();
                let extent = if across_x { x1 - x0 } else { y1 - y0 };
                if extent < 1e-6 {
                    continue;
                }
                let k = band / extent;
                let keep_ratio = match &o.kind {
                    ObjectKind::Barcode(b) => b.symbology.is_2d(),
                    ObjectKind::Image(_) => true,
                    _ => false,
                };
                let rot = o.rotation.rem_euclid(360.0);
                let quarter = (rot / 90.0).round();
                let square = (rot - quarter * 90.0).abs() < 1e-6;
                // Which frame side runs across the tape, for square rotations.
                let turned = quarter as i64 % 2 == 1;
                let (cx, cy) = (o.x + o.w / 2.0, o.y + o.h / 2.0);
                if keep_ratio || !square {
                    o.w *= k;
                    o.h *= k;
                } else if across_x != turned {
                    o.w *= k;
                } else {
                    o.h *= k;
                }
                // Scale about the centre so rotated frames stay put, then move to the band start.
                o.x = cx - o.w / 2.0;
                o.y = cy - o.h / 2.0;
                let (x0, y0, _, _) = o.bounds();
                if across_x {
                    o.x += b0 - x0;
                } else {
                    o.y += b0 - y0;
                }
            }
        });
    }

    /// Spreads three or more selected objects evenly, horizontally or vertically.
    pub fn distribute(&mut self, horizontal: bool) {
        let sel = self.selection.clone();
        if sel.len() < 3 {
            return;
        }
        self.edit("Distribute", |doc| {
            let mut items: Vec<(ObjectId, f64, f64)> = doc
                .objects
                .iter()
                .filter(|o| sel.contains(&o.id))
                .map(|o| {
                    let (x0, y0, x1, y1) = o.bounds();
                    if horizontal { (o.id, x0, x1 - x0) } else { (o.id, y0, y1 - y0) }
                })
                .collect();
            items.sort_by(|a, b| a.1.total_cmp(&b.1));
            let (Some(first), Some(last)) = (items.first(), items.last()) else {
                return;
            };
            let span = last.1 + last.2 - first.1;
            let total: f64 = items.iter().map(|i| i.2).sum();
            let gap = (span - total) / (items.len() - 1) as f64;
            let mut pos = first.1;
            for (id, start, size) in items {
                let d = pos - start;
                if let Some(o) = doc.object_mut(id)
                    && !o.locked
                {
                    if horizontal { o.x += d } else { o.y += d }
                }
                pos += size + gap;
            }
        });
    }

    /// The topmost visible, unlocked object whose frame holds `(x, y)` (mm).
    pub fn hit(&self, x: f64, y: f64, tolerance: f64) -> Option<ObjectId> {
        self.doc.objects.iter().rev().filter(|o| o.visible && !o.locked).find(|o| hit_object(o, x, y, tolerance)).map(|o| o.id)
    }
}

/// Whether `(x, y)` is on `o`: inside its rotated frame, or near a line.
pub fn hit_object(o: &Object, x: f64, y: f64, tol: f64) -> bool {
    if let ObjectKind::Line(_) = o.kind {
        let (ax, ay, bx, by) = (o.x, o.y, o.x + o.w, o.y + o.h);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = dx * dx + dy * dy;
        let t = if len2 == 0.0 { 0.0 } else { (((x - ax) * dx + (y - ay) * dy) / len2).clamp(0.0, 1.0) };
        let (px, py) = (ax + t * dx, ay + t * dy);
        return ((x - px).powi(2) + (y - py).powi(2)).sqrt() <= tol.max(0.5);
    }
    let (lx, ly) = to_local(o, x, y);
    let (fx, fy, fw, fh) = o.frame();
    lx >= fx - tol && lx <= fx + fw + tol && ly >= fy - tol && ly <= fy + fh + tol
}

/// `(x, y)` in `o`'s unrotated frame space.
pub fn to_local(o: &Object, x: f64, y: f64) -> (f64, f64) {
    if o.rotation == 0.0 {
        return (x, y);
    }
    let (fx, fy, fw, fh) = o.frame();
    let (cx, cy) = (fx + fw / 2.0, fy + fh / 2.0);
    let (s, c) = (-o.rotation).to_radians().sin_cos();
    let (dx, dy) = (x - cx, y - cy);
    (cx + dx * c - dy * s, cy + dx * s + dy * c)
}

/// A point of `o`'s unrotated frame space in label space.
pub fn to_label(o: &Object, x: f64, y: f64) -> (f64, f64) {
    if o.rotation == 0.0 {
        return (x, y);
    }
    let (fx, fy, fw, fh) = o.frame();
    let (cx, cy) = (fx + fw / 2.0, fy + fh / 2.0);
    let (s, c) = o.rotation.to_radians().sin_cos();
    let (dx, dy) = (x - cx, y - cy);
    (cx + dx * c - dy * s, cy + dx * s + dy * c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_with(n: usize) -> Editor {
        let mut e = Editor::new(Document::default(), None);
        for i in 0..n {
            e.add_object(ObjectKind::Box(ShapeStyle::default()), (i as f64 * 10.0, 1.0, 5.0, 5.0));
        }
        e
    }

    #[test]
    fn add_undo_redo() {
        let mut e = editor_with(2);
        assert_eq!(e.doc.objects.len(), 2);
        e.undo();
        assert_eq!(e.doc.objects.len(), 1);
        assert!(e.selection.is_empty(), "the undone object is no longer selected");
        e.redo();
        assert_eq!(e.doc.objects.len(), 2);
    }

    #[test]
    fn paste_offsets_and_reids() {
        let mut e = editor_with(1);
        e.duplicate();
        assert_eq!(e.doc.objects.len(), 2);
        assert_ne!(e.doc.objects[0].id, e.doc.objects[1].id);
        assert_eq!(e.doc.objects[1].x, e.doc.objects[0].x + 1.0);
    }

    #[test]
    fn restack_moves_one_step_or_to_the_end() {
        let mut e = editor_with(3);
        let ids: Vec<_> = e.doc.objects.iter().map(|o| o.id).collect();
        e.selection = vec![ids[0]];
        e.restack(true, false);
        assert_eq!(e.doc.objects.iter().map(|o| o.id).collect::<Vec<_>>(), [ids[1], ids[0], ids[2]]);
        e.restack(true, true);
        assert_eq!(e.doc.objects.last().map(|o| o.id), Some(ids[0]));
        e.restack(false, true);
        assert_eq!(e.doc.objects.first().map(|o| o.id), Some(ids[0]));
    }

    #[test]
    fn align_and_distribute() {
        let mut e = editor_with(3);
        e.doc.objects[1].x = 12.0;
        e.select_all();
        e.distribute(true);
        let xs: Vec<f64> = e.doc.objects.iter().map(|o| o.x).collect();
        assert_eq!(xs, [0.0, 10.0, 20.0]);
        e.align(Align::Top);
        e.doc.objects[2].y = 3.0;
        e.align(Align::Top);
        assert!(e.doc.objects.iter().all(|o| o.y == 1.0));
    }

    #[test]
    fn hits_rotated_objects_and_lines() {
        let mut o = Object::new(ObjectId(1), 0.0, 0.0, 10.0, 2.0, ObjectKind::Box(ShapeStyle::default()));
        assert!(hit_object(&o, 9.0, 1.0, 0.0));
        o.rotation = 90.0;
        assert!(!hit_object(&o, 9.0, 1.0, 0.0));
        assert!(hit_object(&o, 5.0, 4.5, 0.0));
        let l = Object::new(ObjectId(2), 0.0, 0.0, 10.0, 10.0, ObjectKind::Line(LineObject::default()));
        assert!(hit_object(&l, 5.0, 5.2, 0.5));
        assert!(!hit_object(&l, 5.0, 8.0, 0.5));
    }

    #[test]
    fn tape_alignment_and_fill() {
        let mut e = Editor::new(Document::default(), None);
        let (b0, b1) = e.doc.band();
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let id = e.add_object(ObjectKind::Box(ShapeStyle::default()), (0.0, 2.0, 4.0, 3.0));
        e.place(Some(Anchor::End), None);
        assert!(close(e.doc.objects[0].x + 4.0, b1) && close(e.doc.objects[0].y, 2.0));
        e.place(Some(Anchor::Center), None);
        assert!(close(e.doc.objects[0].x + 2.0, (b0 + b1) / 2.0));
        let (_, ay0, _, ay1) = e.doc.print_area();
        e.place(Some(Anchor::Start), Some(Anchor::End));
        assert!(close(e.doc.objects[0].x, b0) && close(e.doc.objects[0].y + 3.0, ay1));
        e.place(None, Some(Anchor::Start));
        assert!(close(e.doc.objects[0].y, ay0));
        e.fill_tape_width();
        let o = e.doc.object(id).expect("box");
        assert!(close(o.x, b0) && close(o.w, b1 - b0) && close(o.h, 3.0));
        assert!(!e.doc.outside_print_area(o));

        // A 2D code keeps its square; a box turned 90 degrees stretches its height.
        let qr = e.add_object(ObjectKind::Barcode(BarcodeObject::new(Symbology::Qr, "x")), (0.0, 8.0, 4.0, 4.0));
        e.fill_tape_width();
        let o = e.doc.object(qr).expect("qr");
        assert!(close(o.w, b1 - b0) && close(o.h, b1 - b0));
        let turned = e.add_object(ObjectKind::Box(ShapeStyle::default()), (0.0, 20.0, 2.0, 5.0));
        e.doc.object_mut(turned).expect("box").rotation = 90.0;
        e.fill_tape_width();
        let o = e.doc.object(turned).expect("box");
        assert!(close(o.h, b1 - b0) && close(o.w, 2.0));
        let (x0, _, x1, _) = o.bounds();
        assert!(close(x0, b0) && close(x1, b1));

        // Horizontal labels: the band runs along y.
        e.doc.profile.orientation = Orientation::Horizontal;
        e.selection = vec![id];
        let (b0, _) = e.doc.band();
        e.place(None, Some(Anchor::Start));
        assert!(close(e.doc.object(id).expect("box").y, b0));
    }
}
