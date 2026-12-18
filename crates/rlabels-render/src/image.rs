//! Image objects: raster (PNG, JPEG, BMP, GIF, WebP) and SVG, decoded once and cached.

use crate::{Cache, cache_key};
use resvg::tiny_skia::{FilterQuality, Pixmap, PixmapPaint, PremultipliedColorU8, Transform};
use resvg::usvg;
use rlabels_model::{Asset, Fit, ImageObject, Monochrome};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct ImageCache {
    raster: Cache<Arc<Pixmap>>,
    svg: Cache<Arc<usvg::Tree>>,
    /// System fonts for text in SVGs, loaded the first time an SVG needs one.
    fonts: Option<usvg::FontdbResolver>,
}

fn is_svg(key: &str, bytes: &[u8]) -> bool {
    if key.to_ascii_lowercase().ends_with(".svg") {
        return true;
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
    let head = head.trim_start();
    head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg"))
}

/// The system fonts for SVG text. fontdb's generic families default to Arial, Times New Roman and
/// Courier New; where those are not installed (most Linux systems) SVG text in `sans-serif` etc.
/// would not render at all, so the generic families move to a common installed font.
fn svg_fonts() -> usvg::fontdb::Database {
    use usvg::fontdb::{Database, Family};
    let mut db = Database::new();
    db.load_system_fonts();
    let has = |db: &Database, name: &str| db.faces().any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)));
    let pick = |db: &Database, current: &str, wanted: &[&str]| -> Option<String> {
        if has(db, current) {
            return None;
        }
        wanted
            .iter()
            .find(|n| has(db, n))
            .map(|n| (*n).to_owned())
            .or_else(|| db.faces().next().and_then(|f| f.families.first().map(|(n, _)| n.clone())))
    };
    const SANS: &[&str] = &["DejaVu Sans", "Liberation Sans", "Noto Sans", "Arial", "Helvetica"];
    let sans = pick(&db, db.family_name(&Family::SansSerif), SANS);
    let serif = pick(&db, db.family_name(&Family::Serif), &["DejaVu Serif", "Liberation Serif", "Noto Serif", "Times New Roman"]);
    let mono = pick(&db, db.family_name(&Family::Monospace), &["DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono", "Courier New"]);
    let cursive = pick(&db, db.family_name(&Family::Cursive), SANS);
    let fantasy = pick(&db, db.family_name(&Family::Fantasy), SANS);
    if let Some(n) = sans {
        db.set_sans_serif_family(n);
    }
    if let Some(n) = serif {
        db.set_serif_family(n);
    }
    if let Some(n) = mono {
        db.set_monospace_family(n);
    }
    if let Some(n) = cursive {
        db.set_cursive_family(n);
    }
    if let Some(n) = fantasy {
        db.set_fantasy_family(n);
    }
    db
}

impl ImageCache {
    fn raster(&mut self, key: &str, asset: &Asset) -> Result<Arc<Pixmap>, String> {
        let k = cache_key(key, &asset.bytes);
        if let Some(p) = self.raster.get(&k) {
            return Ok(p.clone());
        }
        let img = ::image::load_from_memory(&asset.bytes).map_err(|e| format!("cannot read image {}: {e}", asset.file_name))?.to_rgba8();
        let (w, h) = img.dimensions();
        let mut px = Pixmap::new(w.max(1), h.max(1)).ok_or("image too large")?;
        for (dst, src) in px.pixels_mut().iter_mut().zip(img.pixels()) {
            let [r, g, b, a] = src.0;
            let pm = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
            *dst = PremultipliedColorU8::from_rgba(pm(r), pm(g), pm(b), a).unwrap_or(*dst);
        }
        let px = Arc::new(px);
        self.raster.insert(k, px.clone());
        Ok(px)
    }

    fn svg(&mut self, key: &str, asset: &Asset) -> Result<Arc<usvg::Tree>, String> {
        let k = cache_key(key, &asset.bytes);
        if let Some(t) = self.svg.get(&k) {
            return Ok(t.clone());
        }
        let fonts = self.fonts.get_or_insert_with(|| usvg::FontdbResolver::new(svg_fonts));
        let resolvers = usvg::Resolvers { font: fonts, ..usvg::Resolvers::default() };
        let tree = usvg::Tree::from_data(&asset.bytes, &usvg::Options::default(), &resolvers)
            .map_err(|e| format!("cannot read SVG {}: {e}", asset.file_name))?;
        let tree = Arc::new(tree);
        self.svg.insert(k, tree.clone());
        Ok(tree)
    }

    /// Draws the image into `px`, its frame.
    pub fn draw(&mut self, px: &mut Pixmap, key: &str, asset: &Asset, img: &ImageObject, mono: bool) -> Result<(), String> {
        let (fw, fh) = (px.width() as f32, px.height() as f32);
        if is_svg(key, &asset.bytes) {
            let tree = self.svg(key, asset)?;
            let (sw, sh) = (tree.size().width(), tree.size().height());
            let t = fit(img.fit, sw, sh, fw, fh);
            resvg::render(&tree, t, &mut px.as_mut());
        } else {
            let src = self.raster(key, asset)?;
            let (sw, sh) = (src.width() as f32, src.height() as f32);
            let t = fit(img.fit, sw, sh, fw, fh);
            let pp = PixmapPaint { quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
            px.draw_pixmap(0, 0, src.as_ref().as_ref(), &pp, t, None);
        }
        if mono {
            to_mono(px, img.monochrome);
        }
        Ok(())
    }
}

/// The transform that places a `sw x sh` source in a `fw x fh` frame.
fn fit(mode: Fit, sw: f32, sh: f32, fw: f32, fh: f32) -> Transform {
    let (sw, sh) = (sw.max(1e-3), sh.max(1e-3));
    let (sx, sy) = match mode {
        Fit::Stretch => (fw / sw, fh / sh),
        Fit::Contain => {
            let s = (fw / sw).min(fh / sh);
            (s, s)
        }
        Fit::Cover => {
            let s = (fw / sw).max(fh / sh);
            (s, s)
        }
    };
    let (dx, dy) = ((fw - sw * sx) / 2.0, (fh - sh * sy) / 2.0);
    Transform::from_translate(dx, dy).pre_scale(sx, sy)
}

/// Black dots where the image is dark over white tape, transparent elsewhere.
fn to_mono(px: &mut Pixmap, mode: Monochrome) {
    let (w, h) = (px.width() as usize, px.height() as usize);
    // Luma of the image composited over white, 0..=255.
    let mut lum: Vec<f32> = px
        .pixels()
        .iter()
        .map(|p| {
            let a = f32::from(p.alpha());
            let l = 0.299 * f32::from(p.red()) + 0.587 * f32::from(p.green()) + 0.114 * f32::from(p.blue());
            l + (255.0 - a)
        })
        .collect();
    let mut dark = vec![false; w * h];
    match mode {
        Monochrome::Threshold { level } => {
            for (d, l) in dark.iter_mut().zip(&lum) {
                *d = *l < f32::from(level);
            }
        }
        Monochrome::Dither => {
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let old = lum[i];
                    let on = old < 128.0;
                    dark[i] = on;
                    let err = old - if on { 0.0 } else { 255.0 };
                    if x + 1 < w {
                        lum[i + 1] += err * 7.0 / 16.0;
                    }
                    if y + 1 < h {
                        if x > 0 {
                            lum[i + w - 1] += err * 3.0 / 16.0;
                        }
                        lum[i + w] += err * 5.0 / 16.0;
                        if x + 1 < w {
                            lum[i + w + 1] += err / 16.0;
                        }
                    }
                }
            }
        }
    }
    let black = PremultipliedColorU8::from_rgba(0, 0, 0, 255);
    let clear = PremultipliedColorU8::from_rgba(0, 0, 0, 0);
    for (p, d) in px.pixels_mut().iter_mut().zip(dark) {
        if let (Some(b), Some(c)) = (black, clear) {
            *p = if d { b } else { c };
        }
    }
}
