//! Text layout and drawing with cosmic-text.

use cosmic_text::{Align, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, UnderlineStyle, Weight, Wrap};
use resvg::tiny_skia::{Pixmap, PremultipliedColorU8};
use rlabels_model::{HAlign, MM_PER_PT, TextObject, VAlign};
use std::sync::Arc;

pub(crate) struct TextEngine {
    fs: FontSystem,
    cache: SwashCache,
}

impl TextEngine {
    pub fn new() -> Self {
        TextEngine { fs: FontSystem::new(), cache: SwashCache::new() }
    }

    pub fn with_fonts(fonts: Vec<Vec<u8>>) -> Self {
        let mut fs = FontSystem::new_with_fonts(fonts.into_iter().map(|b| cosmic_text::fontdb::Source::Binary(Arc::new(b))));
        let first = fs.db().faces().next().and_then(|f| f.families.first().map(|(n, _)| n.clone()));
        if let Some(name) = first {
            fs.db_mut().set_sans_serif_family(name);
        }
        TextEngine { fs, cache: SwashCache::new() }
    }

    pub fn families(&mut self) -> Vec<String> {
        let mut names: Vec<String> = self.fs.db().faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names
    }

    fn layout(&mut self, text: &str, t: &TextObject, size_px: f32, width: Option<f32>, wrap: bool) -> Buffer {
        let size_px = size_px.max(0.5);
        let line = size_px * 1.2 * (t.line_spacing.max(0.1) as f32);
        let mut buf = Buffer::new(&mut self.fs, Metrics::new(size_px, line));
        buf.set_size(width, None);
        buf.set_wrap(if wrap { Wrap::WordOrGlyph } else { Wrap::None });
        let family = if t.font.family.is_empty() { Family::SansSerif } else { Family::Name(&t.font.family) };
        let mut attrs = Attrs::new().family(family).weight(if t.font.bold { Weight::BOLD } else { Weight::NORMAL }).style(if t.font.italic {
            Style::Italic
        } else {
            Style::Normal
        });
        if t.font.underline {
            attrs = attrs.underline(UnderlineStyle::Single);
        }
        let align = match t.align {
            HAlign::Left => Align::Left,
            HAlign::Center => Align::Center,
            HAlign::Right => Align::Right,
        };
        buf.set_text(text, &attrs, Shaping::Advanced, Some(align));
        buf.shape_until_scroll(&mut self.fs, false);
        buf
    }

    /// `(width, height)` of the laid-out text in pixels.
    fn measure(buf: &Buffer) -> (f32, f32) {
        let mut w: f32 = 0.0;
        let mut h: f32 = 0.0;
        for run in buf.layout_runs() {
            w = w.max(run.line_w);
            h = h.max(run.line_top + run.line_height);
        }
        (w, h)
    }

    /// Draws `text` into `px` (the object's frame) at `scale` pixels per mm.
    pub fn draw(&mut self, px: &mut Pixmap, text: &str, t: &TextObject, scale: f64) {
        let (fw, fh) = (px.width() as f32, px.height() as f32);
        let mut size = (t.font.size_pt * MM_PER_PT * scale) as f32;
        let mut buf = self.layout(text, t, size, Some(fw), t.wrap);
        if t.auto_shrink {
            for _ in 0..60 {
                let (w, h) = Self::measure(&buf);
                if (w <= fw + 0.5 && h <= fh + 0.5) || size < 2.0 {
                    break;
                }
                size *= 0.93;
                buf = self.layout(text, t, size, Some(fw), t.wrap);
            }
        }
        let (_, th) = Self::measure(&buf);
        let dy = match t.valign {
            VAlign::Top => 0.0,
            VAlign::Middle => (fh - th) / 2.0,
            VAlign::Bottom => fh - th,
        }
        .round() as i32;
        let c = t.color;
        let color = cosmic_text::Color::rgba(c.r, c.g, c.b, c.a);
        let (pw, ph) = (px.width() as i32, px.height() as i32);
        let pixels = px.pixels_mut();
        buf.draw(&mut self.fs, &mut self.cache, color, |x, y, w, h, c| {
            let y = y + dy;
            let a = u32::from(c.a());
            if a == 0 {
                return;
            }
            for yy in y.max(0)..(y + h as i32).min(ph) {
                for xx in x.max(0)..(x + w as i32).min(pw) {
                    let i = (yy * pw + xx) as usize;
                    pixels[i] = over(pixels[i], c.r(), c.g(), c.b(), a);
                }
            }
        });
    }

    /// The natural size of `text` in mm (no wrapping).
    pub fn measure_mm(&mut self, text: &str, t: &TextObject) -> (f64, f64) {
        let scale = 20.0;
        let size = (t.font.size_pt * MM_PER_PT * scale) as f32;
        let buf = self.layout(text, t, size, None, false);
        let (w, h) = Self::measure(&buf);
        (f64::from(w) / scale, f64::from(h) / scale)
    }

    /// Draws one line of `text` centred in the box `(x, y, w, h)` of `px`, in black-ish `color`,
    /// at `size_px`. For barcode captions.
    pub fn draw_caption(&mut self, px: &mut Pixmap, text: &str, rect: (f32, f32, f32, f32), size_px: f32, color: rlabels_model::Color) {
        let t = TextObject {
            text: String::new(),
            font: rlabels_model::FontSpec { size_pt: 1.0, ..Default::default() },
            color,
            align: HAlign::Center,
            valign: VAlign::Middle,
            line_spacing: 1.0,
            wrap: false,
            auto_shrink: false,
        };
        let (x0, y0, w, h) = rect;
        let buf = self.layout(text, &t, size_px, Some(w), false);
        let (_, th) = Self::measure(&buf);
        let dy = (y0 + (h - th) / 2.0).round() as i32;
        let dx = x0.round() as i32;
        let (pw, ph) = (px.width() as i32, px.height() as i32);
        let pixels = px.pixels_mut();
        let mut buf = buf;
        let c = color;
        buf.draw(&mut self.fs, &mut self.cache, cosmic_text::Color::rgba(c.r, c.g, c.b, c.a), |x, y, w, h, c| {
            let (x, y) = (x + dx, y + dy);
            let a = u32::from(c.a());
            for yy in y.max(0)..(y + h as i32).min(ph) {
                for xx in x.max(0)..(x + w as i32).min(pw) {
                    let i = (yy * pw + xx) as usize;
                    pixels[i] = over(pixels[i], c.r(), c.g(), c.b(), a);
                }
            }
        });
    }
}

/// Source-over of a straight colour with alpha `a` (0..=255) onto a premultiplied pixel.
pub(crate) fn over(dst: PremultipliedColorU8, r: u8, g: u8, b: u8, a: u32) -> PremultipliedColorU8 {
    let inv = 255 - a;
    let blend = |s: u8, d: u8| ((u32::from(s) * a + u32::from(d) * inv + 127) / 255) as u8;
    let out_a = (a + (u32::from(dst.alpha()) * inv + 127) / 255).min(255) as u8;
    let (r, g, b) = (blend(r, dst.red()), blend(g, dst.green()), blend(b, dst.blue()));
    PremultipliedColorU8::from_rgba(r.min(out_a), g.min(out_a), b.min(out_a), out_a).unwrap_or(dst)
}
