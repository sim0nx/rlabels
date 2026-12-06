//! Barcode and 2D code generation for rlabels. Turns a symbology and data into a grid of modules;
//! drawing them at whole printer dots is the renderer's job.

use rlabels_model::{QrEcc, Symbology};
use rxing::{BarcodeFormat, EncodeHintValue, EncodeHints, MultiFormatWriter, Writer};

/// Why a code could not be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BarcodeError {
    #[error("no data to encode")]
    Empty,
    #[error("{symbology} cannot encode {data:?}: {reason}")]
    Invalid { symbology: &'static str, data: String, reason: String },
}

/// The modules of a code: `true` is a dark module. 1D codes have one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modules {
    pub width: u32,
    pub height: u32,
    bits: Vec<bool>,
    /// The code is stacked or a matrix; 1D codes stretch their single row to the frame height.
    pub two_d: bool,
    /// For 2D codes, the height of one module relative to its width (PDF417 rows are tall).
    pub row_aspect: u32,
}

impl Modules {
    pub fn get(&self, x: u32, y: u32) -> bool {
        x < self.width && y < self.height && self.bits[(y * self.width + x) as usize]
    }

    /// The modules with `q` light modules added left and right, and for 2D codes also above and
    /// below.
    fn padded(&self, q: u32) -> Modules {
        let qy = if self.two_d { q } else { 0 };
        let (w, h) = (self.width + 2 * q, self.height + 2 * qy);
        let mut bits = vec![false; (w * h) as usize];
        for y in 0..self.height {
            for x in 0..self.width {
                bits[((y + qy) * w + x + q) as usize] = self.get(x, y);
            }
        }
        Modules { width: w, height: h, bits, two_d: self.two_d, row_aspect: self.row_aspect }
    }
}

/// The blank margin a scanner needs on each side, in modules, as the symbology standards ask:
/// 1D codes need it left and right, 2D codes all around.
pub fn quiet_zone(symbology: Symbology) -> u32 {
    match symbology {
        Symbology::Qr => 4,
        Symbology::DataMatrix | Symbology::Aztec => 1,
        Symbology::Pdf417 => 2,
        Symbology::Ean13 => 11,
        Symbology::Ean8 => 7,
        Symbology::UpcA | Symbology::UpcE => 9,
        Symbology::Code128 | Symbology::Code39 | Symbology::Code93 | Symbology::Itf | Symbology::Codabar => 10,
    }
}

/// Encodes `data` as `symbology`. The modules always include the symbology's quiet zone
/// ([`quiet_zone`]) as light modules around the code, so a code drawn to fill its frame keeps the
/// margin scanners need inside the frame.
pub fn encode(symbology: Symbology, data: &str, ecc: QrEcc) -> Result<Modules, BarcodeError> {
    let tight = encode_tight(symbology, data, ecc)?;
    Ok(tight.padded(quiet_zone(symbology)))
}

/// The code without any margin: its first and last columns hold dark modules.
fn encode_tight(symbology: Symbology, data: &str, ecc: QrEcc) -> Result<Modules, BarcodeError> {
    if data.is_empty() {
        return Err(BarcodeError::Empty);
    }
    let format = format_of(symbology);
    // The writers' own margins differ by symbology; ask for none and add the standard one after.
    let mut hints = EncodeHints::default().with(EncodeHintValue::CharacterSet("UTF-8".into())).with(EncodeHintValue::Margin("0".into()));
    if symbology == Symbology::Qr {
        let level = match ecc {
            QrEcc::L => "L",
            QrEcc::M => "M",
            QrEcc::Q => "Q",
            QrEcc::H => "H",
        };
        hints = hints.with(EncodeHintValue::ErrorCorrection(level.into()));
    }
    let invalid = |reason: String| BarcodeError::Invalid { symbology: symbology.name(), data: data.to_owned(), reason };
    // rxing panics on some malformed inputs; contain it so a bad merge record cannot take the
    // app down.
    let matrix = std::panic::catch_unwind(|| MultiFormatWriter.encode_with_hints(data, &format, 0, 0, &hints))
        .map_err(|_| invalid("the encoder rejected the data".into()))?
        .map_err(|e| invalid(e.to_string()))?;

    let (w, h) = (matrix.width(), matrix.height());
    if w == 0 || h == 0 {
        return Err(invalid("empty symbol".into()));
    }
    if !symbology.is_2d() {
        // 1D writers repeat one row; keep the first.
        let bits = (0..w).map(|x| matrix.get(x, 0)).collect();
        return Ok(Modules { width: w, height: 1, bits, two_d: false, row_aspect: 1 });
    }
    // PDF417 comes with rows already scaled to its aspect; fold them back to one row each.
    let row_aspect = if symbology == Symbology::Pdf417 { pdf417_row_height(&matrix, w, h) } else { 1 };
    let rows = h / row_aspect;
    let mut bits = Vec::with_capacity((w * rows) as usize);
    for y in 0..rows {
        for x in 0..w {
            bits.push(matrix.get(x, y * row_aspect));
        }
    }
    Ok(Modules { width: w, height: rows, bits, two_d: true, row_aspect })
}

/// The text printed under a 1D code: the data as given.
pub fn human_text(data: &str) -> &str {
    data
}

fn format_of(s: Symbology) -> BarcodeFormat {
    match s {
        Symbology::Qr => BarcodeFormat::QR_CODE,
        Symbology::DataMatrix => BarcodeFormat::DATA_MATRIX,
        Symbology::Aztec => BarcodeFormat::AZTEC,
        Symbology::Pdf417 => BarcodeFormat::PDF_417,
        Symbology::Code128 => BarcodeFormat::CODE_128,
        Symbology::Code39 => BarcodeFormat::CODE_39,
        Symbology::Code93 => BarcodeFormat::CODE_93,
        Symbology::Ean13 => BarcodeFormat::EAN_13,
        Symbology::Ean8 => BarcodeFormat::EAN_8,
        Symbology::UpcA => BarcodeFormat::UPC_A,
        Symbology::UpcE => BarcodeFormat::UPC_E,
        Symbology::Itf => BarcodeFormat::ITF,
        Symbology::Codabar => BarcodeFormat::CODABAR,
    }
}

/// The run length of identical rows at the top of a PDF417 matrix: its row scale.
fn pdf417_row_height(m: &rxing::common::BitMatrix, w: u32, h: u32) -> u32 {
    let same = |a: u32, b: u32| (0..w).all(|x| m.get(x, a) == m.get(x, b));
    let mut n = 1;
    while n < h && same(0, n) {
        n += 1;
    }
    if h.is_multiple_of(n) { n } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_symbology_encodes_with_its_quiet_zone() {
        let samples = [
            (Symbology::Qr, "https://example.com/Grüße"),
            (Symbology::DataMatrix, "ABC-123"),
            (Symbology::Aztec, "ABC-123"),
            (Symbology::Pdf417, "ABC-123"),
            (Symbology::Code128, "ABC-123"),
            (Symbology::Code39, "ABC-123"),
            (Symbology::Code93, "ABC-123"),
            (Symbology::Ean13, "5901234123457"),
            (Symbology::Ean8, "96385074"),
            (Symbology::UpcA, "036000291452"),
            (Symbology::UpcE, "01234565"),
            (Symbology::Itf, "12345678"),
            (Symbology::Codabar, "A123456B"),
        ];
        for (s, data) in samples {
            let m = encode(s, data, QrEcc::M).unwrap_or_else(|e| panic!("{s:?}: {e}"));
            assert_eq!(m.two_d, s.is_2d());
            let q = quiet_zone(s);
            let dark_col = |x: u32| (0..m.height).any(|y| m.get(x, y));
            // Exactly `q` light columns on each side, then the code.
            assert!((0..q).all(|x| !dark_col(x) && !dark_col(m.width - 1 - x)), "{s:?} quiet zone");
            assert!(dark_col(q) && dark_col(m.width - 1 - q), "{s:?} code starts after the quiet zone");
            if s.is_2d() {
                let dark_row = |y: u32| (0..m.width).any(|x| m.get(x, y));
                assert!((0..q).all(|y| !dark_row(y) && !dark_row(m.height - 1 - y)), "{s:?} rows");
            }
        }
    }

    #[test]
    fn qr_has_four_modules_all_around() {
        let m = encode(Symbology::Qr, "hello", QrEcc::M).expect("qr");
        assert_eq!((m.width, m.height), (29, 29));
    }

    #[test]
    fn invalid_data_is_an_error() {
        assert!(matches!(encode(Symbology::Ean13, "12AB", QrEcc::M), Err(BarcodeError::Invalid { .. })));
        assert_eq!(encode(Symbology::Qr, "", QrEcc::M), Err(BarcodeError::Empty));
    }
}
