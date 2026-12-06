//! Label objects: text, box, ellipse, line, image and barcode.

use crate::Color;
use serde::{Deserialize, Serialize};

/// A document-unique object id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectId(pub u64);

/// One object on the label. Objects are drawn in document order, the last on top.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: ObjectId,
    /// Optional user-given name, shown in the object list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Left edge in mm.
    pub x: f64,
    /// Top edge in mm.
    pub y: f64,
    /// Width in mm. For a line, the x extent, which may be negative.
    pub w: f64,
    /// Height in mm. For a line, the y extent, which may be negative.
    pub h: f64,
    /// Rotation about the centre, degrees clockwise.
    #[serde(default)]
    pub rotation: f64,
    /// A locked object cannot be selected on the canvas, moved or resized.
    #[serde(default)]
    pub locked: bool,
    /// A hidden object is neither shown nor printed.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub visible: bool,
    pub kind: ObjectKind,
}

fn yes() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

impl Object {
    /// A new object with `kind` in the frame `(x, y, w, h)`.
    pub fn new(id: ObjectId, x: f64, y: f64, w: f64, h: f64, kind: ObjectKind) -> Self {
        Object { id, name: None, x, y, w, h, rotation: 0.0, locked: false, visible: true, kind }
    }

    /// The frame normalised to positive width and height: `(x, y, w, h)`.
    pub fn frame(&self) -> (f64, f64, f64, f64) {
        let (x, w) = if self.w < 0.0 { (self.x + self.w, -self.w) } else { (self.x, self.w) };
        let (y, h) = if self.h < 0.0 { (self.y + self.h, -self.h) } else { (self.y, self.h) };
        (x, y, w, h)
    }

    /// The axis-aligned bounds of the rotated frame: `(x0, y0, x1, y1)`.
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let (x, y, w, h) = self.frame();
        if self.rotation.rem_euclid(360.0) == 0.0 {
            return (x, y, x + w, y + h);
        }
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let (s, c) = self.rotation.to_radians().sin_cos();
        let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (px, py) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
            let (dx, dy) = (px - cx, py - cy);
            let (rx, ry) = (cx + dx * c - dy * s, cy + dx * s + dy * c);
            b = (b.0.min(rx), b.1.min(ry), b.2.max(rx), b.3.max(ry));
        }
        b
    }

    /// A short type name for lists.
    pub fn type_name(&self) -> &'static str {
        match &self.kind {
            ObjectKind::Text(_) => "Text",
            ObjectKind::Box(_) => "Box",
            ObjectKind::Ellipse(_) => "Ellipse",
            ObjectKind::Line(_) => "Line",
            ObjectKind::Image(_) => "Image",
            ObjectKind::Barcode(b) => b.symbology.name(),
        }
    }

    /// The name shown in lists: the user's name, else a summary of the content.
    pub fn display_name(&self) -> String {
        if let Some(name) = &self.name {
            return name.clone();
        }
        let summary = match &self.kind {
            ObjectKind::Text(t) => t.text.lines().next().unwrap_or_default().to_owned(),
            ObjectKind::Barcode(b) => b.data.clone(),
            _ => String::new(),
        };
        if summary.is_empty() {
            self.type_name().to_owned()
        } else {
            let short: String = summary.chars().take(24).collect();
            format!("{}: {}", self.type_name(), short)
        }
    }
}

/// What an object is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ObjectKind {
    Text(TextObject),
    Box(ShapeStyle),
    Ellipse(ShapeStyle),
    Line(LineObject),
    Image(ImageObject),
    Barcode(BarcodeObject),
}

/// Horizontal text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Vertical text alignment in the object's frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

/// A font by family name (system fonts only, owner decision 2026-12-05).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FontSpec {
    /// Family name; empty means the default sans-serif.
    pub family: String,
    /// Size in points.
    pub size_pt: f64,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
}

impl Default for FontSpec {
    fn default() -> Self {
        FontSpec { family: String::new(), size_pt: 12.0, bold: false, italic: false, underline: false }
    }
}

/// A text object. `text` may hold `{{field}}` placeholders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextObject {
    pub text: String,
    pub font: FontSpec,
    pub color: Color,
    #[serde(default)]
    pub align: HAlign,
    #[serde(default)]
    pub valign: VAlign,
    /// Line height as a multiple of the font's default.
    #[serde(default = "one")]
    pub line_spacing: f64,
    /// Wrap lines at the frame width.
    #[serde(default)]
    pub wrap: bool,
    /// Shrink the font until the text fits the frame (useful with merged data).
    #[serde(default)]
    pub auto_shrink: bool,
}

fn one() -> f64 {
    1.0
}

impl Default for TextObject {
    fn default() -> Self {
        TextObject {
            text: "Text".into(),
            font: FontSpec::default(),
            color: Color::BLACK,
            align: HAlign::Left,
            valign: VAlign::Middle,
            line_spacing: 1.0,
            wrap: false,
            auto_shrink: false,
        }
    }
}

/// An outline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub color: Color,
    pub width_mm: f64,
}

impl Default for Stroke {
    fn default() -> Self {
        Stroke { color: Color::BLACK, width_mm: 0.3 }
    }
}

/// Outline and fill of a box or ellipse.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ShapeStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    /// Corner radius in mm (boxes only).
    #[serde(default)]
    pub corner_radius_mm: f64,
}

impl Default for ShapeStyle {
    fn default() -> Self {
        ShapeStyle { stroke: Some(Stroke::default()), fill: None, corner_radius_mm: 0.0 }
    }
}

/// A straight line from the object's `(x, y)` to `(x + w, y + h)`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct LineObject {
    pub stroke: Stroke,
}

/// How an image fills its frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fit {
    /// Fill the frame, ignoring the aspect ratio.
    Stretch,
    /// Fit inside the frame, keeping the aspect ratio.
    #[default]
    Contain,
    /// Cover the frame, keeping the aspect ratio, cropping the excess.
    Cover,
}

/// How an image becomes black and white for the printer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case")]
pub enum Monochrome {
    /// Dark where luma is below `level`.
    Threshold { level: u8 },
    /// Floyd-Steinberg error diffusion, for photos.
    #[default]
    Dither,
}

/// An image. The bytes are a document asset (PNG, JPEG, SVG, ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageObject {
    /// Key into [`crate::Document::assets`].
    pub asset: String,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default)]
    pub monochrome: Monochrome,
}

/// Barcode and 2D code symbologies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Symbology {
    Qr,
    DataMatrix,
    Aztec,
    Pdf417,
    Code128,
    Code39,
    Code93,
    Ean13,
    Ean8,
    UpcA,
    UpcE,
    Itf,
    Codabar,
}

impl Symbology {
    pub const ALL: [Symbology; 13] = [
        Symbology::Qr,
        Symbology::DataMatrix,
        Symbology::Aztec,
        Symbology::Pdf417,
        Symbology::Code128,
        Symbology::Code39,
        Symbology::Code93,
        Symbology::Ean13,
        Symbology::Ean8,
        Symbology::UpcA,
        Symbology::UpcE,
        Symbology::Itf,
        Symbology::Codabar,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Symbology::Qr => "QR Code",
            Symbology::DataMatrix => "Data Matrix",
            Symbology::Aztec => "Aztec",
            Symbology::Pdf417 => "PDF417",
            Symbology::Code128 => "Code 128",
            Symbology::Code39 => "Code 39",
            Symbology::Code93 => "Code 93",
            Symbology::Ean13 => "EAN-13",
            Symbology::Ean8 => "EAN-8",
            Symbology::UpcA => "UPC-A",
            Symbology::UpcE => "UPC-E",
            Symbology::Itf => "ITF",
            Symbology::Codabar => "Codabar",
        }
    }

    /// Whether the code is two-dimensional (a matrix or stacked code).
    pub fn is_2d(self) -> bool {
        matches!(self, Symbology::Qr | Symbology::DataMatrix | Symbology::Aztec | Symbology::Pdf417)
    }
}

/// QR error correction level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum QrEcc {
    L,
    #[default]
    M,
    Q,
    H,
}

/// A barcode or 2D code. `data` may hold `{{field}}` placeholders. The code is drawn with its
/// quiet zone inside the frame, always.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarcodeObject {
    pub symbology: Symbology,
    pub data: String,
    pub color: Color,
    /// Print the human-readable text under 1D codes.
    #[serde(default)]
    pub show_text: bool,
    #[serde(default)]
    pub qr_ecc: QrEcc,
}

impl BarcodeObject {
    pub fn new(symbology: Symbology, data: impl Into<String>) -> Self {
        BarcodeObject { symbology, data: data.into(), color: Color::BLACK, show_text: !symbology.is_2d(), qr_ecc: QrEcc::M }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_bounds_grow() {
        let mut o = Object::new(ObjectId(1), 0.0, 0.0, 10.0, 2.0, ObjectKind::Box(ShapeStyle::default()));
        assert_eq!(o.bounds(), (0.0, 0.0, 10.0, 2.0));
        o.rotation = 90.0;
        let (x0, y0, x1, y1) = o.bounds();
        assert!((x0 - 4.0).abs() < 1e-9 && (x1 - 6.0).abs() < 1e-9);
        assert!((y0 + 4.0).abs() < 1e-9 && (y1 - 6.0).abs() < 1e-9);
    }

    #[test]
    fn negative_line_frame_is_normalised() {
        let o = Object::new(ObjectId(1), 5.0, 5.0, -3.0, -2.0, ObjectKind::Line(LineObject::default()));
        assert_eq!(o.frame(), (2.0, 3.0, 3.0, 2.0));
    }
}
