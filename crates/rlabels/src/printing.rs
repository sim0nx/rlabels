//! The printer panel (discovery, tape detection), the print dialog and print jobs. USB work runs on
//! worker threads; their results come back as messages.

use crate::widgets::{ERROR, WARN, field, heading, icon_button, icon_text_button, number, primary_button, select, text_button, weak};
use crate::{App, Message, Num, icons};
use iced::futures::channel::{mpsc, oneshot};
use iced::widget::{checkbox, column, row, text};
use iced::{Element, Task};
use rlabels_merge::MergeData;
use rlabels_model::{CutMode, Document, LabelProfile};
use rlabels_printer::{Backend, DeviceEntry, JobOptions, JobReport, PrinterState, PtouchBackend, discover, prepare_job, run_job};
use rlabels_render::Renderer;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone)]
pub enum PrinterMsg {
    Refresh,
    Select(Option<String>),
    Detect,
    Detected(Result<PrinterState, String>),
    UseDetected,
    KeepProfile,
    /// Move the label to this printer model (from the print dialog).
    SwitchModel(String),
    OpenDialog,
    Cut(CutMode),
    Collate(bool),
    IgnoreMismatch(bool),
    Start,
    CloseDialog,
    Job(JobEvent),
    CancelJob,
}

#[derive(Debug, Clone)]
pub enum JobEvent {
    Prepared(usize),
    Progress(usize, usize),
    Done(Result<JobReport, String>),
}

/// A print job running on its worker.
pub struct Job {
    cancel: Arc<AtomicBool>,
    done: usize,
    total: usize,
}

impl Job {
    pub fn status_text(&self) -> String {
        if self.total == 0 { "Preparing labels…".into() } else { format!("Printing {}/{}…", self.done, self.total) }
    }
}

/// The print dialog's choices.
pub struct PrintDialog {
    pub copies: u32,
    pub collate: bool,
    pub cut: CutMode,
    pub ignore_mismatch: bool,
}

#[derive(Default)]
pub struct PrinterPanel {
    pub devices: Vec<DeviceEntry>,
    pub selected: Option<String>,
    pub state: Option<Result<PrinterState, String>>,
    pub querying: bool,
    pub job: Option<Job>,
    pub dialog: Option<PrintDialog>,
    /// A detected printer model and tape the user has not applied yet.
    pub offer: Option<LabelProfile>,
}

/// The detected printer model and tape as a profile for the label, when they differ from
/// `current`. Without a reported cassette only the model changes.
fn detected_profile(current: &LabelProfile, state: &PrinterState) -> Option<LabelProfile> {
    let model = rlabels_profiles::printer_model(&state.model)?.name;
    let same_model = model == current.printer;
    match state.media {
        Some(media) if same_model && rlabels_profiles::profile_fits(current, &media) => None,
        Some(media) => rlabels_profiles::adapt_profile(current, &model, &media)
            .or_else(|| (!same_model).then(|| rlabels_profiles::retarget(current, &model)).flatten()),
        None if same_model => None,
        None => rlabels_profiles::retarget(current, &model),
    }
}

/// "PT-E550W, TZe 12 mm".
fn describe(p: &LabelProfile) -> String {
    format!("{}, {}", p.printer, p.media.name)
}

impl PrinterPanel {
    /// The model of the chosen printer, or of the first supported one connected.
    pub fn connected_model(&self) -> Option<String> {
        let device = match &self.selected {
            Some(location) => self.devices.iter().find(|d| &d.location == location),
            None => self.devices.iter().find(|d| d.model.is_some()),
        }?;
        device.model.as_deref().map(|m| rlabels_profiles::base_model(m).to_owned())
    }

    pub fn refresh(&mut self) {
        self.devices = discover();
        if self.selected.as_ref().is_none_or(|s| !self.devices.iter().any(|d| &d.location == s)) {
            self.selected = self.devices.iter().find(|d| d.model.is_some()).map(|d| d.location.clone());
        }
    }
}

/// Runs `work` on a thread and delivers its result as a message.
fn on_worker<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl Fn(Option<T>) -> Message + Send + 'static) -> Task<Message> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    Task::perform(async move { rx.await.ok() }, done)
}

pub fn update(app: &mut App, m: PrinterMsg) -> Task<Message> {
    let p = &mut app.printer;
    match m {
        PrinterMsg::Refresh => p.refresh(),
        PrinterMsg::Select(s) => {
            p.selected = s;
            p.state = None;
        }
        PrinterMsg::Detect => {
            p.querying = true;
            let location = p.selected.clone();
            return on_worker(
                move || PtouchBackend::open(location.as_deref()).and_then(|mut b| b.query()).map_err(|e| e.to_string()),
                |r| Message::Printer(PrinterMsg::Detected(r.unwrap_or_else(|| Err("the printer check stopped".into())))),
            );
        }
        PrinterMsg::Detected(r) => {
            p.querying = false;
            if let Ok(state) = &r
                && let Some(profile) = detected_profile(&app.ed.doc.profile, state)
            {
                if app.ed.doc.objects.is_empty() {
                    app.ed.edit("Use detected printer and tape", |d| d.profile = profile);
                    app.view.fit = true;
                } else {
                    app.printer.offer = Some(profile);
                }
            }
            app.printer.state = Some(r);
        }
        PrinterMsg::UseDetected => {
            if let Some(profile) = p.offer.take() {
                app.ed.edit("Use detected printer and tape", |d| d.profile = profile);
                app.view.fit = true;
            }
        }
        PrinterMsg::KeepProfile => p.offer = None,
        PrinterMsg::SwitchModel(model) => {
            if let Some(profile) = rlabels_profiles::retarget(&app.ed.doc.profile, &model) {
                app.ed.edit("Switch printer model", |d| d.profile = profile);
                app.view.fit = true;
            }
        }
        PrinterMsg::OpenDialog => {
            if p.job.is_none() {
                p.dialog = Some(PrintDialog { copies: 1, collate: false, cut: app.ed.doc.profile.cut, ignore_mismatch: false });
            }
        }
        PrinterMsg::Cut(c) => p.dialog.iter_mut().for_each(|d| d.cut = c),
        PrinterMsg::Collate(v) => p.dialog.iter_mut().for_each(|d| d.collate = v),
        PrinterMsg::IgnoreMismatch(v) => p.dialog.iter_mut().for_each(|d| d.ignore_mismatch = v),
        PrinterMsg::CloseDialog => p.dialog = None,
        PrinterMsg::Start => {
            let Some(d) = p.dialog.take() else { return Task::none() };
            let opts = JobOptions { copies: d.copies.max(1), collate: d.collate, cut: Some(d.cut), ignore_media_mismatch: d.ignore_mismatch };
            let cancel = Arc::new(AtomicBool::new(false));
            p.job = Some(Job { cancel: cancel.clone(), done: 0, total: 0 });
            let rx = start_job(app.ed.doc.clone(), app.merge.data.clone(), opts, p.selected.clone(), cancel);
            return Task::run(rx, |e| Message::Printer(PrinterMsg::Job(e)));
        }
        PrinterMsg::Job(e) => match e {
            JobEvent::Prepared(total) => p.job.iter_mut().for_each(|j| j.total = total),
            JobEvent::Progress(done, total) => p.job.iter_mut().for_each(|j| (j.done, j.total) = (done, total)),
            JobEvent::Done(r) => {
                p.job = None;
                app.status = match r {
                    Ok(rep) if rep.unconfirmed > 0 => format!("Printed {} label(s); {} not confirmed by the printer", rep.printed, rep.unconfirmed),
                    Ok(rep) => format!("Printed {} label(s)", rep.printed),
                    Err(e) => format!("Printing failed: {e}"),
                };
            }
        },
        PrinterMsg::CancelJob => {
            if let Some(j) = &p.job {
                j.cancel.store(true, Ordering::Relaxed);
            }
        }
    }
    Task::none()
}

fn start_job(
    doc: Document,
    data: Option<MergeData>,
    opts: JobOptions,
    location: Option<String>,
    cancel: Arc<AtomicBool>,
) -> mpsc::UnboundedReceiver<JobEvent> {
    let (tx, rx) = mpsc::unbounded();
    std::thread::spawn(move || {
        let result = (|| {
            let mut renderer = Renderer::new();
            let job = prepare_job(&mut renderer, &doc, data.as_ref(), &opts, chrono::Local::now()).map_err(|e| e.to_string())?;
            let _ = tx.unbounded_send(JobEvent::Prepared(job.labels.len()));
            let mut backend = PtouchBackend::open(location.as_deref()).map_err(|e| e.to_string())?;
            run_job(&mut backend, &doc, &job, &opts, &cancel, &mut |d, t| {
                let _ = tx.unbounded_send(JobEvent::Progress(d, t));
            })
            .map_err(|e| e.to_string())
        })();
        let _ = tx.unbounded_send(JobEvent::Done(result));
    });
    rx
}

pub fn panel(app: &App) -> Element<'_, Message> {
    let p = &app.printer;
    let mut entries: Vec<(Option<String>, String)> = vec![(None, "Any connected printer".to_owned())];
    entries.extend(p.devices.iter().map(|d| (Some(d.location.clone()), format!("{} ({})", d.model.as_deref().unwrap_or("unsupported"), d.location))));
    let mut col = column![
        field("Printer", select(entries, &p.selected, |s| Message::Printer(PrinterMsg::Select(s)))),
        row![
            icon_button(icons::REFRESH, "Look for printers again", Some(Message::Printer(PrinterMsg::Refresh))),
            icon_text_button(icons::DETECT, "Detect tape", (!p.querying).then_some(Message::Printer(PrinterMsg::Detect))),
        ]
        .spacing(6)
        .align_y(iced::Center),
    ]
    .spacing(6);
    if p.devices.is_empty() {
        col = col.push(weak("No P-touch printer found on USB. Connect one, switch it on and press Refresh."));
    }
    match &p.state {
        Some(Ok(state)) => {
            col = col.push(text(format!("Printer: {}", state.model)).size(13));
            let profile = &app.ed.doc.profile;
            let model_differs = rlabels_profiles::base_model(&state.model) != profile.printer;
            match state.media {
                Some(m) => {
                    col = col.push(text(format!("Tape: {}", rlabels_profiles::detected_name(&state.model, &m))).size(13));
                    if model_differs || !rlabels_profiles::profile_fits(profile, &m) {
                        col = col.push(text(format!("The label is set up for {}.", describe(profile))).size(13).color(WARN));
                    }
                }
                None => {
                    col = col.push(text("Tape: not reported (select the tape under Label)").size(13));
                    if model_differs {
                        col = col.push(text(format!("The label is set up for {}.", describe(profile))).size(13).color(WARN));
                    }
                }
            }
            if let Some(e) = &state.error {
                col = col.push(text(e.clone()).size(13).color(ERROR));
            }
        }
        Some(Err(e)) => col = col.push(text(e.clone()).size(13).color(ERROR)),
        None => {}
    }
    if let Some(profile) = &p.offer {
        col = col.push(
            row![
                text_button(&format!("Use {}", describe(profile)), Some(Message::Printer(PrinterMsg::UseDetected))),
                text_button("Keep", Some(Message::Printer(PrinterMsg::KeepProfile))),
            ]
            .spacing(6),
        );
    }
    col.into()
}

/// The print dialog or the running job's progress, if any.
pub fn dialog(app: &App) -> Option<Element<'_, Message>> {
    if let Some(job) = &app.printer.job {
        return Some(
            column![heading("Printing"), text(job.status_text()).size(13), text_button("Cancel", Some(Message::Printer(PrinterMsg::CancelJob)))]
                .spacing(10)
                .into(),
        );
    }
    let d = app.printer.dialog.as_ref()?;
    let records = app.merge.data.as_ref().map(|m| m.records.len());
    let profile = &app.ed.doc.profile;
    let mut col = column![heading("Print"), text(format!("Label: {}", describe(profile))).size(13)].spacing(8).width(380);
    // A label for another model would print at the wrong size: offer to switch it first.
    let other_model = app.printer.connected_model().filter(|m| m != &profile.printer);
    if let Some(m) = &other_model {
        col = col.push(
            text(format!("The connected printer is a {m}. Switch the label to it before printing; check the layout afterwards."))
                .size(13)
                .color(WARN),
        );
        col = col.push(text_button(&format!("Switch the label to the {m}"), Some(Message::Printer(PrinterMsg::SwitchModel(m.clone())))));
    }
    if let Some(n) = records {
        col = col.push(text(format!("Data table: {n} row(s), one label each")).size(13));
    }
    col = col.push(number("Copies", f64::from(d.copies), app.drafts.get(&Num::Copies), "", |s| Message::Number(Num::Copies, s)));
    if records.is_some() {
        col = col.push(
            checkbox(d.collate)
                .label("Collate (repeat the whole set per copy)")
                .text_size(13)
                .on_toggle(|v| Message::Printer(PrinterMsg::Collate(v))),
        );
    }
    let cuts = vec![(CutMode::EachLabel, "Cut after each label".to_owned()), (CutMode::Chain, "Chain: cut after the last label".to_owned())];
    col = col.push(field("Cutting", select(cuts, &d.cut, |c| Message::Printer(PrinterMsg::Cut(c)))));
    col = col.push(
        checkbox(d.ignore_mismatch)
            .label("Print even if the printer has another tape")
            .text_size(13)
            .on_toggle(|v| Message::Printer(PrinterMsg::IgnoreMismatch(v))),
    );
    let doc = &app.ed.doc;
    let outside = doc.objects.iter().filter(|o| o.visible && doc.outside_print_area(o)).count();
    if outside > 0 {
        col = col.push(text(format!("{outside} element(s) reach past the print area and will be cut off.")).size(13).color(ERROR));
    }
    let total = records.unwrap_or(1) * d.copies.max(1) as usize;
    col = col.push(text(format!("{total} label(s) will be printed.")).size(13));
    if records == Some(0) {
        col = col.push(text("The data table has no rows.").size(13).color(ERROR));
    }
    col = col.push(
        row![
            primary_button(icons::PRINT, "Print", (records != Some(0) && other_model.is_none()).then_some(Message::Printer(PrinterMsg::Start))),
            text_button("Cancel", Some(Message::Printer(PrinterMsg::CloseDialog))),
        ]
        .spacing(8),
    );
    Some(col.into())
}
