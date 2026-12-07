//! rlabels: a label designer for Brother P-touch printers. Without a subcommand it opens the
//! designer; `rlabels print` prints a design (with merge data) from the command line.
//!
//! The designer is built on iced: menu bar, toolbar, tools and objects on the left, the label in
//! the middle, the inspector on the right, the data table at the bottom and a status bar.

mod canvas;
mod cli;
mod datatable;
mod dialogs;
mod icons;
mod inspector;
mod menu;
mod panels;
mod printing;
mod settings;
mod variables;
mod widgets;

use clap::Parser;
use iced::widget::{center, column, container, mouse_area, opaque, row, rule, stack, text, text_editor};
use iced::{Background, Border, Color, Element, Length, Subscription, Task, Theme, keyboard, window};
use rlabels_editor::{Align, Anchor, Editor, Tool};
use rlabels_merge::{LabelItem, LabelValues, MergeData};
use rlabels_model::{CutMode, Document, HAlign, ObjectId, ObjectKind, Orientation, Symbology, VAlign};
use rlabels_profiles::Preset;
use rlabels_render::Renderer;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use widgets::{ERROR, LINE, PANEL};

fn main() {
    let args = cli::Cli::parse();
    if let Some(command) = args.command {
        std::process::exit(cli::run(command));
    }
    let file = args.file;
    let result = iced::application(move || App::new(file.clone()), App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(|_: &App| Theme::Light)
        .window(window::Settings {
            size: iced::Size::new(1280.0, 860.0),
            icon: app_icon(),
            platform_specific: window::settings::PlatformSpecific { application_id: "io.github.sim0nx.rlabels".to_owned(), ..Default::default() },
            ..window::Settings::default()
        })
        .exit_on_close_request(false)
        .run();
    if let Err(e) = result {
        eprintln!("rlabels: {e}");
        std::process::exit(1);
    }
}

/// The window icon (the packaged app icon).
fn app_icon() -> Option<window::Icon> {
    let png = include_bytes!("../../../packaging/linux/icons/io.github.sim0nx.rlabels-128.png");
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    window::icon::from_rgba(img.into_raw(), w, h).ok()
}

/// What to do once unsaved changes are saved or dropped.
#[derive(Debug, Clone, PartialEq)]
pub enum After {
    Nothing,
    New,
    Open,
    OpenPath(PathBuf),
    Close,
}

/// Where a picked image file goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageTarget {
    /// A new image element with its top left here (mm).
    New((f64, f64)),
    /// The selected image element's picture.
    Replace(ObjectId),
}

/// A number field of the panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Num {
    X,
    Y,
    W,
    H,
    Rotation,
    FontSize,
    LineSpacing,
    MinLength,
    FixedLength,
    Leading,
    Trailing,
    LineWidth,
    OutlineWidth,
    Radius,
    Threshold,
    Copies,
}

impl Num {
    const ALL: [Num; 16] = [
        Num::X,
        Num::Y,
        Num::W,
        Num::H,
        Num::Rotation,
        Num::FontSize,
        Num::LineSpacing,
        Num::MinLength,
        Num::FixedLength,
        Num::Leading,
        Num::Trailing,
        Num::LineWidth,
        Num::OutlineWidth,
        Num::Radius,
        Num::Threshold,
        Num::Copies,
    ];

    /// The id of the field's text input, to ask whether it has focus.
    pub fn widget_id(self) -> iced::widget::Id {
        iced::widget::Id::from(format!("num-{self:?}"))
    }

    /// One step of the field: Shift makes it ten times bigger, Ctrl or Alt ten times smaller
    /// (whole-number fields keep a step of at least 1).
    pub fn step(self, m: keyboard::Modifiers) -> f64 {
        let (base, whole): (f64, bool) = match self {
            Num::Rotation | Num::Threshold | Num::Copies => (1.0, true),
            Num::LineSpacing | Num::LineWidth | Num::OutlineWidth => (0.05, false),
            Num::Radius => (0.1, false),
            // Positions, sizes and margins in mm; the font size in pt.
            _ => (0.5, false),
        };
        let k = if m.shift() {
            10.0
        } else if m.control() || m.alt() {
            0.1
        } else {
            1.0
        };
        if whole { (base * k).max(1.0) } else { base * k }
    }
}

/// A number field whose label is being dragged.
#[derive(Debug, Clone, Copy)]
pub struct Scrub {
    pub field: Num,
    /// The pointer's x where the drag started, once known.
    pub origin: Option<f32>,
    /// Steps applied so far.
    pub applied: i32,
}

/// Pointer travel per step while dragging a field's label.
const SCRUB_PX: f32 = 4.0;

/// A change to the label setup.
#[derive(Debug, Clone)]
pub enum ProfileEdit {
    Preset(usize),
    Model(String),
    Tape(String),
    Orientation(Orientation),
    Grows(bool),
    Cut(CutMode),
}

/// A change to the selected element.
#[derive(Debug, Clone)]
pub enum ObjEdit {
    Name(String),
    Locked(bool),
    Visible(bool),
    Family(String),
    Bold(bool),
    Italic(bool),
    Underline(bool),
    HAlign(HAlign),
    VAlign(VAlign),
    Wrap(bool),
    Shrink(bool),
    Symbology(Symbology),
    Data(String),
    ShowText(bool),
    Outline(bool),
    Filled(bool),
    Fit(rlabels_model::Fit),
    Dither(bool),
}

#[derive(Debug, Clone)]
pub enum Message {
    // Files and the window.
    New,
    Open,
    Opened(Option<PathBuf>),
    Save,
    SaveAs,
    SaveTo(Option<PathBuf>, After),
    Quit,
    CloseRequested,
    Unsaved(Option<bool>),
    OpenRecent(PathBuf),
    ExportPng,
    ExportPngTo(Option<PathBuf>),
    Settings(settings::SettingsMsg),
    // Menus and keys.
    Menu(Option<menu::Menu>),
    /// The pointer moved onto a menu title: switch to it if a menu is open.
    MenuHover(menu::Menu),
    MenuCommand(Box<Message>),
    Key(keyboard::Event),
    // Editing.
    Undo,
    Redo,
    Delete,
    Cut,
    Copy,
    Paste,
    Duplicate,
    SelectAll,
    Restack(bool, bool),
    Tool(Tool),
    Pick(ObjectId),
    ToggleVisible(ObjectId),
    ToggleLock(ObjectId),
    /// Moves the selection in the print area; `None` keeps that axis.
    Place(Option<Anchor>, Option<Anchor>),
    FillTape,
    Align(Align),
    Distribute(bool),
    Number(Num, String),
    /// The wheel over a number field, in lines (up is positive).
    NumWheel(Num, f32),
    /// Up/Down pressed: the number field that has focus, if any, and the steps.
    NumKey(Option<Num>, f64),
    ScrubStart(Num),
    ScrubMove(f32),
    ScrubEnd,
    Profile(ProfileEdit),
    Object(ObjEdit),
    TextAction(text_editor::Action),
    Var(variables::VarMsg),
    ReplaceImage,
    ImagePicked(Option<PathBuf>, ImageTarget),
    // The canvas.
    Canvas(canvas::Input),
    ZoomIn,
    ZoomOut,
    ZoomFit,
    Grid,
    Snap,
    PrintPreview,
    // The data table.
    LoadData,
    DataPicked(Option<PathBuf>),
    ReloadData,
    RemoveData,
    HeaderRow(bool),
    Delimiter(Option<char>),
    PreviewRow(bool),
    Row(usize),
    MapColumn(String, Option<String>),
    // The printer.
    Printer(printing::PrinterMsg),
}

/// Loaded merge data and the row the canvas shows.
#[derive(Default)]
pub struct MergeState {
    pub data: Option<MergeData>,
    pub error: Option<String>,
    /// The row the canvas shows; `None` shows the placeholders.
    pub record: Option<usize>,
    pub generation: u64,
}

pub struct App {
    pub ed: Editor,
    pub renderer: RefCell<Renderer>,
    pub fonts: Vec<String>,
    pub presets: Vec<Preset>,
    pub view: canvas::View,
    pub gesture: canvas::Gesture,
    pub preview: RefCell<Option<canvas::Preview>>,
    /// Where the label was drawn last, for zooming from the toolbar.
    pub placed: Cell<canvas::Placement>,
    pub merge: MergeState,
    pub printer: printing::PrinterPanel,
    pub menu: Option<menu::Menu>,
    pub ask_unsaved: Option<After>,
    pub status: String,
    /// Number fields being typed in, by field.
    pub drafts: HashMap<Num, String>,
    /// The text of the selected text element, as the editor widget holds it.
    pub text: text_editor::Content,
    pub settings: Option<settings::SettingsDialog>,
    /// The name typed for a new variable.
    pub new_variable: String,
    /// A date variable's day offset being typed: the variable and the text.
    pub var_draft: Option<(String, String)>,
    /// Set by the image tool: ask for a file and place it here.
    pub place_image: Option<(f64, f64)>,
    /// Recently opened or saved files, newest first.
    pub recent: Vec<PathBuf>,
    /// The printer model of the last label set up, for new labels when no printer is connected.
    pub last_model: String,
    /// The modifier keys held now.
    pub modifiers: keyboard::Modifiers,
    pub scrub: Option<Scrub>,
    /// Wheel travel not yet turned into a step (touchpads send fractions of a line).
    pub wheel: f32,
}

fn last_model_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("printer-model"))
}

fn load_last_model() -> String {
    last_model_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| rlabels_profiles::printer_model(s).is_some())
        .unwrap_or_else(|| rlabels_model::DEFAULT_PRINTER.to_owned())
}

const RECENT_MAX: usize = 10;

fn recent_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("recent.json"))
}

fn load_recent() -> Vec<PathBuf> {
    recent_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok()).unwrap_or_default()
}

const IMAGE_TYPES: [&str; 7] = ["png", "jpg", "jpeg", "bmp", "gif", "webp", "svg"];

/// The app's settings folder: `~/.config/rlabels` on Linux, `%APPDATA%\\rlabels` on Windows,
/// `~/Library/Application Support/rlabels` on macOS.
fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("rlabels"))
}

impl App {
    fn new(file: Option<PathBuf>) -> (Self, Task<Message>) {
        let mut renderer = Renderer::new();
        let fonts = renderer.font_families();
        // The user presets.
        let presets = settings::presets_path().and_then(|p| rlabels_profiles::load_presets(&p).ok()).unwrap_or_default();
        let mut app = App {
            ed: Editor::new(Document::default(), None),
            renderer: RefCell::new(renderer),
            fonts,
            presets,
            view: canvas::View::default(),
            gesture: canvas::Gesture::None,
            preview: RefCell::new(None),
            placed: Cell::new(canvas::Placement::default()),
            merge: MergeState::default(),
            printer: printing::PrinterPanel::default(),
            menu: None,
            ask_unsaved: None,
            status: String::new(),
            drafts: HashMap::new(),
            text: text_editor::Content::new(),
            settings: None,
            new_variable: String::new(),
            var_draft: None,
            place_image: None,
            recent: load_recent(),
            last_model: load_last_model(),
            modifiers: keyboard::Modifiers::default(),
            scrub: None,
            wheel: 0.0,
        };
        app.printer.refresh();
        let profile = app.new_label_profile(app.ed.doc.profile.clone());
        app.ed = Editor::new(Document::new(profile), None);
        if let Some(path) = file {
            app.open_path(&path);
        }
        (app, Task::none())
    }

    fn title(&self) -> String {
        let name = self.ed.title();
        if self.ed.history.is_dirty() { format!("{name} (unsaved) — rlabels") } else { format!("{name} — rlabels") }
    }

    fn subscription(&self) -> Subscription<Message> {
        let scrub = if self.scrub.is_some() {
            iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => Some(Message::ScrubMove(position.x)),
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => Some(Message::ScrubEnd),
                _ => None,
            })
        } else {
            Subscription::none()
        };
        Subscription::batch([keyboard::listen().map(Message::Key), window::close_requests().map(|_| Message::CloseRequested), scrub])
    }

    /// Placeholder values for the canvas: the previewed data row, samples and dates.
    pub fn values(&self) -> impl Fn(&str) -> Option<String> + '_ {
        let now = chrono::Local::now();
        let record = self.preview_record();
        move |name: &str| {
            LabelValues { doc: &self.ed.doc, data: self.merge.data.as_ref(), item: LabelItem { record, index: record.unwrap_or(0) as u64 }, now }
                .get(name)
        }
    }

    pub fn preview_record(&self) -> Option<usize> {
        let data = self.merge.data.as_ref()?;
        self.merge.record.filter(|r| *r < data.records.len())
    }

    fn open_path(&mut self, path: &Path) {
        match rlabels_model::file::load(path) {
            Ok(doc) => {
                self.ed = Editor::new(doc, Some(path.to_owned()));
                self.view.fit = true;
                self.reload_merge();
                self.remember(path);
                self.status = format!("Opened {}", path.display());
            }
            Err(e) => self.status = format!("Cannot open {}: {e}", path.display()),
        }
    }

    fn save_to(&mut self, path: &Path) -> bool {
        let mut path = path.to_owned();
        if path.extension().is_none() {
            path.set_extension(rlabels_model::file::EXTENSION);
        }
        let thumb =
            self.renderer.borrow_mut().render(&self.ed.doc, &rlabels_render::no_values, rlabels_render::RenderOptions::preview(150.0)).to_png().ok();
        if let Some(m) = &mut self.ed.doc.merge {
            let abs = rlabels_merge::resolve_source(self.ed.path.as_deref(), m);
            m.source = rlabels_merge::relative_source(Some(&path), &abs);
        }
        match rlabels_model::file::save(&self.ed.doc, &path, thumb.as_deref()) {
            Ok(()) => {
                self.ed.path = Some(path.clone());
                self.ed.history.mark_saved();
                self.remember(&path);
                self.status = format!("Saved {}", path.display());
                true
            }
            Err(e) => {
                self.status = format!("Cannot save {}: {e}", path.display());
                false
            }
        }
    }

    /// The printer model a new label is for: the connected printer's, else the last one used.
    fn new_label_model(&self) -> String {
        self.printer.connected_model().unwrap_or_else(|| self.last_model.clone())
    }

    /// `profile` moved to the model a new label is for.
    fn new_label_profile(&self, profile: rlabels_model::LabelProfile) -> rlabels_model::LabelProfile {
        let model = self.new_label_model();
        if profile.printer == model { profile } else { rlabels_profiles::retarget(&profile, &model).unwrap_or(profile) }
    }

    /// Stores the current label's printer model as the last one used, when it changed.
    fn note_model(&mut self) {
        if self.ed.doc.profile.printer == self.last_model || rlabels_profiles::printer_model(&self.ed.doc.profile.printer).is_none() {
            return;
        }
        self.last_model = self.ed.doc.profile.printer.clone();
        if let Some(file) = last_model_path() {
            let _ = file.parent().map(std::fs::create_dir_all);
            if let Err(e) = std::fs::write(&file, &self.last_model) {
                log::warn!("cannot store the printer model in {}: {e}", file.display());
            }
        }
    }

    /// Puts `path` first in the recent files and stores the list (best effort).
    fn remember(&mut self, path: &Path) {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(RECENT_MAX);
        if let Some(file) = recent_path()
            && let Ok(json) = serde_json::to_vec_pretty(&self.recent)
        {
            let _ = file.parent().map(std::fs::create_dir_all);
            if let Err(e) = std::fs::write(&file, json) {
                log::warn!("cannot store recent files in {}: {e}", file.display());
            }
        }
    }

    fn export_png(&mut self, path: &Path) {
        let mut path = path.to_owned();
        if path.extension().is_none() {
            path.set_extension("png");
        }
        let out = {
            let values = self.values();
            self.renderer.borrow_mut().render(&self.ed.doc, &values, rlabels_render::RenderOptions::preview(300.0))
        };
        self.status = match out.to_png().map_err(std::io::Error::other).and_then(|png| std::fs::write(&path, png)) {
            Ok(()) => format!("Exported {}", path.display()),
            Err(e) => format!("Cannot export {}: {e}", path.display()),
        };
    }

    /// Adds the picked image file as a new element or as the selected element's picture.
    fn image_picked(&mut self, path: &Path, target: ImageTarget) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.status = format!("Cannot read {}: {e}", path.display());
                return;
            }
        };
        let name = path.file_name().map_or_else(|| "image".to_owned(), |n| n.to_string_lossy().into_owned());
        match target {
            ImageTarget::New(at) => {
                let side = (self.ed.doc.profile.media.printable_width_mm() * 0.8).max(3.0);
                let mut key = String::new();
                self.ed.edit("Add image", |doc| key = doc.add_asset(&name, bytes));
                let kind = ObjectKind::Image(rlabels_model::ImageObject {
                    asset: key,
                    fit: rlabels_model::Fit::Contain,
                    monochrome: rlabels_model::Monochrome::Dither,
                });
                self.ed.add_object(kind, (at.0, at.1, side, side));
            }
            ImageTarget::Replace(id) => self.ed.edit("Replace image", |doc| {
                let key = doc.add_asset(&name, bytes);
                if let Some(rlabels_model::Object { kind: ObjectKind::Image(img), .. }) = doc.object_mut(id) {
                    img.asset = key;
                }
                doc.prune_assets();
            }),
        }
    }

    /// Saves, asking for a file when the document has none, then runs `after`.
    fn save(&mut self, after: After) -> Task<Message> {
        match self.ed.path.clone() {
            Some(p) => {
                if self.save_to(&p) {
                    self.run_after(after)
                } else {
                    Task::none()
                }
            }
            None => ask_save_path(&self.ed.title(), after),
        }
    }

    /// Runs `after` now, or asks about unsaved changes first.
    fn guarded(&mut self, after: After) -> Task<Message> {
        if self.ed.history.is_dirty() {
            self.ask_unsaved = Some(after);
            Task::none()
        } else {
            self.run_after(after)
        }
    }

    fn run_after(&mut self, after: After) -> Task<Message> {
        match after {
            After::Nothing => Task::none(),
            After::New => {
                let profile = self.new_label_profile(self.ed.doc.profile.clone());
                self.ed = Editor::new(Document::new(profile), None);
                self.view.fit = true;
                self.reload_merge();
                Task::none()
            }
            After::Open => {
                let dialog = rfd::AsyncFileDialog::new().set_title("Open label").add_filter("rlabels label", &[rlabels_model::file::EXTENSION]);
                crate::dialogs::pick_file(dialog, Message::Opened)
            }
            After::OpenPath(path) => {
                self.open_path(&path);
                Task::none()
            }
            After::Close => iced::exit(),
        }
    }

    /// Reads the document's data file again.
    pub fn reload_merge(&mut self) {
        self.merge.generation += 1;
        let Some(settings) = self.ed.doc.merge.clone() else {
            self.merge.data = None;
            self.merge.error = None;
            return;
        };
        let path = rlabels_merge::resolve_source(self.ed.path.as_deref(), &settings);
        match MergeData::load(&path, &settings) {
            Ok(d) => {
                self.merge.record = if d.records.is_empty() { None } else { Some(self.merge.record.unwrap_or(0).min(d.records.len() - 1)) };
                self.merge.data = Some(d);
                self.merge.error = None;
            }
            Err(e) => {
                self.merge.data = None;
                self.merge.error = Some(e.to_string());
            }
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if !matches!(message, Message::Number(..)) {
            self.drafts.clear();
        }
        if !matches!(message, Message::Var(variables::VarMsg::Offset(..))) {
            self.var_draft = None;
        }
        let task = self.handle(message);
        self.sync_text();
        self.note_model();
        task
    }

    /// Keeps the text editor widget in step with the selected text element.
    fn sync_text(&mut self) {
        let current = match self.ed.single().map(|o| &o.kind) {
            Some(ObjectKind::Text(t)) => t.text.clone(),
            _ => String::new(),
        };
        if self.text.text() != current {
            self.text = text_editor::Content::with_text(&current);
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::New => return self.guarded(After::New),
            Message::Open => return self.guarded(After::Open),
            Message::Opened(Some(path)) => self.open_path(&path),
            Message::Save => return self.save(After::Nothing),
            Message::SaveAs => return ask_save_path(&self.ed.title(), After::Nothing),
            Message::SaveTo(Some(path), after) => {
                if self.save_to(&path) {
                    return self.run_after(after);
                }
            }
            Message::Quit | Message::CloseRequested => return self.guarded(After::Close),
            Message::Unsaved(answer) => {
                let after = self.ask_unsaved.take().unwrap_or(After::Nothing);
                match answer {
                    Some(true) => return self.save(after),
                    Some(false) => return self.run_after(after),
                    None => {}
                }
            }
            Message::OpenRecent(path) => return self.guarded(After::OpenPath(path)),
            Message::ExportPng => {
                let name = format!("{}.png", self.ed.title().trim_end_matches(".rlabel"));
                let dialog = rfd::AsyncFileDialog::new().set_title("Export PNG").add_filter("PNG image", &["png"]).set_file_name(name);
                return crate::dialogs::save_file(dialog, Message::ExportPngTo);
            }
            Message::ExportPngTo(Some(path)) => self.export_png(&path),
            Message::Settings(m) => return settings::update(self, m),
            Message::Opened(None)
            | Message::SaveTo(None, _)
            | Message::DataPicked(None)
            | Message::ExportPngTo(None)
            | Message::ImagePicked(None, _) => {}
            Message::Menu(m) => self.menu = m,
            Message::MenuHover(m) => {
                if self.menu.is_some() {
                    self.menu = Some(m);
                }
            }
            Message::MenuCommand(m) => {
                self.menu = None;
                return self.handle(*m);
            }
            Message::Key(event) => return self.key(&event),
            Message::Undo => self.ed.undo(),
            Message::Redo => self.ed.redo(),
            Message::Delete => self.ed.delete_selection(),
            Message::Cut => self.ed.cut(),
            Message::Copy => self.ed.copy(),
            Message::Paste => self.ed.paste(),
            Message::Duplicate => self.ed.duplicate(),
            Message::SelectAll => self.ed.select_all(),
            Message::Restack(up, all) => self.ed.restack(up, all),
            Message::Tool(t) => self.ed.tool = t,
            Message::Pick(id) => self.ed.selection = vec![id],
            Message::ToggleVisible(id) => self.edit_object_by(id, "Show or hide", |o| o.visible = !o.visible),
            Message::ToggleLock(id) => self.edit_object_by(id, "Lock", |o| o.locked = !o.locked),
            Message::Place(x, y) => self.ed.place(x, y),
            Message::FillTape => self.ed.fill_tape_width(),
            Message::Align(a) => self.ed.align(a),
            Message::Distribute(h) => self.ed.distribute(h),
            Message::Number(field, value) => self.number(field, value),
            Message::NumWheel(field, lines) => {
                self.wheel += lines;
                let steps = self.wheel.trunc();
                if steps != 0.0 {
                    self.wheel -= steps;
                    self.step_number(field, f64::from(steps));
                }
            }
            Message::NumKey(Some(field), steps) => self.step_number(field, steps),
            Message::NumKey(None, steps) => self.ed.nudge(0.0, -steps * if self.modifiers.shift() { 0.1 } else { 1.0 }),
            Message::ScrubStart(field) => self.scrub = Some(Scrub { field, origin: None, applied: 0 }),
            Message::ScrubMove(x) => {
                if let Some(sc) = &mut self.scrub {
                    let origin = *sc.origin.get_or_insert(x);
                    let total = ((x - origin) / SCRUB_PX) as i32;
                    let (field, delta) = (sc.field, total - sc.applied);
                    sc.applied = total;
                    if delta != 0 {
                        self.step_number(field, f64::from(delta));
                    }
                }
            }
            Message::ScrubEnd => self.scrub = None,
            Message::Profile(p) => self.profile(p),
            Message::Object(e) => self.object(e),
            Message::TextAction(action) => self.text_action(action),
            Message::Var(m) => self.variable(m),
            Message::ReplaceImage => {
                if let Some(id) = self.ed.single().filter(|o| matches!(o.kind, ObjectKind::Image(_))).map(|o| o.id) {
                    return pick_image("Replace image", ImageTarget::Replace(id));
                }
            }
            Message::ImagePicked(Some(path), target) => self.image_picked(&path, target),
            Message::Canvas(input) => {
                canvas::input(self, input);
                if let Some(at) = self.place_image.take() {
                    return pick_image("Add image", ImageTarget::New(at));
                }
            }
            Message::ZoomIn => canvas::zoom(self, 1.25, None),
            Message::ZoomOut => canvas::zoom(self, 0.8, None),
            Message::ZoomFit => self.view.fit = true,
            Message::Grid => self.view.grid = !self.view.grid,
            Message::Snap => self.view.snap = !self.view.snap,
            Message::PrintPreview => self.view.print_preview = !self.view.print_preview,
            Message::LoadData
            | Message::DataPicked(Some(_))
            | Message::ReloadData
            | Message::RemoveData
            | Message::HeaderRow(_)
            | Message::Delimiter(_)
            | Message::PreviewRow(_)
            | Message::Row(_)
            | Message::MapColumn(..) => return datatable::update(self, message),
            Message::Printer(m) => return printing::update(self, m),
        }
        Task::none()
    }

    fn key(&mut self, event: &keyboard::Event) -> Task<Message> {
        use keyboard::key::Named;
        if let keyboard::Event::ModifiersChanged(m) = event {
            self.modifiers = *m;
        }
        let keyboard::Event::KeyPressed { key, modifiers, .. } = event else { return Task::none() };
        self.modifiers = *modifiers;
        let (cmd, shift) = (modifiers.command(), modifiers.shift());
        let message = match key.as_ref() {
            keyboard::Key::Character(c) if cmd => match (c, shift) {
                ("n", _) => Message::New,
                ("o", _) => Message::Open,
                ("s", false) => Message::Save,
                ("s", true) => Message::SaveAs,
                ("z", false) => Message::Undo,
                ("z", true) | ("y", _) => Message::Redo,
                ("p", _) => Message::Printer(printing::PrinterMsg::OpenDialog),
                ("a", _) => Message::SelectAll,
                ("x", _) => Message::Cut,
                ("c", _) => Message::Copy,
                ("v", _) => Message::Paste,
                ("e", _) => Message::ExportPng,
                (",", _) => Message::Settings(settings::SettingsMsg::Open),
                ("d", _) => Message::Duplicate,
                ("0", _) => Message::ZoomFit,
                ("+" | "=", _) => Message::ZoomIn,
                ("-", _) => Message::ZoomOut,
                ("q", _) => Message::Quit,
                _ => return Task::none(),
            },
            keyboard::Key::Named(Named::Delete | Named::Backspace) => Message::Delete,
            keyboard::Key::Named(Named::Escape) => {
                if self.settings.take().is_some() || self.menu.take().is_some() {
                    return Task::none();
                }
                self.ed.selection.clear();
                self.ed.tool = Tool::Select;
                return Task::none();
            }
            keyboard::Key::Named(n @ (Named::ArrowUp | Named::ArrowDown)) => {
                // Steps the number field that has focus; without one, nudges the selection.
                let steps = if n == Named::ArrowUp { 1.0 } else { -1.0 };
                let probes = Num::ALL.map(|f| iced::widget::operation::is_focused(f.widget_id()).map(move |yes| yes.then_some(f)));
                return Task::batch(probes).collect().map(move |found| Message::NumKey(found.into_iter().flatten().next(), steps));
            }
            keyboard::Key::Named(n @ (Named::ArrowLeft | Named::ArrowRight)) => {
                let step = if shift { 0.1 } else { 1.0 };
                let dx = if n == Named::ArrowLeft { -step } else { step };
                self.ed.nudge(dx, 0.0);
                return Task::none();
            }
            _ => return Task::none(),
        };
        self.handle(message)
    }

    fn edit_object_by(&mut self, id: ObjectId, label: &str, f: impl FnOnce(&mut rlabels_model::Object)) {
        self.ed.edit(label, |d| {
            if let Some(o) = d.object_mut(id) {
                f(o);
            }
        });
    }

    fn view(&self) -> Element<'_, Message> {
        let left = container(
            iced::widget::scrollable(container(panels::left(self)).padding(iced::Padding { right: 12.0, ..iced::Padding::ZERO }))
                .height(Length::Fill),
        )
        .width(240)
        .height(Length::Fill)
        .padding(8)
        .style(panel);
        let right = container(
            iced::widget::scrollable(container(inspector::view(self)).padding(iced::Padding { right: 12.0, ..iced::Padding::ZERO }))
                .height(Length::Fill),
        )
        .width(300)
        .height(Length::Fill)
        .padding(8)
        .style(panel);
        let middle = row![left, rule::vertical(1), canvas::view(self), rule::vertical(1), right].height(Length::Fill);
        let body = column![
            menu::bar(self),
            menu::toolbar(self),
            rule::horizontal(1),
            middle,
            rule::horizontal(1),
            container(datatable::view(self)).height(200).width(Length::Fill).padding([4, 8]).style(panel),
            rule::horizontal(1),
            self.status_bar(),
        ];
        let mut layers: Vec<Element<'_, Message>> = vec![body.into()];
        if let Some(m) = self.menu {
            layers.push(mouse_area(container(text("")).width(Length::Fill).height(Length::Fill)).on_press(Message::Menu(None)).into());
            // The bar again above the click catcher, so hovering another title switches menus.
            layers.push(menu::bar(self));
            layers.push(menu::dropdown(self, m));
        }
        if let Some(dialog) = self.dialog() {
            layers.push(modal(dialog));
        }
        stack(layers).into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let (w, h) = self.ed.doc.size_mm();
        let zoom = self.placed.get().zoom / 3.7795 * 100.0;
        let left = text(format!("{}  ·  {w:.1} × {h:.1} mm  ·  {zoom:.0}%", self.ed.doc.profile.media.name)).size(13);
        let right = match (&self.printer.job, &self.merge.error) {
            (Some(job), _) => text(job.status_text()).size(13),
            (None, Some(e)) => text(format!("Data: {e}")).size(13).color(ERROR),
            _ => text(self.status.clone()).size(13),
        };
        container(row![left, rule::vertical(1), right].spacing(8).height(20)).padding([2, 8]).width(Length::Fill).style(panel).into()
    }

    /// The modal dialog to show, if any.
    fn dialog(&self) -> Option<Element<'_, Message>> {
        if let Some(d) = printing::dialog(self) {
            return Some(d);
        }
        if let Some(d) = settings::dialog(self) {
            return Some(d);
        }
        self.ask_unsaved.as_ref()?;
        Some(
            column![
                text("Unsaved changes").size(18),
                text(format!("Save the changes to {} first?", self.ed.title())).size(13),
                row![
                    widgets::text_button("Save", Some(Message::Unsaved(Some(true)))),
                    widgets::text_button("Don't Save", Some(Message::Unsaved(Some(false)))),
                    widgets::text_button("Cancel", Some(Message::Unsaved(None))),
                ]
                .spacing(8),
            ]
            .spacing(12)
            .into(),
        )
    }
}

fn pick_image(title: &str, target: ImageTarget) -> Task<Message> {
    let dialog = rfd::AsyncFileDialog::new().set_title(title).add_filter("Images", &IMAGE_TYPES);
    crate::dialogs::pick_file(dialog, move |p| Message::ImagePicked(p, target))
}

fn ask_save_path(name: &str, after: After) -> Task<Message> {
    let file = if name.ends_with(rlabels_model::file::EXTENSION) { name.to_owned() } else { format!("{name}.{}", rlabels_model::file::EXTENSION) };
    let dialog =
        rfd::AsyncFileDialog::new().set_title("Save label").add_filter("rlabels label", &[rlabels_model::file::EXTENSION]).set_file_name(file);
    crate::dialogs::save_file(dialog, move |p| Message::SaveTo(p, after.clone()))
}

/// The panels' background.
pub fn panel(_: &Theme) -> container::Style {
    container::Style { background: Some(Background::Color(PANEL)), ..container::Style::default() }
}

/// `content` in a dialog box over a dimmed window.
fn modal(content: Element<'_, Message>) -> Element<'_, Message> {
    let card = container(content).padding(20).max_width(540).style(|_| container::Style {
        background: Some(Background::Color(Color::WHITE)),
        border: Border { color: LINE, width: 1.0, radius: 8.0.into() },
        shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.25), offset: iced::Vector::new(0.0, 4.0), blur_radius: 16.0 },
        ..container::Style::default()
    });
    opaque(
        center(card)
            .style(|_| container::Style { background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.2))), ..container::Style::default() }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_added_and_replaced() {
        let (mut app, _) = App::new(None);
        let png = app.renderer.borrow_mut().render(&app.ed.doc, &rlabels_render::no_values, rlabels_render::RenderOptions::preview(20.0)).to_png();
        let dir = std::env::temp_dir().join(format!("rlabels-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.png"), dir.join("b.png"));
        std::fs::write(&a, png.clone().unwrap()).unwrap();
        std::fs::write(&b, png.unwrap()).unwrap();

        app.image_picked(&a, ImageTarget::New((2.0, 3.0)));
        let img = app.ed.single().cloned().unwrap();
        assert_eq!((img.x, img.y), (2.0, 3.0));
        let ObjectKind::Image(i) = &img.kind else { panic!("not an image") };
        assert!(app.ed.doc.assets.contains_key(&i.asset));

        app.image_picked(&b, ImageTarget::Replace(img.id));
        let ObjectKind::Image(j) = &app.ed.single().unwrap().kind else { panic!("not an image") };
        assert_ne!(i.asset, j.asset);
        // The replaced picture is dropped from the document.
        assert_eq!(app.ed.doc.assets.len(), 1);
        app.ed.undo();
        assert_eq!(app.ed.doc.assets.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
