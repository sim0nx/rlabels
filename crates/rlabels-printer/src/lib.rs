//! Printing: label bitmaps to printer raster lines, the printer backends (Brother P-touch over
//! USB through ptouch-core, and a mock for tests) and print jobs with copies, merge records,
//! chain printing and cutting.

mod backend;
mod job;
mod raster;

pub use backend::{Backend, DeviceEntry, MockBackend, MockLabel, PrinterState, PtouchBackend, SendOutcome, discover, supported_usb_ids};
pub use job::{JobOptions, JobReport, PreparedJob, PreparedLabel, prepare_job, run_job};
pub use raster::{MAX_LINES, pack_lines};

/// Why printing failed.
#[derive(Debug, thiserror::Error)]
pub enum PrintError {
    #[error("no supported printer found; check the USB cable, power and permissions (udev rule)")]
    NotFound,
    #[error("printer error: {0}")]
    Printer(String),
    #[error("the label is designed for {expected}, but the printer has {found}")]
    MediaMismatch { expected: String, found: String },
    #[error("the label is designed for a {expected}, but the printer is a {found}; switch the label to the {found} first")]
    ModelMismatch { expected: String, found: String },
    #[error("label {index} is {mm:.0} mm long; the printer takes at most {max_mm:.0} mm per label")]
    TooLong { index: usize, mm: f64, max_mm: f64 },
    #[error("label {index} cannot be printed: {message}")]
    Render { index: usize, message: String },
    #[error("printing was cancelled after {printed} of {total} labels")]
    Cancelled { printed: usize, total: usize },
}

impl From<ptouch_core::PtouchError> for PrintError {
    fn from(e: ptouch_core::PtouchError) -> Self {
        match e {
            ptouch_core::PtouchError::DeviceNotFound => PrintError::NotFound,
            other => PrintError::Printer(other.to_string()),
        }
    }
}
