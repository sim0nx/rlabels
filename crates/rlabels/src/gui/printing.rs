//! The printer panel (discovery, status, tape detection) and printing. USB work runs on a worker
//! thread so the window never waits for the printer.

use super::widgets::{button, check, heading, icon_button, icon_text_button, integer, primary_button, select};
use super::{App, icons};
use craft::egui::{self, Ui};
use rlabels_merge::MergeData;
use rlabels_model::{CutMode, Document};
use rlabels_printer::{Backend, DeviceEntry, JobOptions, JobReport, PrinterState, PtouchBackend, discover, prepare_job, run_job};
use rlabels_render::Renderer;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

enum Msg {
    Status(Result<PrinterState, String>),
    Progress(usize, usize),
    Prepared(usize),
    Done(Result<JobReport, String>),
}

/// A print job running on its worker.
pub struct Job {
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    done: usize,
    total: usize,
}

impl Job {
    pub fn status_text(&self) -> String {
        if self.total == 0 { "Preparing labels…".into() } else { format!("Printing {}/{}…", self.done, self.total) }
    }
}

#[derive(Default)]
pub struct PrinterPanel {
    pub devices: Vec<DeviceEntry>,
    pub selected: Option<String>,
    pub state: Option<Result<PrinterState, String>>,
    querying: Option<Receiver<Msg>>,
    pub job: Option<Job>,
    /// A detected tape the user has not applied yet.
    pub offer: Option<rlabels_model::LabelProfile>,
    /// Apply a detected tape to the document without asking (set while the document is empty).
    pub auto_apply: bool,
}

impl PrinterPanel {
    pub fn refresh(&mut self) {
        self.devices = discover();
        let supported: Vec<&DeviceEntry> = self.devices.iter().filter(|d| d.model.is_some()).collect();
        if self.selected.as_ref().is_none_or(|s| !self.devices.iter().any(|d| &d.location == s)) {
            self.selected = supported.first().map(|d| d.location.clone());
        }
    }

    /// Reads the printer's status on a worker.
    pub fn query(&mut self) {
        let location = self.selected.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let result = PtouchBackend::open(location.as_deref()).and_then(|mut b| b.query()).map_err(|e| e.to_string());
            let _ = tx.send(Msg::Status(result));
        });
        self.querying = Some(rx);
    }

    /// Takes worker messages; reports finished jobs in `status`.
    pub fn poll(&mut self, status: &mut String) {
        if let Some(rx) = &self.querying
            && let Ok(Msg::Status(s)) = rx.try_recv()
        {
            self.state = Some(s);
            self.querying = None;
        }
        let mut finished = None;
        if let Some(job) = &mut self.job {
            while let Ok(m) = job.rx.try_recv() {
                match m {
                    Msg::Prepared(total) => job.total = total,
                    Msg::Progress(done, total) => {
                        job.done = done;
                        job.total = total;
                    }
                    Msg::Done(r) => finished = Some(r),
                    Msg::Status(_) => {}
                }
            }
        }
        if let Some(r) = finished {
            self.job = None;
            *status = match r {
                Ok(rep) if rep.unconfirmed > 0 => format!(
                    "Printed {} label(s); {} not confirmed by the printer: check it has stopped before printing again",
                    rep.printed, rep.unconfirmed
                ),
                Ok(rep) => format!("Printed {} label(s)", rep.printed),
                Err(e) => format!("Printing failed: {e}"),
            };
        }
    }

    pub fn busy(&self) -> bool {
        self.querying.is_some()
    }
}

/// The print dialog's choices.
pub struct PrintDialog {
    pub copies: u32,
    pub collate: bool,
    pub cut: CutMode,
    pub ignore_mismatch: bool,
}

impl PrintDialog {
    pub fn new(doc: &Document) -> Self {
        PrintDialog { copies: 1, collate: false, cut: doc.profile.cut, ignore_mismatch: false }
    }
}

fn start_job(doc: Document, data: Option<MergeData>, opts: JobOptions, location: Option<String>) -> Job {
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    std::thread::spawn(move || {
        let result = (|| {
            let mut renderer = Renderer::new();
            let job = prepare_job(&mut renderer, &doc, data.as_ref(), &opts, chrono::Local::now()).map_err(|e| e.to_string())?;
            let _ = tx.send(Msg::Prepared(job.labels.len()));
            let mut backend = PtouchBackend::open(location.as_deref()).map_err(|e| e.to_string())?;
            run_job(&mut backend, &doc, &job, &opts, &stop, &mut |d, t| {
                let _ = tx.send(Msg::Progress(d, t));
            })
            .map_err(|e| e.to_string())
        })();
        let _ = tx.send(Msg::Done(result));
    });
    Job { rx, cancel, done: 0, total: 0 }
}

impl App {
    pub(super) fn printer_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let entries: Vec<(Option<String>, String)> = std::iter::once((None, "Any connected printer".to_owned()))
                .chain(
                    self.printer
                        .devices
                        .iter()
                        .map(|d| (Some(d.location.clone()), format!("{} ({})", d.model.as_deref().unwrap_or("unsupported"), d.location))),
                )
                .collect();
            if let Some(v) = select(ui, "Printer", &self.printer.selected, &entries) {
                self.printer.selected = v;
                self.printer.state = None;
            }
        });
        ui.horizontal(|ui| {
            if icon_button(ui, icons::REFRESH, "Look for printers again") {
                self.printer.refresh();
            }
            ui.add_enabled_ui(!self.printer.busy(), |ui| {
                if icon_text_button(ui, icons::DETECT, "Detect tape") {
                    self.printer.auto_apply = self.ed.doc.objects.is_empty();
                    self.printer.query();
                }
            });
            if self.printer.busy() {
                ui.spinner();
            }
        });
        if self.printer.devices.is_empty() {
            ui.weak("No P-touch printer found on USB. Connect the PT-E550W, switch it on and press Refresh.");
        }

        // A fresh status: offer or apply the detected tape.
        if let Some(Ok(state)) = &self.printer.state
            && let Some(media) = state.media
            && self.printer.offer.is_none()
            && !rlabels_profiles::profile_fits(&self.ed.doc.profile, &media)
            && let Some(p) = rlabels_profiles::adapt_profile(&self.ed.doc.profile, &media)
        {
            if self.printer.auto_apply {
                self.ed.edit("Use detected tape", |d| d.profile = p);
                self.view.fit = true;
            } else {
                self.printer.offer = Some(p);
            }
        }
        match &self.printer.state {
            Some(Ok(state)) => {
                ui.label(format!("Printer: {}", state.model));
                match state.media {
                    Some(m) => {
                        let name = rlabels_profiles::match_media(&m)
                            .map(|m| m.name)
                            .unwrap_or_else(|| format!("{} mm, {}", m.width_code, m.kind().map(|k| k.name()).unwrap_or("unknown media")));
                        ui.label(format!("Tape: {name}"));
                        if !rlabels_profiles::profile_fits(&self.ed.doc.profile, &m) {
                            ui.colored_label(
                                egui::Color32::from_rgb(200, 120, 0),
                                format!("The label is set up for {}.", self.ed.doc.profile.media.name),
                            );
                        }
                    }
                    None => {
                        ui.label("Tape: not reported (select the tape under Label)");
                    }
                }
                if let Some(e) = &state.error {
                    ui.colored_label(egui::Color32::from_rgb(200, 60, 40), e);
                }
            }
            Some(Err(e)) => {
                ui.colored_label(egui::Color32::from_rgb(200, 60, 40), e);
            }
            None => {}
        }
        if let Some(p) = self.printer.offer.clone() {
            ui.horizontal(|ui| {
                if button(ui, &format!("Use {}", p.media.name)) {
                    self.ed.edit("Use detected tape", |d| d.profile = p);
                    self.printer.offer = None;
                    self.view.fit = true;
                }
                if button(ui, "Keep") {
                    self.printer.offer = None;
                }
            });
        }
    }

    pub(super) fn print_modal(&mut self, ui: &mut Ui) {
        if let Some(job) = &self.printer.job {
            let text = job.status_text();
            let cancel = job.cancel.clone();
            egui::Modal::new(egui::Id::unique("printing")).show(ui.ctx(), |ui| {
                ui.heading("Printing");
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text);
                });
                if button(ui, "Cancel") {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        let Some(mut d) = self.print_dialog.take() else { return };
        let records = self.merge.data.as_ref().map(|m| m.records.len());
        let mut close = false;
        let mut go = false;
        egui::Modal::new(egui::Id::unique("print")).show(ui.ctx(), |ui| {
            ui.set_width(360.0);
            heading(ui, "Print");
            ui.label(format!("Tape: {}", self.ed.doc.profile.media.name));
            if let Some(n) = records {
                ui.label(format!("Data table: {n} row(s), one label each"));
            }
            if let Some(v) = integer(ui, "Copies", f64::from(d.copies), 1.0..=999.0, 0.1, "") {
                d.copies = v as u32;
            }
            if records.is_some()
                && let Some(v) = check(ui, "Collate (repeat the whole set per copy)", d.collate)
            {
                d.collate = v;
            }
            let cuts = vec![(CutMode::EachLabel, "Cut after each label".to_owned()), (CutMode::Chain, "Chain: cut after the last label".to_owned())];
            if let Some(v) = select(ui, "Cutting", &d.cut, &cuts) {
                d.cut = v;
            }
            if let Some(v) = check(ui, "Print even if the printer has another tape", d.ignore_mismatch) {
                d.ignore_mismatch = v;
            }
            let outside = self.ed.doc.objects.iter().filter(|o| o.visible && self.ed.doc.outside_print_area(o)).count();
            if outside > 0 {
                ui.colored_label(super::canvas::OUTSIDE, format!("{outside} element(s) reach past the print area and will be cut off."));
            }
            let total = records.unwrap_or(1) * d.copies.max(1) as usize;
            ui.label(format!("{total} label(s) will be printed."));
            if records == Some(0) {
                ui.colored_label(egui::Color32::from_rgb(200, 60, 40), "The data table has no rows.");
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary_button(ui, icons::PRINT, "Print") && records != Some(0) {
                    go = true;
                }
                if button(ui, "Cancel") {
                    close = true;
                }
            });
        });
        if go {
            let opts = JobOptions { copies: d.copies.max(1), collate: d.collate, cut: Some(d.cut), ignore_media_mismatch: d.ignore_mismatch };
            self.printer.job = Some(start_job(self.ed.doc.clone(), self.merge.data.clone(), opts, self.printer.selected.clone()));
        } else if !close {
            self.print_dialog = Some(d);
        }
    }
}
