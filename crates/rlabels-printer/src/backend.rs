//! Printer backends.

use crate::PrintError;
use ptouch_core::{PrintOutcome, PrintQuality, PtouchDevice, transport::UsbLocation};
use rlabels_profiles::DetectedMedia;

/// A printer found on USB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceEntry {
    /// `bus:address`, valid until the printer is reconnected.
    pub location: String,
    /// The model name, when it is a supported model.
    pub model: Option<String>,
    /// USB vendor and product id, as hex.
    pub usb_id: String,
}

/// The Brother printers on USB (supported models first). Does not open them.
pub fn discover() -> Vec<DeviceEntry> {
    let report = ptouch_core::diagnostics::doctor(false);
    let mut out: Vec<DeviceEntry> = report
        .devices
        .iter()
        .map(|d| DeviceEntry { location: d.location.to_string(), model: d.model.map(str::to_owned), usb_id: format!("{}:{}", d.vid, d.pid) })
        .collect();
    out.sort_by_key(|d| d.model.is_none());
    out
}

/// Every USB device ptouch-core supports: (model name, vendor id, product id), in its table's order.
pub fn supported_usb_ids() -> Vec<(String, u16, u16)> {
    ptouch_core::device::supported_devices().iter().map(|d| (d.name.to_owned(), d.vid, d.pid)).collect()
}

/// What a printer reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterState {
    pub model: String,
    /// The cassette, when the printer reports one.
    pub media: Option<DetectedMedia>,
    /// The printer's error, if it is in one.
    pub error: Option<String>,
}

/// Whether the printer confirmed a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendOutcome {
    Completed,
    /// Sent, but the printer did not confirm completion.
    Unconfirmed,
}

/// A printer rlabels can drive.
pub trait Backend {
    fn model(&self) -> String;
    /// Head width in dots.
    fn head_dots(&self) -> u16;
    /// Reads the printer's status without printing.
    fn query(&mut self) -> Result<PrinterState, PrintError>;
    /// Gets the printer ready for a job on tape `width_code`, used when the printer cannot report
    /// its cassette.
    fn prepare(&mut self, width_code: u8) -> Result<(), PrintError>;
    /// Sends one label. `chain`: no feed and cut after it (more labels follow); `auto_cut`: cut
    /// between labels.
    fn send_label(&mut self, lines: &[Vec<u8>], chain: bool, auto_cut: bool) -> Result<SendOutcome, PrintError>;
    /// Feeds the tape and cuts.
    fn feed_and_cut(&mut self) -> Result<(), PrintError>;
}

/// A Brother P-touch on USB, through ptouch-core.
pub struct PtouchBackend {
    dev: PtouchDevice,
}

impl PtouchBackend {
    /// Opens the printer at `location` (`bus:address`), or the only supported one.
    pub fn open(location: Option<&str>) -> Result<Self, PrintError> {
        let dev = match location {
            Some(l) => {
                let at: UsbLocation = l.parse().map_err(|e: &str| PrintError::Printer(e.to_owned()))?;
                PtouchDevice::open_at(at)?
            }
            None => PtouchDevice::open_first()?,
        };
        Ok(PtouchBackend { dev })
    }
}

impl Backend for PtouchBackend {
    fn model(&self) -> String {
        self.dev.device_info().name.to_owned()
    }

    fn head_dots(&self) -> u16 {
        self.dev.max_px()
    }

    fn query(&mut self) -> Result<PrinterState, PrintError> {
        let model = self.model();
        let status = self.dev.probe_status()?;
        Ok(match status {
            Some(s) => PrinterState {
                model,
                media: (s.media_width != 0 || s.media_type != 0).then_some(DetectedMedia {
                    width_code: s.media_width,
                    media_type: s.media_type,
                    tape_color: s.tape_color,
                    text_color: s.text_color,
                }),
                error: s.has_error().then(|| s.error_description()),
            },
            None => PrinterState { model, media: None, error: None },
        })
    }

    fn prepare(&mut self, width_code: u8) -> Result<(), PrintError> {
        self.dev.prepare_print(Some(width_code))?;
        Ok(())
    }

    fn send_label(&mut self, lines: &[Vec<u8>], chain: bool, auto_cut: bool) -> Result<SendOutcome, PrintError> {
        // ptouch-core's `precut` flag is the auto-cut bit of ESC i M.
        match self.dev.print_raster_outcome(lines, chain, auto_cut, PrintQuality::Standard)? {
            PrintOutcome::Completed => Ok(SendOutcome::Completed),
            PrintOutcome::SubmittedUnconfirmed => Ok(SendOutcome::Unconfirmed),
        }
    }

    fn feed_and_cut(&mut self) -> Result<(), PrintError> {
        self.dev.feed_and_cut()?;
        Ok(())
    }
}

/// One label a [`MockBackend`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockLabel {
    pub lines: Vec<Vec<u8>>,
    pub chain: bool,
    pub auto_cut: bool,
}

/// A printer that records what it gets, for tests and dry runs.
#[derive(Debug, Clone, Default)]
pub struct MockBackend {
    /// The model it claims to be; `None` is the default model (PT-E550W).
    pub model: Option<String>,
    pub media: Option<DetectedMedia>,
    pub prepared: Vec<u8>,
    pub labels: Vec<MockLabel>,
    pub feeds: usize,
}

impl Backend for MockBackend {
    fn model(&self) -> String {
        self.model.clone().unwrap_or_else(|| rlabels_model::DEFAULT_PRINTER.to_owned())
    }

    fn head_dots(&self) -> u16 {
        rlabels_profiles::printer_model(&self.model()).map_or(128, |m| m.head_dots)
    }

    fn query(&mut self) -> Result<PrinterState, PrintError> {
        Ok(PrinterState { model: self.model(), media: self.media, error: None })
    }

    fn prepare(&mut self, width_code: u8) -> Result<(), PrintError> {
        self.prepared.push(width_code);
        Ok(())
    }

    fn send_label(&mut self, lines: &[Vec<u8>], chain: bool, auto_cut: bool) -> Result<SendOutcome, PrintError> {
        self.labels.push(MockLabel { lines: lines.to_vec(), chain, auto_cut });
        Ok(SendOutcome::Completed)
    }

    fn feed_and_cut(&mut self) -> Result<(), PrintError> {
        self.feeds += 1;
        Ok(())
    }
}
