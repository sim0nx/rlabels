//! Label bitmaps to the printer's raster lines.

use rlabels_render::PrintBitmap;

/// The most raster lines rlabels sends for one label: the PT-E550W's limit (about 1 m at 180 dpi).
/// Used for every model until others' limits are known.
pub const MAX_LINES: usize = 7086;

/// One raster line per bitmap line, `head_dots / 8` bytes each, the printable band centred on
/// the head. Bit order as ptouch-print and ptouch-rs send it: head dot `p` is bit `p % 8` of byte
/// `len - 1 - p / 8`, and the band's last dot (the tape's bottom edge) is the lowest head dot.
pub fn pack_lines(bmp: &PrintBitmap, head_dots: u16) -> Vec<Vec<u8>> {
    let bytes = usize::from(head_dots / 8);
    let dots = usize::from(bmp.dots);
    let offset = (usize::from(head_dots) / 2).saturating_sub(dots / 2);
    (0..bmp.lines)
        .map(|line| {
            let mut out = vec![0u8; bytes];
            for i in 0..dots {
                // i counts from the band's bottom edge.
                let dot = (dots - 1 - i) as u16;
                if bmp.get(line, dot) {
                    let p = offset + i;
                    if p / 8 < bytes {
                        out[bytes - 1 - p / 8] |= 1 << (p % 8);
                    }
                }
            }
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_edges_land_where_ptouch_rs_puts_them() {
        // ptouch-rs' own test: a 70-dot band (12 mm on the PT-E550W), top dot of line 0 and bottom
        // dot of line 1.
        let mut bmp = PrintBitmap::new(2, 70);
        bmp.set(0, 0, true);
        bmp.set(1, 69, true);
        let lines = pack_lines(&bmp, 128);
        let mut top = vec![0; 16];
        top[3] = 4;
        let mut bottom = vec![0; 16];
        bottom[12] = 32;
        assert_eq!(lines, [top, bottom]);
    }
}
