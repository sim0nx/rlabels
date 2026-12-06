//! The black-and-white bitmap the printer gets: one line per dot step along the tape, one bit per
//! dot across the printable band.

use crate::{RenderOptions, RenderWarning, Renderer, Values};
use rlabels_model::{Document, Orientation};

/// A label as printer dots. `get(line, dot)`: `line` runs along the tape from the leading edge,
/// `dot` across the printable band from the tape's top edge (as the label is read when
/// horizontal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintBitmap {
    pub lines: u32,
    pub dots: u16,
    bits: Vec<bool>,
}

impl PrintBitmap {
    pub fn new(lines: u32, dots: u16) -> Self {
        PrintBitmap { lines, dots, bits: vec![false; lines as usize * usize::from(dots)] }
    }

    pub fn get(&self, line: u32, dot: u16) -> bool {
        line < self.lines && dot < self.dots && self.bits[line as usize * usize::from(self.dots) + usize::from(dot)]
    }

    pub fn set(&mut self, line: u32, dot: u16, on: bool) {
        if line < self.lines && dot < self.dots {
            self.bits[line as usize * usize::from(self.dots) + usize::from(dot)] = on;
        }
    }

    /// Number of dark dots.
    pub fn ink(&self) -> usize {
        self.bits.iter().filter(|b| **b).count()
    }

    /// The bitmap as a black-on-white PNG, the tape running left to right.
    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        let img = ::image::GrayImage::from_fn(self.lines.max(1), u32::from(self.dots.max(1)), |x, y| {
            ::image::Luma([if self.get(x, y as u16) { 0 } else { 255 }])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, ::image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    }
}

/// Renders `doc` with `values` for its media's head: the printable band only, black and white.
pub fn print_bitmap(renderer: &mut Renderer, doc: &Document, values: Values<'_>) -> (PrintBitmap, Vec<RenderWarning>) {
    let media = &doc.profile.media;
    let dpi = f64::from(media.dpi);
    let length = doc.length_mm();
    let area = doc.profile.printable_rect(length);
    let rendered = renderer.render_area(doc, values, RenderOptions::print(dpi), area);
    let px = &rendered.pixmap;
    let (w, h) = (px.width(), px.height());
    let dots = media.printable_dots;
    let horizontal = doc.profile.orientation == Orientation::Horizontal;
    let lines = if horizontal { w } else { h };
    let mut bmp = PrintBitmap::new(lines, dots);
    let pixels = px.pixels();
    for y in 0..h {
        for x in 0..w {
            let p = pixels[(y * w + x) as usize];
            // Premultiplied colour over white tape.
            let lum = 0.299 * f32::from(p.red()) + 0.587 * f32::from(p.green()) + 0.114 * f32::from(p.blue());
            let over_white = lum + 255.0 - f32::from(p.alpha());
            if over_white < 128.0 {
                let (line, dot) = if horizontal { (x, y as i64) } else { (y, i64::from(dots) - 1 - i64::from(x)) };
                if (0..i64::from(dots)).contains(&dot) {
                    bmp.set(line, dot as u16, true);
                }
            }
        }
    }
    (bmp, rendered.warnings)
}
