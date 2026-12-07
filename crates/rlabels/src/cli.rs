//! The command line: `print`, `printers`, `status` and `udev-rules`.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use rlabels_merge::{MergeData, resolve_source};
use rlabels_model::{CutMode, MergeSettings};
use rlabels_printer::{Backend, JobOptions, MockBackend, PtouchBackend, discover, prepare_job, run_job};
use rlabels_render::Renderer;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

#[derive(Parser)]
#[command(name = "rlabels", version, about = "Label designer for Brother P-touch printers")]
pub struct Cli {
    /// A design to open in the designer.
    pub file: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Print a design, once or once per record of merge data.
    Print(PrintArgs),
    /// List the P-touch printers on USB.
    Printers,
    /// Show a printer's state and the inserted tape.
    Status {
        /// The printer's USB location (BUS:ADDRESS, from `rlabels printers`).
        #[arg(long)]
        printer: Option<String>,
    },
    /// Print the udev rule that lets the logged-in user use every supported printer without root.
    UdevRules,
    /// Print the manual page (roff), for packaging.
    #[command(hide = true)]
    Man,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Cut {
    /// Cut after every label.
    Each,
    /// No cut between labels; cut after the last.
    Chain,
}

#[derive(clap::Args)]
pub struct PrintArgs {
    /// The .rlabel design.
    pub design: PathBuf,
    /// Merge data (CSV/TSV); overrides the design's own merge source.
    #[arg(long)]
    pub csv: Option<PathBuf>,
    /// Field delimiter of the merge data (sniffed when left out).
    #[arg(long)]
    pub delimiter: Option<char>,
    /// The merge data has no header row; fields are named 1, 2, ...
    #[arg(long)]
    pub no_header: bool,
    /// Copies of each label.
    #[arg(long, default_value_t = 1)]
    pub copies: u32,
    /// Repeat the whole set per copy instead of each record's copies together.
    #[arg(long)]
    pub collate: bool,
    /// Cutting (default: the design's setting).
    #[arg(long, value_enum)]
    pub cut: Option<Cut>,
    /// The printer's USB location (BUS:ADDRESS); default: the only one connected.
    #[arg(long)]
    pub printer: Option<String>,
    /// Print even if the printer reports a different tape.
    #[arg(long)]
    pub ignore_media: bool,
    /// Switch the design to the connected printer's model first, when it is designed for another
    /// model (the tape and layout stay; check the result with --png-dir).
    #[arg(long)]
    pub retarget: bool,
    /// Render and check everything, but send nothing to a printer.
    #[arg(long)]
    pub dry_run: bool,
    /// Also write each label as it would print (black and white PNG) into this folder.
    #[arg(long)]
    pub png_dir: Option<PathBuf>,
}

/// Runs a subcommand; returns the exit code.
pub fn run(command: Command) -> i32 {
    let result = match command {
        Command::Print(args) => print(&args),
        Command::Printers => printers(),
        Command::Status { printer } => status(printer.as_deref()),
        Command::UdevRules => {
            print!("{}", udev_rules());
            Ok(())
        }
        Command::Man => {
            print!("{}", man_page());
            Ok(())
        }
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("rlabels: {e:#}");
            1
        }
    }
}

fn print(args: &PrintArgs) -> Result<()> {
    let mut doc = rlabels_model::file::load(&args.design).with_context(|| format!("cannot open {}", args.design.display()))?;
    let mut backend: Box<dyn Backend> = if args.dry_run {
        Box::new(MockBackend { model: Some(doc.profile.printer.clone()), ..MockBackend::default() })
    } else {
        Box::new(PtouchBackend::open(args.printer.as_deref())?)
    };
    let model = rlabels_profiles::base_model(&backend.model()).to_owned();
    if model != doc.profile.printer {
        if !args.retarget {
            bail!("the design is for a {}, but the printer is a {model}; use --retarget to switch the design to it", doc.profile.printer);
        }
        doc.profile = rlabels_profiles::retarget(&doc.profile, &model).with_context(|| format!("no tape list for the {model}"))?;
        eprintln!("design switched to the {model}");
    }
    let data = match (&args.csv, &doc.merge) {
        (Some(csv), _) => {
            let settings = MergeSettings { source: csv.to_string_lossy().into_owned(), delimiter: args.delimiter, has_header: !args.no_header };
            Some(MergeData::load(csv, &settings)?)
        }
        (None, Some(settings)) => {
            let mut settings = settings.clone();
            if args.delimiter.is_some() {
                settings.delimiter = args.delimiter;
            }
            if args.no_header {
                settings.has_header = false;
            }
            Some(MergeData::load(&resolve_source(Some(&args.design), &settings), &settings)?)
        }
        (None, None) => None,
    };
    if let Some(d) = &data
        && d.records.is_empty()
    {
        bail!("the merge data has no records");
    }
    let opts = JobOptions {
        copies: args.copies,
        collate: args.collate,
        cut: args.cut.map(|c| match c {
            Cut::Each => CutMode::EachLabel,
            Cut::Chain => CutMode::Chain,
        }),
        ignore_media_mismatch: args.ignore_media,
    };
    let mut renderer = Renderer::new();
    let job = prepare_job(&mut renderer, &doc, data.as_ref(), &opts, chrono::Local::now())?;
    eprintln!("{} label(s) on {}, {}", job.labels.len(), doc.profile.printer, doc.profile.media.name);

    if let Some(dir) = &args.png_dir {
        std::fs::create_dir_all(dir)?;
        for (i, label) in job.labels.iter().enumerate() {
            let png = label.bitmap.to_png().map_err(anyhow::Error::msg)?;
            let path = dir.join(format!("label-{:04}.png", i + 1));
            std::fs::write(&path, png).with_context(|| format!("cannot write {}", path.display()))?;
        }
        eprintln!("wrote {} PNG file(s) to {}", job.labels.len(), dir.display());
    }

    let cancel = AtomicBool::new(false);
    let tty = std::io::IsTerminal::is_terminal(&std::io::stderr());
    let report = run_job(backend.as_mut(), &doc, &job, &opts, &cancel, &mut |done, total| {
        if tty {
            eprint!("\rprinted {done}/{total}");
        } else {
            eprintln!("printed {done}/{total}");
        }
    })?;
    if tty {
        eprintln!();
    }
    if args.dry_run {
        eprintln!("dry run: nothing was sent to a printer");
    } else if report.unconfirmed > 0 {
        eprintln!("{} label(s) sent without confirmation from the printer; check it has stopped before printing again", report.unconfirmed);
    }
    Ok(())
}

fn printers() -> Result<()> {
    let devices = discover();
    if devices.is_empty() {
        println!("no Brother printers on USB");
    }
    for d in devices {
        println!("{}  {}  {}", d.location, d.usb_id, d.model.as_deref().unwrap_or("(not a supported model)"));
    }
    Ok(())
}

fn status(printer: Option<&str>) -> Result<()> {
    let mut backend = PtouchBackend::open(printer)?;
    let state = backend.query()?;
    println!("printer: {}", state.model);
    match state.media {
        Some(m) => {
            println!("tape:    {}", rlabels_profiles::detected_name(&state.model, &m));
        }
        None => println!("tape:    not reported"),
    }
    if let Some(e) = state.error {
        println!("error:   {e}");
    }
    Ok(())
}

/// The udev rule file: one line per USB id ptouch-rs supports (`packaging/linux/60-rlabels-ptouch.rules`).
/// The manual page, generated from the command line definition.
pub fn man_page() -> String {
    use clap::CommandFactory;
    let mut out = Vec::new();
    #[allow(clippy::expect_used)]
    clap_mangen::Man::new(Cli::command()).render(&mut out).expect("writing to a Vec");
    String::from_utf8_lossy(&out).into_owned()
}

pub fn udev_rules() -> String {
    let mut out = String::from(
        "# udev rule for rlabels: lets the logged-in user print to a Brother P-touch over USB\n\
         # without root. The .deb installs it to /usr/lib/udev/rules.d/; from the tarball,\n\
         # install.sh puts it in /etc/udev/rules.d/. Then run:\n\
         #   udevadm control --reload-rules && udevadm trigger\n\
         #\n\
         # Generated by `rlabels udev-rules` from ptouch-rs' device table; do not edit.\n",
    );
    for (name, vid, pid) in rlabels_printer::supported_usb_ids() {
        out.push_str(&format!(
            "\n# {name}\nSUBSYSTEM==\"usb\", ATTR{{idVendor}}==\"{vid:04x}\", ATTR{{idProduct}}==\"{pid:04x}\", MODE=\"0660\", TAG+=\"uaccess\"\n"
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn packaged_udev_rule_is_current() {
        let packaged = include_str!("../../../packaging/linux/60-rlabels-ptouch.rules");
        assert_eq!(packaged, super::udev_rules(), "run: cargo run -q -- udev-rules > packaging/linux/60-rlabels-ptouch.rules");
    }

    /// The AppStream metainfo lists every supported printer, so software centres can suggest
    /// rlabels when one is plugged in.
    #[test]
    fn metainfo_lists_every_printer() {
        let metainfo = include_str!("../../../packaging/linux/io.github.sim0nx.rlabels.metainfo.xml");
        let listed = metainfo.matches("<modalias>").count();
        let ids = rlabels_printer::supported_usb_ids();
        for (name, vid, pid) in &ids {
            let line = format!("<modalias>usb:v{vid:04X}p{pid:04X}d*</modalias>");
            assert!(metainfo.contains(&line), "{name}: add {line} to the metainfo's <provides>");
        }
        assert_eq!(listed, ids.len(), "the metainfo lists printers ptouch-rs no longer supports");
    }
}
