//! The rlabels renderer. One pipeline draws the canvas preview (any resolution, colour) and the
//! printer raster (the head's resolution, black and white), so screen and print match.
//!
//! Built on tiny-skia (shapes, compositing), cosmic-text (shaping, line layout) and resvg (SVG
//! images), with rxing barcodes through `rlabels-barcode`.

mod barcode;
mod image;
mod print;
mod text;

pub use print::{PrintBitmap, print_bitmap};
pub use resvg::tiny_skia;

use rlabels_model::{Color, Document, Object, ObjectKind, ShapeStyle};
use std::collections::HashMap;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform};

/// How to draw a label.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderOptions {
    /// Pixels per inch.
    pub dpi: f64,
    /// Black and white for the printer: images are dithered or thresholded, barcode modules
    /// snap to whole pixels, and nothing marks errors.
    pub mono: bool,
    /// Fill the label with this colour first (the tape colour); `None` leaves it transparent.
    pub background: Option<Color>,
}

impl RenderOptions {
    /// Colour preview at `dpi` on white tape.
    pub fn preview(dpi: f64) -> Self {
        RenderOptions { dpi, mono: false, background: Some(Color::WHITE) }
    }

    /// Black and white at the printer's `dpi`.
    pub fn print(dpi: f64) -> Self {
        RenderOptions { dpi, mono: true, background: None }
    }
}

/// A problem met while rendering one object. The label is still drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderWarning {
    pub object: rlabels_model::ObjectId,
    pub message: String,
}

/// A rendered label.
pub struct Rendered {
    /// Premultiplied RGBA pixels.
    pub pixmap: Pixmap,
    /// Pixels per mm.
    pub scale: f64,
    pub warnings: Vec<RenderWarning>,
}

impl Rendered {
    /// The pixels as straight (not premultiplied) RGBA bytes.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixmap.data().len());
        for p in self.pixmap.pixels() {
            let c = p.demultiply();
            out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        out
    }

    /// The label as PNG bytes.
    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        let img = ::image::RgbaImage::from_raw(self.pixmap.width(), self.pixmap.height(), self.to_rgba()).ok_or("pixel buffer size mismatch")?;
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, ::image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    }
}

/// Placeholder values: merge fields and variables by name.
pub type Values<'a> = &'a dyn Fn(&str) -> Option<String>;

/// No values: placeholders stay as written.
pub fn no_values(_: &str) -> Option<String> {
    None
}

/// Draws labels. Keeps the font system and decoded images between calls; make one and reuse it.
pub struct Renderer {
    text: text::TextEngine,
    images: image::ImageCache,
}

impl Default for Renderer {
    fn default() -> Self {
        Renderer::new()
    }
}

impl Renderer {
    /// A renderer with the system's fonts.
    pub fn new() -> Self {
        Renderer { text: text::TextEngine::new(), images: image::ImageCache::default() }
    }

    /// A renderer with only `fonts` (font file bytes), for reproducible tests.
    pub fn with_fonts(fonts: Vec<Vec<u8>>) -> Self {
        Renderer { text: text::TextEngine::with_fonts(fonts), images: image::ImageCache::default() }
    }

    /// Installed font family names, sorted.
    pub fn font_families(&mut self) -> Vec<String> {
        self.text.families()
    }

    /// Renders the whole label of `doc` with placeholder `values`.
    pub fn render(&mut self, doc: &Document, values: Values<'_>, opts: RenderOptions) -> Rendered {
        let (w_mm, h_mm) = doc.size_mm();
        self.render_area(doc, values, opts, (0.0, 0.0, w_mm, h_mm))
    }

    /// Renders the part `(x, y, w, h)` of the label, in mm.
    pub fn render_area(&mut self, doc: &Document, values: Values<'_>, opts: RenderOptions, area: (f64, f64, f64, f64)) -> Rendered {
        let scale = opts.dpi / rlabels_model::MM_PER_INCH;
        let (ax, ay, aw, ah) = area;
        let wpx = ((aw * scale).round() as u32).clamp(1, 16384);
        let hpx = ((ah * scale).round() as u32).clamp(1, 16384);
        let mut pixmap = Pixmap::new(wpx, hpx).unwrap_or_else(tiny_pixmap);
        if let Some(bg) = opts.background {
            pixmap.fill(sk_color(bg));
        }
        let mut ctx =
            Ctx { scale, origin: (ax, ay), opts, warnings: Vec::new(), values, assets: &doc.assets, text: &mut self.text, images: &mut self.images };
        for o in doc.objects.iter().filter(|o| o.visible) {
            ctx.draw_object(&mut pixmap, o);
        }
        let warnings = ctx.warnings;
        Rendered { pixmap, scale, warnings }
    }

    /// Renders one object alone into a pixmap the size of its frame (for drag previews).
    pub fn render_object(&mut self, doc: &Document, object: &Object, values: Values<'_>, dpi: f64) -> Option<Pixmap> {
        let scale = dpi / rlabels_model::MM_PER_INCH;
        let (_, _, w, h) = object.frame();
        let mut ctx = Ctx {
            scale,
            origin: (0.0, 0.0),
            opts: RenderOptions::preview(dpi),
            warnings: Vec::new(),
            values,
            assets: &doc.assets,
            text: &mut self.text,
            images: &mut self.images,
        };
        let mut unrotated = object.clone();
        unrotated.rotation = 0.0;
        ctx.frame_pixmap(&unrotated, w, h)
    }

    /// The text of `object` after placeholders, measured: `(width, height)` in mm, for
    /// "fit frame to text".
    pub fn measure_text(&mut self, text: &rlabels_model::TextObject, values: Values<'_>) -> (f64, f64) {
        let s = rlabels_model::template::expand(&text.text, |n| values(n).map(Into::into));
        self.text.measure_mm(&s, text)
    }
}

fn tiny_pixmap() -> Pixmap {
    #[allow(clippy::expect_used)]
    Pixmap::new(1, 1).expect("1x1 pixmap")
}

pub(crate) fn sk_color(c: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a)
}

pub(crate) fn paint(c: Color, anti_alias: bool) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = anti_alias;
    p
}

struct Ctx<'a, 'v> {
    scale: f64,
    origin: (f64, f64),
    opts: RenderOptions,
    warnings: Vec<RenderWarning>,
    values: Values<'v>,
    assets: &'a std::collections::BTreeMap<String, rlabels_model::Asset>,
    text: &'a mut text::TextEngine,
    images: &'a mut image::ImageCache,
}

impl Ctx<'_, '_> {
    /// mm in label space to the target pixmap's transform: rotation about the object's centre.
    fn object_transform(&self, o: &Object) -> Transform {
        let (x, y, w, h) = o.frame();
        let s = self.scale as f32;
        let (ox, oy) = self.origin;
        Transform::from_scale(s, s).pre_translate(-(ox as f32), -(oy as f32)).pre_concat(Transform::from_rotate_at(
            o.rotation as f32,
            (x + w / 2.0) as f32,
            (y + h / 2.0) as f32,
        ))
    }

    fn expand(&self, text: &str) -> String {
        let values = self.values;
        rlabels_model::template::expand(text, |n| values(n).map(Into::into))
    }

    fn warn(&mut self, o: &Object, message: String) {
        self.warnings.push(RenderWarning { object: o.id, message });
    }

    fn draw_object(&mut self, target: &mut Pixmap, o: &Object) {
        match &o.kind {
            ObjectKind::Box(style) => self.draw_shape(target, o, style, false),
            ObjectKind::Ellipse(style) => self.draw_shape(target, o, style, true),
            ObjectKind::Line(line) => {
                let mut pb = PathBuilder::new();
                pb.move_to(o.x as f32, o.y as f32);
                pb.line_to((o.x + o.w) as f32, (o.y + o.h) as f32);
                if let Some(path) = pb.finish() {
                    let stroke = Stroke { width: line.stroke.width_mm.max(0.01) as f32, ..Stroke::default() };
                    let t = self.object_transform(o);
                    target.stroke_path(&path, &paint(line.stroke.color, true), &stroke, t, None);
                }
            }
            ObjectKind::Text(_) | ObjectKind::Image(_) | ObjectKind::Barcode(_) => {
                let (_, _, w, h) = o.frame();
                if let Some(frame) = self.frame_pixmap(o, w, h) {
                    let (x, y, _, _) = o.frame();
                    let quality = if self.opts.mono { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bilinear };
                    // The frame pixmap is in pixels: undo the mm scale for it.
                    let inv = 1.0 / self.scale as f32;
                    let t = self.object_transform(o).pre_translate(x as f32, y as f32).pre_scale(inv, inv);
                    let pp = PixmapPaint { quality, ..PixmapPaint::default() };
                    target.draw_pixmap(0, 0, frame.as_ref(), &pp, t, None);
                }
            }
        }
    }

    fn draw_shape(&mut self, target: &mut Pixmap, o: &Object, style: &ShapeStyle, ellipse: bool) {
        let (x, y, w, h) = o.frame();
        let Some(rect) = Rect::from_xywh(x as f32, y as f32, w.max(0.01) as f32, h.max(0.01) as f32) else {
            return;
        };
        let path = if ellipse {
            PathBuilder::from_oval(rect)
        } else if style.corner_radius_mm > 0.0 {
            rounded_rect(rect, style.corner_radius_mm as f32)
        } else {
            Some(PathBuilder::from_rect(rect))
        };
        let Some(path) = path else { return };
        let t = self.object_transform(o);
        if let Some(fill) = style.fill {
            target.fill_path(&path, &paint(fill, true), FillRule::Winding, t, None);
        }
        if let Some(stroke) = style.stroke {
            let s = Stroke { width: stroke.width_mm.max(0.01) as f32, ..Stroke::default() };
            target.stroke_path(&path, &paint(stroke.color, true), &s, t, None);
        }
    }

    /// The object drawn upright into a pixmap the size of its frame, in pixels.
    fn frame_pixmap(&mut self, o: &Object, w_mm: f64, h_mm: f64) -> Option<Pixmap> {
        let wpx = ((w_mm * self.scale).round() as u32).clamp(1, 8192);
        let hpx = ((h_mm * self.scale).round() as u32).clamp(1, 8192);
        let mut px = Pixmap::new(wpx, hpx)?;
        match &o.kind {
            ObjectKind::Text(t) => {
                let s = self.expand(&t.text);
                self.text.draw(&mut px, &s, t, self.scale);
            }
            ObjectKind::Image(img) => match self.assets.get(&img.asset) {
                Some(asset) => {
                    if let Err(e) = self.images.draw(&mut px, &img.asset, asset, img, self.opts.mono) {
                        self.warn(o, e);
                        self.mark_error(&mut px);
                    }
                }
                None => {
                    self.warn(o, format!("image {} is missing", img.asset));
                    self.mark_error(&mut px);
                }
            },
            ObjectKind::Barcode(b) => {
                let data = self.expand(&b.data);
                if let Err(e) = barcode::draw(&mut px, b, &data, self.opts.mono, self.text, self.scale) {
                    self.warn(o, e);
                    self.mark_error(&mut px);
                }
            }
            _ => return None,
        }
        Some(px)
    }

    /// A crossed red frame on the preview where an object could not be drawn.
    fn mark_error(&self, px: &mut Pixmap) {
        if self.opts.mono {
            return;
        }
        let (w, h) = (px.width() as f32, px.height() as f32);
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, 0.0);
        pb.line_to(w, h);
        pb.move_to(w, 0.0);
        pb.line_to(0.0, h);
        if let Some(r) = Rect::from_xywh(0.5, 0.5, (w - 1.0).max(0.5), (h - 1.0).max(0.5)) {
            pb.push_rect(r);
        }
        if let Some(path) = pb.finish() {
            let s = Stroke { width: 1.5, ..Stroke::default() };
            px.stroke_path(&path, &paint(Color::rgb(220, 30, 30), true), &s, Transform::identity(), None);
        }
    }
}

fn rounded_rect(r: Rect, radius: f32) -> Option<tiny_skia::Path> {
    let rad = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let k = 0.552_284_8 * rad;
    let (l, t, ri, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut pb = PathBuilder::new();
    pb.move_to(l + rad, t);
    pb.line_to(ri - rad, t);
    pb.cubic_to(ri - rad + k, t, ri, t + rad - k, ri, t + rad);
    pb.line_to(ri, b - rad);
    pb.cubic_to(ri, b - rad + k, ri - rad + k, b, ri - rad, b);
    pb.line_to(l + rad, b);
    pb.cubic_to(l + rad - k, b, l, b - rad + k, l, b - rad);
    pb.line_to(l, t + rad);
    pb.cubic_to(l, t + rad - k, l + rad - k, t, l + rad, t);
    pb.close();
    pb.finish()
}

/// Decoded-image cache key: the asset key and the identity of its bytes.
pub(crate) type CacheKey = (String, usize, usize);

pub(crate) fn cache_key(key: &str, bytes: &std::sync::Arc<[u8]>) -> CacheKey {
    (key.to_owned(), bytes.as_ptr() as usize, bytes.len())
}

pub(crate) type Cache<T> = HashMap<CacheKey, T>;

#[cfg(test)]
mod tests;
