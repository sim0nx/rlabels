//! The label profile of a document: the media it is designed for and the layout on it.

use crate::{MM_PER_INCH, dots_to_mm};
use serde::{Deserialize, Serialize};

/// The kind of tape or label stock in the cassette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MediaKind {
    /// TZe laminated tape.
    Laminated,
    /// TZe non-laminated tape.
    NonLaminated,
    /// HSe heat-shrink tube.
    HeatShrink,
    /// FLe die-cut flag labels.
    FlagLabel,
    /// Anything the printer reports that rlabels does not know.
    Other,
}

impl MediaKind {
    /// A short English name.
    pub fn name(self) -> &'static str {
        match self {
            MediaKind::Laminated => "Laminated (TZe)",
            MediaKind::NonLaminated => "Non-laminated (TZe)",
            MediaKind::HeatShrink => "Heat-shrink tube (HSe)",
            MediaKind::FlagLabel => "Flag label (FLe)",
            MediaKind::Other => "Other",
        }
    }
}

/// The media a label is designed for: one cassette type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaSpec {
    /// Stable id from the media database, e.g. `tze-12`.
    pub id: String,
    /// Display name, e.g. `TZe 12 mm`.
    pub name: String,
    pub kind: MediaKind,
    /// Nominal tape width in mm (3.5, 6, 9, 12, 18, 24).
    pub width_mm: f64,
    /// The width code the printer reports and expects for this tape (4 for 3.5 mm).
    pub width_code: u8,
    /// Printable dots across the tape at `dpi`, centred on the tape.
    pub printable_dots: u16,
    /// Head resolution in dots per inch.
    pub dpi: u16,
    /// Fixed label length for die-cut media, in mm; `None` for continuous tape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub die_cut_length_mm: Option<f64>,
}

impl MediaSpec {
    /// The printable band across the tape, in mm.
    pub fn printable_width_mm(&self) -> f64 {
        dots_to_mm(f64::from(self.printable_dots), f64::from(self.dpi))
    }

    /// The unprintable strip at each tape edge, in mm.
    pub fn edge_margin_mm(&self) -> f64 {
        ((self.width_mm - self.printable_width_mm()) / 2.0).max(0.0)
    }

    /// Dots per mm.
    pub fn dots_per_mm(&self) -> f64 {
        f64::from(self.dpi) / MM_PER_INCH
    }
}

/// How long the label is along the tape.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case")]
pub enum LengthMode {
    /// A fixed length in mm, margins included.
    Fixed { length_mm: f64 },
    /// As long as the content needs plus the margins, at least `min_mm`.
    Auto { min_mm: f64 },
}

/// Which way the design sits on the tape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Orientation {
    /// Text runs along the tape: the design is `length x tape width`.
    Horizontal,
    /// Text runs across the tape: the design is `tape width x length`, turned for printing.
    Vertical,
}

/// What the cutter does between and after labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CutMode {
    /// Cut after every label (the printer's auto cut).
    EachLabel,
    /// Chain print: no cut between the labels of a job; feed and cut after the last.
    Chain,
}

/// The printer model a label is designed for when nothing says otherwise.
pub const DEFAULT_PRINTER: &str = "PT-E550W";

fn default_printer() -> String {
    DEFAULT_PRINTER.to_owned()
}

/// The layout preset of a document: printer model, media, length, margins, orientation and cutting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LabelProfile {
    /// The printer model the label is designed for (ptouch-rs' model name, e.g. `PT-E550W`). The
    /// media's resolution and printable dots are this model's.
    #[serde(default = "default_printer")]
    pub printer: String,
    pub media: MediaSpec,
    pub length: LengthMode,
    pub orientation: Orientation,
    /// Blank tape before the content, along the tape, in mm.
    pub leading_mm: f64,
    /// Blank tape after the content, along the tape, in mm.
    pub trailing_mm: f64,
    pub cut: CutMode,
}

impl LabelProfile {
    /// A profile for `media` on the default printer, with automatic length, vertical, 2 mm margins
    /// and a cut per label.
    pub fn new(media: MediaSpec) -> Self {
        let length = match media.die_cut_length_mm {
            Some(length_mm) => LengthMode::Fixed { length_mm },
            None => LengthMode::Auto { min_mm: 10.0 },
        };
        LabelProfile {
            printer: default_printer(),
            media,
            length,
            orientation: Orientation::Vertical,
            leading_mm: 2.0,
            trailing_mm: 2.0,
            cut: CutMode::EachLabel,
        }
    }

    /// The design size `(width, height)` in mm for a label `length_mm` long.
    pub fn design_size(&self, length_mm: f64) -> (f64, f64) {
        match self.orientation {
            Orientation::Horizontal => (length_mm, self.media.width_mm),
            Orientation::Vertical => (self.media.width_mm, length_mm),
        }
    }

    /// The printable rectangle `(x, y, w, h)` in design mm for a label `length_mm` long: the
    /// part of the tape width the head reaches, the full length.
    pub fn printable_rect(&self, length_mm: f64) -> (f64, f64, f64, f64) {
        let edge = self.media.edge_margin_mm();
        let band = self.media.printable_width_mm().min(self.media.width_mm);
        match self.orientation {
            Orientation::Horizontal => (0.0, edge, length_mm, band),
            Orientation::Vertical => (edge, 0.0, band, length_mm),
        }
    }
}
