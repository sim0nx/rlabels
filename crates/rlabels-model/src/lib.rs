//! The rlabels document model: label profile, objects, merge settings and variables, the `.rlabel`
//! file format and the undo history. No rendering and no GUI here.
//!
//! Units: lengths are millimetres (`f64`), font sizes are points, angles are degrees clockwise.
//! Label coordinates have their origin at the top-left corner of the label as designed, x to the
//! right, y down.

pub mod color;
pub mod document;
pub mod file;
pub mod history;
pub mod object;
pub mod profile;
pub mod template;
pub mod variable;

pub use color::Color;
pub use document::{Asset, Document, MergeSettings};
pub use history::History;
pub use object::{
    BarcodeObject, Fit, FontSpec, HAlign, ImageObject, LineObject, Monochrome, Object, ObjectId, ObjectKind, QrEcc, ShapeStyle, Stroke, Symbology,
    TextObject, VAlign,
};
pub use profile::{CutMode, DEFAULT_PRINTER, LabelProfile, LengthMode, MediaKind, MediaSpec, Orientation};
pub use variable::{Variable, VariableKind, valid_name};

/// Millimetres per inch.
pub const MM_PER_INCH: f64 = 25.4;
/// Millimetres per typographic point.
pub const MM_PER_PT: f64 = MM_PER_INCH / 72.0;

/// Millimetres to device dots at `dpi`.
pub fn mm_to_dots(mm: f64, dpi: f64) -> f64 {
    mm * dpi / MM_PER_INCH
}

/// Device dots at `dpi` to millimetres.
pub fn dots_to_mm(dots: f64, dpi: f64) -> f64 {
    dots * MM_PER_INCH / dpi
}
