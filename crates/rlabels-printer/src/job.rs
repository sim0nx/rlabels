//! Print jobs: every label of a batch rendered, checked against the printer, then sent.

use crate::PrintError;
use crate::backend::{Backend, SendOutcome};
use crate::raster::{MAX_LINES, pack_lines};
use chrono::{DateTime, Local};
use rlabels_merge::{LabelValues, MergeData, job_items};
use rlabels_model::{CutMode, Document, dots_to_mm};
use rlabels_render::{PrintBitmap, Renderer, print_bitmap};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// How to print.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobOptions {
    /// Copies of each label.
    pub copies: u32,
    /// Repeat the whole set per copy, instead of each record's copies together.
    pub collate: bool,
    /// Cutting; `None` uses the document's profile.
    pub cut: Option<CutMode>,
    /// Print even when the printer reports a different cassette.
    pub ignore_media_mismatch: bool,
}

impl Default for JobOptions {
    fn default() -> Self {
        JobOptions { copies: 1, collate: false, cut: None, ignore_media_mismatch: false }
    }
}

/// One rendered label of a job.
#[derive(Debug, Clone)]
pub struct PreparedLabel {
    pub bitmap: PrintBitmap,
    /// The merge record it shows.
    pub record: Option<usize>,
}

/// Every label of a job, rendered.
#[derive(Debug, Clone)]
pub struct PreparedJob {
    pub labels: Vec<PreparedLabel>,
}

/// Renders every label of a job: each merge record (or one label without data), `copies` times.
/// A label with an object that cannot be drawn (bad barcode data, a missing image) is an error:
/// nothing is printed.
pub fn prepare_job(
    renderer: &mut Renderer,
    doc: &Document,
    data: Option<&MergeData>,
    opts: &JobOptions,
    now: DateTime<Local>,
) -> Result<PreparedJob, PrintError> {
    let items = job_items(data.map(|d| d.records.len()), opts.copies, opts.collate);
    // Without variables, copies of one record are identical: render each record once.
    let per_label = !doc.variables.is_empty();
    let mut by_record: HashMap<Option<usize>, PrintBitmap> = HashMap::new();
    let mut labels = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let bitmap = match by_record.get(&item.record) {
            Some(b) if !per_label => b.clone(),
            _ => {
                let values = LabelValues { doc, data, item: *item, now };
                let (bmp, warnings) = print_bitmap(renderer, doc, &|n: &str| values.get(n));
                if let Some(w) = warnings.first() {
                    let what = doc.object(w.object).map(|o| o.display_name()).unwrap_or_default();
                    return Err(PrintError::Render { index: i + 1, message: format!("{what}: {}", w.message) });
                }
                if !per_label {
                    by_record.insert(item.record, bmp.clone());
                }
                bmp
            }
        };
        if bitmap.lines as usize > MAX_LINES {
            let dpi = f64::from(doc.profile.media.dpi);
            return Err(PrintError::TooLong {
                index: i + 1,
                mm: dots_to_mm(f64::from(bitmap.lines), dpi),
                max_mm: dots_to_mm(MAX_LINES as f64, dpi),
            });
        }
        labels.push(PreparedLabel { bitmap, record: item.record });
    }
    Ok(PreparedJob { labels })
}

/// What a finished job did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JobReport {
    pub printed: usize,
    /// Labels sent that the printer did not confirm.
    pub unconfirmed: usize,
}

/// Sends a prepared job. Checks the printer's model, state and cassette first: a label designed for
/// another model is refused (its resolution and print area may differ). Between labels it checks
/// `cancel`; a cancelled chain is fed and cut so the printed labels come out.
pub fn run_job(
    backend: &mut dyn Backend,
    doc: &Document,
    job: &PreparedJob,
    opts: &JobOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<JobReport, PrintError> {
    let found = rlabels_profiles::base_model(&backend.model()).to_owned();
    if found != doc.profile.printer {
        return Err(PrintError::ModelMismatch { expected: doc.profile.printer.clone(), found });
    }
    let state = backend.query()?;
    if let Some(e) = state.error {
        return Err(PrintError::Printer(e));
    }
    if let Some(media) = state.media
        && !opts.ignore_media_mismatch
        && !rlabels_profiles::profile_fits(&doc.profile, &media)
    {
        let found = rlabels_profiles::detected_name(&doc.profile.printer, &media);
        return Err(PrintError::MediaMismatch { expected: doc.profile.media.name.clone(), found });
    }
    backend.prepare(doc.profile.media.width_code)?;

    let cut = opts.cut.unwrap_or(doc.profile.cut);
    let auto_cut = cut == CutMode::EachLabel;
    let total = job.labels.len();
    let head = backend.head_dots();
    let mut report = JobReport::default();
    for (i, label) in job.labels.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            if report.printed > 0 {
                backend.feed_and_cut()?;
            }
            return Err(PrintError::Cancelled { printed: report.printed, total });
        }
        let last = i + 1 == total;
        let lines = pack_lines(&label.bitmap, head);
        match backend.send_label(&lines, !last, auto_cut)? {
            SendOutcome::Completed => {}
            SendOutcome::Unconfirmed => report.unconfirmed += 1,
        }
        report.printed += 1;
        progress(report.printed, total);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::MockBackend;
    use rlabels_model::*;
    use rlabels_profiles::DetectedMedia;

    fn doc() -> Document {
        let mut d = Document::default();
        d.profile.length = LengthMode::Fixed { length_mm: 20.0 };
        d.profile.orientation = rlabels_model::Orientation::Horizontal;
        let id = d.alloc_id();
        d.objects.push(Object::new(id, 1.0, 2.0, 18.0, 8.0, ObjectKind::Text(TextObject { text: "{{name}}".into(), ..Default::default() })));
        d
    }

    fn tape(width_code: u8) -> Option<DetectedMedia> {
        Some(DetectedMedia { width_code, media_type: 0x01, tape_color: 1, text_color: 8 })
    }

    #[test]
    fn batch_prints_each_record_and_chains_all_but_the_last() {
        let d = doc();
        let data = MergeData::parse(b"name\nA\nB\nC\n", None, true, true);
        let opts = JobOptions { copies: 2, ..JobOptions::default() };
        let mut r = Renderer::new();
        let job = prepare_job(&mut r, &d, Some(&data), &opts, Local::now()).expect("prepare");
        assert_eq!(job.labels.len(), 6);
        let mut printer = MockBackend { media: tape(12), ..MockBackend::default() };
        let mut seen = Vec::new();
        let report = run_job(&mut printer, &d, &job, &opts, &AtomicBool::new(false), &mut |n, t| seen.push((n, t))).expect("print");
        assert_eq!(report.printed, 6);
        assert_eq!(printer.prepared, [12]);
        assert_eq!(printer.labels.iter().map(|l| l.chain).collect::<Vec<_>>(), [true, true, true, true, true, false]);
        assert!(printer.labels.iter().all(|l| l.auto_cut && l.lines.iter().all(|line| line.len() == 16)));
        assert_eq!(seen.last(), Some(&(6, 6)));
        // Different records give different labels; copies are the same.
        assert_eq!(printer.labels[0].lines, printer.labels[1].lines);
        assert_ne!(printer.labels[1].lines, printer.labels[2].lines);
    }

    #[test]
    fn chain_mode_turns_auto_cut_off() {
        let mut d = doc();
        d.profile.cut = CutMode::Chain;
        let mut r = Renderer::new();
        let opts = JobOptions { copies: 2, ..JobOptions::default() };
        let job = prepare_job(&mut r, &d, None, &opts, Local::now()).expect("prepare");
        let mut printer = MockBackend::default();
        run_job(&mut printer, &d, &job, &opts, &AtomicBool::new(false), &mut |_, _| {}).expect("print");
        assert!(printer.labels.iter().all(|l| !l.auto_cut));
        assert_eq!(printer.labels.iter().map(|l| l.chain).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn wrong_tape_is_refused_unless_ignored() {
        let d = doc();
        let mut r = Renderer::new();
        let job = prepare_job(&mut r, &d, None, &JobOptions::default(), Local::now()).expect("prepare");
        let mut printer = MockBackend { media: tape(24), ..MockBackend::default() };
        let err = run_job(&mut printer, &d, &job, &JobOptions::default(), &AtomicBool::new(false), &mut |_, _| {});
        assert!(matches!(err, Err(PrintError::MediaMismatch { .. })), "{err:?}");
        assert!(printer.labels.is_empty());
        let opts = JobOptions { ignore_media_mismatch: true, ..JobOptions::default() };
        run_job(&mut printer, &d, &job, &opts, &AtomicBool::new(false), &mut |_, _| {}).expect("print");
        assert_eq!(printer.labels.len(), 1);
    }

    #[test]
    fn another_model_is_refused() {
        let d = doc();
        let mut r = Renderer::new();
        let job = prepare_job(&mut r, &d, None, &JobOptions::default(), Local::now()).expect("prepare");
        let mut printer = MockBackend { model: Some("PT-9700PC".into()), media: tape(12), ..MockBackend::default() };
        let err = run_job(&mut printer, &d, &job, &JobOptions::default(), &AtomicBool::new(false), &mut |_, _| {});
        assert!(matches!(err, Err(PrintError::ModelMismatch { .. })), "{err:?}");
        assert!(printer.labels.is_empty());
    }

    #[test]
    fn rows_change_per_label_and_bad_barcodes_stop_the_job() {
        let mut d = doc();
        d.variables.push(Variable::data("name"));
        let data = rlabels_merge::MergeData::parse(b"name\nAlpha\nBravo\n", None, true, true);
        let mut r = Renderer::new();
        let opts = JobOptions { copies: 2, ..JobOptions::default() };
        let job = prepare_job(&mut r, &d, Some(&data), &opts, Local::now()).expect("prepare");
        assert_eq!(job.labels.len(), 4);
        assert_eq!(job.labels[0].bitmap, job.labels[1].bitmap);
        assert_ne!(job.labels[1].bitmap, job.labels[2].bitmap);

        let id = d.alloc_id();
        d.objects.push(Object::new(id, 1.0, 1.0, 10.0, 8.0, ObjectKind::Barcode(BarcodeObject::new(Symbology::Ean13, "x"))));
        assert!(matches!(prepare_job(&mut r, &d, None, &opts, Local::now()), Err(PrintError::Render { index: 1, .. })));
    }

    #[test]
    fn cancel_feeds_out_what_was_printed() {
        let d = doc();
        let mut r = Renderer::new();
        let opts = JobOptions { copies: 3, ..JobOptions::default() };
        let job = prepare_job(&mut r, &d, None, &opts, Local::now()).expect("prepare");
        let mut printer = MockBackend::default();
        let cancel = AtomicBool::new(false);
        let err = run_job(&mut printer, &d, &job, &opts, &cancel, &mut |n, _| {
            if n == 1 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(matches!(err, Err(PrintError::Cancelled { printed: 1, total: 3 })));
        assert_eq!(printer.feeds, 1);
    }
}
