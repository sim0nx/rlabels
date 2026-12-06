//! Barcode objects: modules from `rlabels-barcode` (quiet zone included), drawn to fill the frame. For the printer each
//! module is a whole number of dots, so codes stay readable at 180 dpi.

use crate::text::TextEngine;
use resvg::tiny_skia::{Pixmap, Rect, Transform};
use rlabels_model::{BarcodeObject, MM_PER_PT};

pub(crate) fn draw(px: &mut Pixmap, b: &BarcodeObject, data: &str, snap: bool, text: &mut TextEngine, scale: f64) -> Result<(), String> {
    let m = rlabels_barcode::encode(b.symbology, data, b.qr_ecc).map_err(|e| e.to_string())?;
    let (fw, fh) = (px.width() as f32, px.height() as f32);
    let paint = crate::paint(b.color, false);
    let snapf = |v: f32| if snap { v.floor() } else { v };

    if m.two_d {
        let aspect = m.row_aspect as f32;
        let module = snapf((fw / m.width as f32).min(fh / (m.height as f32 * aspect)));
        if module < 1.0 {
            return Err(format!("frame too small for this {} ({}x{} modules)", b.symbology.name(), m.width, m.height));
        }
        let (cw, ch) = (module * m.width as f32, module * aspect * m.height as f32);
        let (ox, oy) = (snapf((fw - cw) / 2.0), snapf((fh - ch) / 2.0));
        for y in 0..m.height {
            let mut x = 0;
            while x < m.width {
                if !m.get(x, y) {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < m.width && m.get(x, y) {
                    x += 1;
                }
                if let Some(r) =
                    Rect::from_xywh(ox + start as f32 * module, oy + y as f32 * module * aspect, (x - start) as f32 * module, module * aspect)
                {
                    px.fill_rect(r, &paint, Transform::identity(), None);
                }
            }
        }
        return Ok(());
    }

    // 1D: bars across the width, optional caption below.
    let caption_h = if b.show_text { (fh * 0.25).min((2.5 * scale) as f32).max(0.0) } else { 0.0 };
    let bar_h = fh - caption_h;
    let module = snapf(fw / m.width as f32);
    if module < 1.0 || bar_h < 1.0 {
        return Err(format!("frame too small for this {} ({} modules)", b.symbology.name(), m.width));
    }
    let cw = module * m.width as f32;
    let ox = snapf((fw - cw) / 2.0);
    let mut x = 0;
    while x < m.width {
        if !m.get(x, 0) {
            x += 1;
            continue;
        }
        let start = x;
        while x < m.width && m.get(x, 0) {
            x += 1;
        }
        if let Some(r) = Rect::from_xywh(ox + start as f32 * module, 0.0, (x - start) as f32 * module, bar_h) {
            px.fill_rect(r, &paint, Transform::identity(), None);
        }
    }
    if caption_h >= 3.0 {
        let size = (caption_h * 0.9).min((8.0 * MM_PER_PT * scale) as f32);
        text.draw_caption(px, rlabels_barcode::human_text(data), (0.0, bar_h, fw, caption_h), size, b.color);
    }
    Ok(())
}
