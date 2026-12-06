//! The designer window on the craft framework: the shell with its menus and status bar, the
//! panels, the canvas, file dialogs and printing.

mod canvas;
mod datatable;
mod editor;
mod icons;
mod inspector;
mod panels;
mod printing;
mod settings;
mod variables;
mod widgets;

use craft::behavior::edit_history::Step;
use craft::behavior::placement::Defaults;
use craft::dialogs::{Answer, Dialogs, FileDialog, Wake};
use craft::egui::{self, Rect, Ui};
use craft::ui::contract::{BodyCx, CommandSet, Props as _, Show as _};
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuBar, MenuItem, MenuTitle};
use craft::ui::runtime::commands::{Commands as _, EditCommands};
use craft::ui::runtime::env::{RootEnv, WindowKey};
use craft::ui::runtime::frame::{FrameInput, FrameOutput};
use craft::ui::shell::app::{AppSpec, ShellApp};
use craft::ui::shell::embed::CloseDecision;
use craft::ui::shell::{AppShell, Title, TitleBar};
use editor::Editor;
use rlabels_merge::{LabelItem, LabelValues, MergeData};
use rlabels_model::Document;
use rlabels_profiles::Preset;
use rlabels_render::Renderer;
use std::path::{Path, PathBuf};

/// File dialogs open without a parent window (the shell does not hand out its window handle).
struct NoParent;

impl raw_window_handle::HasWindowHandle for NoParent {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::Unavailable)
    }
}

impl raw_window_handle::HasDisplayHandle for NoParent {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::Unavailable)
    }
}

/// The app's commands: menu rows with their shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, CommandSet)]
#[command(prefix = "rlabels")]
pub enum AppCommand {
    #[command(label = "New", default = "Cmd+N")]
    New,
    #[command(label = "Open…", default = "Cmd+O")]
    Open,
    #[command(label = "Save", default = "Cmd+S")]
    Save,
    #[command(label = "Save As…", default = "Cmd+Shift+S")]
    SaveAs,
    #[command(label = "Export PNG…", default = "Cmd+E")]
    ExportPng,
    #[command(label = "Print…", default = "Cmd+P")]
    Print,
    #[command(label = "Load Data…")]
    LoadData,
    #[command(label = "Settings…", default = "Cmd+,")]
    Settings,
    #[command(label = "Duplicate", default = "Cmd+D")]
    Duplicate,
    #[command(label = "Bring to Front", default = "Cmd+Shift+]")]
    ToFront,
    #[command(label = "Bring Forward", default = "Cmd+]")]
    Forward,
    #[command(label = "Send Backward", default = "Cmd+[")]
    Backward,
    #[command(label = "Send to Back", default = "Cmd+Shift+[")]
    ToBack,
    #[command(label = "Zoom In", default = "Cmd+=")]
    ZoomIn,
    #[command(label = "Zoom Out", default = "Cmd+-")]
    ZoomOut,
    #[command(label = "Fit Label", default = "Cmd+0")]
    ZoomFit,
    #[command(label = "Grid", kind = "toggle")]
    Grid,
    #[command(label = "Snap to Grid", kind = "toggle")]
    Snap,
    #[command(label = "Print Preview (black and white)", kind = "toggle")]
    PrintPreview,
}

/// What a file dialog's answer is for.
enum Pending {
    Open,
    SaveAs { then_close: bool },
    ExportPng,
    Image((f64, f64)),
    ReplaceImage(rlabels_model::ObjectId),
    MergeSource,
    ImportPresets,
    ExportPresets(Vec<Preset>),
}

/// What to do once unsaved changes are dealt with.
#[derive(Clone)]
enum AfterSave {
    New,
    Open,
    OpenPath(PathBuf),
    Close,
}

/// Loaded merge data and the record shown on the canvas.
#[derive(Default)]
pub struct MergeState {
    pub data: Option<MergeData>,
    pub error: Option<String>,
    /// The record the canvas shows; `None` shows the placeholders.
    pub record: Option<usize>,
    /// Changes when the data is reloaded.
    pub generation: u64,
}

pub struct App {
    ed: Editor,
    renderer: Renderer,
    view: canvas::View,
    preview: canvas::Preview,
    gesture: canvas::Gesture,
    last_canvas_area: Rect,
    print_preview: bool,
    render_warnings: Vec<String>,
    merge: MergeState,
    printer: printing::PrinterPanel,
    print_dialog: Option<printing::PrintDialog>,
    settings: Option<settings::SettingsDialog>,
    dialogs: Dialogs<Pending>,
    status: String,
    fonts: Vec<String>,
    presets: Vec<Preset>,
    presets_path: Option<PathBuf>,
    recent: Vec<PathBuf>,
    env: RootEnv,
    ask_unsaved: Option<AfterSave>,
    close_ok: bool,
    want_close: bool,
}

/// Starts the designer, optionally with `file` open.
pub fn run(file: Option<PathBuf>) -> anyhow::Result<()> {
    icons::register();
    let spec = AppSpec::new("io.github.rlabels", "rlabels", Defaults::new([1280.0, 800.0], [800.0, 500.0]));
    craft::ui::shell::app::run(spec, move |ctx| App::new(ctx, file)).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Placeholder values for the canvas: the shown record and the variables.
fn values_for<'a>(doc: &'a Document, data: Option<&'a MergeData>, record: Option<usize>) -> impl Fn(&str) -> Option<String> + 'a {
    let now = chrono::Local::now();
    move |name: &str| {
        let values = LabelValues { doc, data, item: LabelItem { record, index: record.unwrap_or(0) as u64 }, now };
        values.get(name)
    }
}

const RECENT_MAX: usize = 10;

fn recent_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("recent.json"))
}

fn load_recent() -> Vec<PathBuf> {
    recent_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok()).unwrap_or_default()
}

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|d| d.join("rlabels"))
}

impl App {
    fn new(ctx: &egui::Context, file: Option<PathBuf>) -> Self {
        // craft's components draw in its light theme; keep egui's own panels in step.
        ctx.set_theme(egui::Theme::Light);
        let wake_ctx = ctx.clone();
        let dialogs = Dialogs::new(Wake::new(move || wake_ctx.request_repaint()));
        let mut renderer = Renderer::new();
        let fonts = renderer.font_families();
        let presets_path = config_dir().map(|d| d.join("presets.json"));
        let mut presets = Vec::new();
        let mut status = String::new();
        if let Some(p) = &presets_path {
            match rlabels_profiles::load_presets(p) {
                Ok(user) => presets = user,
                Err(e) => status = format!("Presets not loaded: {e}"),
            }
        }
        let mut app = App {
            ed: Editor::new(Document::default(), None),
            renderer,
            view: canvas::View::default(),
            preview: canvas::Preview::default(),
            gesture: canvas::Gesture::None,
            last_canvas_area: Rect::NOTHING,
            print_preview: false,
            render_warnings: Vec::new(),
            merge: MergeState::default(),
            printer: printing::PrinterPanel::default(),
            print_dialog: None,
            settings: None,
            dialogs,
            status,
            fonts,
            presets,
            presets_path,
            recent: load_recent(),
            env: RootEnv::default(),
            ask_unsaved: None,
            close_ok: false,
            want_close: false,
        };
        if let Some(f) = file {
            app.open_path(&f);
        }
        app.printer.refresh();
        app
    }

    fn preview_record(&self) -> Option<usize> {
        let data = self.merge.data.as_ref()?;
        self.merge.record.filter(|r| *r < data.records.len())
    }

    fn open_path(&mut self, path: &Path) {
        match rlabels_model::file::load(path) {
            Ok(doc) => {
                self.ed = Editor::new(doc, Some(path.to_owned()));
                self.remember(path);
                self.view.fit = true;
                self.reload_merge();
                self.status = format!("Opened {}", path.display());
            }
            Err(e) => self.status = format!("Cannot open {}: {e}", path.display()),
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

    /// Saves to `path`; true when it worked.
    fn save_to(&mut self, path: &Path) -> bool {
        let mut path = path.to_owned();
        if path.extension().is_none() {
            path.set_extension(rlabels_model::file::EXTENSION);
        }
        let thumb = {
            let out = self.renderer.render(&self.ed.doc, &rlabels_render::no_values, rlabels_render::RenderOptions::preview(150.0));
            out.to_png().ok()
        };
        // Keep merge sources relative to the document's folder.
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

    fn save(&mut self, then_close: bool) -> bool {
        match self.ed.path.clone() {
            Some(p) => self.save_to(&p),
            None => {
                self.ask_save_as(then_close);
                false
            }
        }
    }

    fn ask_save_as(&mut self, then_close: bool) {
        let mut d = FileDialog::save().title("Save label").filter("rlabels design", &["rlabel"]);
        d = d.file_name(format!("{}.rlabel", self.ed.title().trim_end_matches(".rlabel")));
        if let Some(dir) = self.ed.path.as_ref().and_then(|p| p.parent()) {
            d = d.directory(dir.to_owned());
        }
        self.dialogs.ask(d, Pending::SaveAs { then_close });
    }

    /// Runs `after` now, or asks about unsaved changes first.
    fn guarded(&mut self, after: AfterSave) {
        if self.ed.history.is_dirty() {
            self.ask_unsaved = Some(after);
        } else {
            self.run_after(after);
        }
    }

    fn run_after(&mut self, after: AfterSave) {
        match after {
            AfterSave::New => {
                let profile = self.ed.doc.profile.clone();
                self.ed = Editor::new(Document::new(profile), None);
                self.merge = MergeState::default();
                self.view.fit = true;
            }
            AfterSave::Open => {
                self.dialogs.ask(FileDialog::open().title("Open label").filter("rlabels design", &["rlabel"]), Pending::Open);
            }
            AfterSave::OpenPath(p) => self.open_path(&p),
            AfterSave::Close => {
                self.close_ok = true;
                self.want_close = true;
            }
        }
    }

    /// Reads the document's merge source again.
    fn reload_merge(&mut self) {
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

    fn take_dialog_answers(&mut self) {
        for (then, answer) in self.dialogs.take_answers() {
            let path = match answer {
                Answer::Paths(mut p) if !p.is_empty() => p.remove(0),
                Answer::Saved { path, .. } => path,
                Answer::Unavailable(why) => {
                    self.status = format!("The file dialog is not available: {why}");
                    continue;
                }
                _ => continue,
            };
            match then {
                Pending::Open => self.open_path(&path),
                Pending::SaveAs { then_close } => {
                    if self.save_to(&path) && then_close {
                        self.run_after(AfterSave::Close);
                    }
                }
                Pending::ExportPng => self.export_png(&path),
                Pending::Image(at) => match std::fs::read(&path) {
                    Ok(bytes) => {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
                        self.add_image(&name, bytes, at);
                    }
                    Err(e) => self.status = format!("Cannot read {}: {e}", path.display()),
                },
                Pending::ReplaceImage(id) => match std::fs::read(&path) {
                    Ok(bytes) => {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
                        self.ed.edit("Replace image", |doc| {
                            let key = doc.add_asset(&name, bytes);
                            if let Some(rlabels_model::Object { kind: rlabels_model::ObjectKind::Image(img), .. }) = doc.object_mut(id) {
                                img.asset = key;
                            }
                            doc.prune_assets();
                        });
                    }
                    Err(e) => self.status = format!("Cannot read {}: {e}", path.display()),
                },
                Pending::MergeSource => {
                    let source = rlabels_merge::relative_source(self.ed.path.as_deref(), &path);
                    let has_header = self.ed.doc.merge.as_ref().is_none_or(|m| m.has_header);
                    self.ed.edit("Merge source", |doc| {
                        doc.merge = Some(rlabels_model::MergeSettings { source, delimiter: None, has_header });
                    });
                    self.merge.record = Some(0);
                    self.reload_merge();
                }
                Pending::ImportPresets => self.import_presets(&path),
                Pending::ExportPresets(presets) => self.export_presets(&path, &presets),
            }
        }
    }

    fn export_png(&mut self, path: &Path) {
        let values = values_for(&self.ed.doc, self.merge.data.as_ref(), self.preview_record());
        let out = self.renderer.render(&self.ed.doc, &|n: &str| values(n), rlabels_render::RenderOptions::preview(300.0));
        match out.to_png().map_err(std::io::Error::other).and_then(|png| std::fs::write(path, png)) {
            Ok(()) => self.status = format!("Exported {}", path.display()),
            Err(e) => self.status = format!("Cannot export {}: {e}", path.display()),
        }
    }

    pub(crate) fn ask_image(&mut self, at: (f64, f64)) {
        self.dialogs
            .ask(FileDialog::open().title("Add image").filter("Images", &["png", "jpg", "jpeg", "bmp", "gif", "webp", "svg"]), Pending::Image(at));
    }

    fn run_command(&mut self, c: AppCommand) {
        match c {
            AppCommand::New => self.guarded(AfterSave::New),
            AppCommand::Open => self.guarded(AfterSave::Open),
            AppCommand::Save => {
                self.save(false);
            }
            AppCommand::SaveAs => self.ask_save_as(false),
            AppCommand::ExportPng => {
                let name = format!("{}.png", self.ed.title().trim_end_matches(".rlabel"));
                self.dialogs.ask(FileDialog::save().title("Export PNG").filter("PNG image", &["png"]).file_name(name), Pending::ExportPng);
            }
            AppCommand::Print => self.print_dialog = Some(printing::PrintDialog::new(&self.ed.doc)),
            AppCommand::LoadData => {
                self.dialogs.ask(FileDialog::open().title("Load data").filter("CSV / TSV", &["csv", "tsv", "txt"]), Pending::MergeSource)
            }
            AppCommand::Settings => self.open_settings(),
            AppCommand::Duplicate => self.ed.duplicate(),
            AppCommand::ToFront => self.ed.restack(true, true),
            AppCommand::Forward => self.ed.restack(true, false),
            AppCommand::Backward => self.ed.restack(false, false),
            AppCommand::ToBack => self.ed.restack(false, true),
            AppCommand::ZoomIn => self.zoom_by(1.25),
            AppCommand::ZoomOut => self.zoom_by(0.8),
            AppCommand::ZoomFit => self.view.fit = true,
            AppCommand::Grid => self.view.show_grid = !self.view.show_grid,
            AppCommand::Snap => self.view.snap = !self.view.snap,
            AppCommand::PrintPreview => self.print_preview = !self.print_preview,
        }
    }

    fn take_commands(&mut self, cx: &mut BodyCx<'_>) {
        while let Some(step) = cx.take_step(self.ed.history.undo_label().is_some(), self.ed.history.redo_label().is_some()) {
            match step {
                Step::Undo => self.ed.undo(),
                Step::Redo => self.ed.redo(),
                _ => {}
            }
        }
        while let Some((c, _)) = cx.take_command::<EditCommands>() {
            match c {
                EditCommands::Cut => self.ed.cut(),
                EditCommands::Copy => self.ed.copy(),
                EditCommands::Paste => self.ed.paste(),
                EditCommands::SelectAll => self.ed.select_all(),
                EditCommands::Delete => self.ed.delete_selection(),
                EditCommands::Undo => self.ed.undo(),
                EditCommands::Redo => self.ed.redo(),
                _ => {}
            }
        }
        while let Some((c, _)) = cx.take_command::<AppCommand>() {
            self.run_command(c);
        }
    }

    fn menus(&mut self, ui: &mut Ui) {
        let title = if self.ed.history.is_dirty() { Title::unsaved(self.ed.title()) } else { Title::new(self.ed.title()) };
        let has_sel = !self.ed.selection.is_empty();
        let (grid, snap, bw) = (self.view.show_grid, self.view.snap, self.print_preview);
        let recent = self.recent.clone();
        let picked = std::cell::RefCell::new(None::<PathBuf>);
        let picked_ref = &picked;
        TitleBar::new().show_titled(
            ui,
            title,
            move |ui, _| {
                let titles = vec![
                    MenuTitle::new("&File", |ui| {
                        for c in [AppCommand::New, AppCommand::Open] {
                            MenuItem::command(c).show(ui);
                        }
                        Menu::submenu_row_enabled(ui, "Open Recent", !recent.is_empty(), |ui, _| {
                            for p in &recent {
                                if MenuItem::new(p.display().to_string()).show(ui).ran {
                                    *picked_ref.borrow_mut() = Some(p.clone());
                                }
                            }
                        });
                        for c in [AppCommand::Save, AppCommand::SaveAs] {
                            MenuItem::command(c).show(ui);
                        }
                        Divider::horizontal().show(ui);
                        MenuItem::command(AppCommand::LoadData).show(ui);
                        MenuItem::command(AppCommand::ExportPng).show(ui);
                        MenuItem::command(AppCommand::Print).show(ui);
                    }),
                    MenuTitle::new("&Edit", move |ui| {
                        for c in [EditCommands::Undo, EditCommands::Redo] {
                            MenuItem::command(c).show(ui);
                        }
                        Divider::horizontal().show(ui);
                        for c in [EditCommands::Cut, EditCommands::Copy] {
                            MenuItem::command(c).enabled(has_sel).show(ui);
                        }
                        MenuItem::command(EditCommands::Paste).show(ui);
                        MenuItem::command(AppCommand::Duplicate).enabled(has_sel).show(ui);
                        MenuItem::command(EditCommands::Delete).enabled(has_sel).show(ui);
                        Divider::horizontal().show(ui);
                        MenuItem::command(EditCommands::SelectAll).show(ui);
                        Divider::horizontal().show(ui);
                        MenuItem::command(AppCommand::Settings).show(ui);
                    }),
                    MenuTitle::new("&Object", move |ui| {
                        for c in [AppCommand::ToFront, AppCommand::Forward, AppCommand::Backward, AppCommand::ToBack] {
                            MenuItem::command(c).enabled(has_sel).show(ui);
                        }
                    }),
                    MenuTitle::new("&View", move |ui| {
                        for c in [AppCommand::ZoomIn, AppCommand::ZoomOut, AppCommand::ZoomFit] {
                            MenuItem::command(c).show(ui);
                        }
                        Divider::horizontal().show(ui);
                        MenuItem::command(AppCommand::Grid).check(grid).show(ui);
                        MenuItem::command(AppCommand::Snap).check(snap).show(ui);
                        MenuItem::command(AppCommand::PrintPreview).check(bw).show(ui);
                    }),
                ];
                MenuBar::new("Main menu", titles).show(ui);
            },
            |_, _| {},
        );
        if let Some(p) = picked.into_inner() {
            self.guarded(AfterSave::OpenPath(p));
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (w, h) = self.ed.doc.size_mm();
            ui.label(format!("{}  ·  {:.1} × {:.1} mm  ·  {:.0}%", self.ed.doc.profile.media.name, w, h, self.view.zoom / 3.7795 * 100.0));
            ui.separator();
            if let Some(job) = &self.printer.job {
                ui.label(job.status_text());
            } else if let Some(w) = self.render_warnings.first() {
                ui.colored_label(egui::Color32::from_rgb(200, 60, 40), format!("Warning: {w}"));
            } else {
                ui.label(&self.status);
            }
        });
    }

    fn body(&mut self, ui: &mut Ui, cx: &mut BodyCx<'_>) {
        self.take_dialog_answers();
        self.take_commands(cx);
        self.printer.poll(&mut self.status);

        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("data").resizable(true).default_size(200.0).show(ui, |ui| self.data_panel(ui));
        egui::Panel::left("left").resizable(true).default_size(240.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.left_panel(ui));
        });
        egui::Panel::right("right").resizable(true).default_size(300.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.inspector(ui));
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.canvas_ui(ui));

        self.dialogs.show_pending(None::<&NoParent>);
        if self.want_close {
            self.want_close = false;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// The window title: the file name, marked while it has unsaved changes.
    fn window_title(&self) -> String {
        let name = self.ed.title();
        if self.ed.history.is_dirty() { format!("{name} (unsaved) — rlabels") } else { format!("{name} — rlabels") }
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        use widgets::{icon_button, primary_button};
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            if icon_button(ui, icons::NEW, "New (Ctrl+N)") {
                self.run_command(AppCommand::New);
            }
            if icon_button(ui, icons::OPEN, "Open… (Ctrl+O)") {
                self.run_command(AppCommand::Open);
            }
            if icon_button(ui, icons::SAVE, "Save (Ctrl+S)") {
                self.run_command(AppCommand::Save);
            }
            ui.separator();
            ui.add_enabled_ui(self.ed.history.undo_label().is_some(), |ui| {
                if icon_button(ui, icons::UNDO, "Undo (Ctrl+Z)") {
                    self.ed.undo();
                }
            });
            ui.add_enabled_ui(self.ed.history.redo_label().is_some(), |ui| {
                if icon_button(ui, icons::REDO, "Redo (Ctrl+Shift+Z)") {
                    self.ed.redo();
                }
            });
            ui.separator();
            if icon_button(ui, icons::ZOOM_OUT, "Zoom out (Ctrl+-)") {
                self.run_command(AppCommand::ZoomOut);
            }
            if icon_button(ui, icons::ZOOM_IN, "Zoom in (Ctrl+=)") {
                self.run_command(AppCommand::ZoomIn);
            }
            if icon_button(ui, icons::FIT, "Fit the label (Ctrl+0)") {
                self.run_command(AppCommand::ZoomFit);
            }
            ui.separator();
            if icon_button(ui, icons::TABLE, "Load data… (one label per row)") {
                self.run_command(AppCommand::LoadData);
            }
            if icon_button(ui, icons::SETTINGS, "Settings… (Ctrl+,)") {
                self.run_command(AppCommand::Settings);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = match self.merge.data.as_ref().map(|d| d.records.len()) {
                    Some(n) => format!("Print {n} label(s)"),
                    None => "Print".to_owned(),
                };
                ui.add_enabled_ui(self.printer.job.is_none(), |ui| {
                    if primary_button(ui, icons::PRINT, &label) {
                        self.run_command(AppCommand::Print);
                    }
                });
            });
        });
        ui.add_space(3.0);
    }

    fn unsaved_modal(&mut self, ui: &mut Ui) {
        let Some(after) = self.ask_unsaved.clone() else { return };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("unsaved")).show(ui.ctx(), |ui| {
            ui.heading("Unsaved changes");
            ui.label(format!("Save the changes to {} first?", self.ed.title()));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, "Save") {
                    answer = Some(0);
                }
                if widgets::button(ui, "Don't Save") {
                    answer = Some(1);
                }
                if widgets::button(ui, "Cancel") {
                    answer = Some(2);
                }
            });
        });
        match answer {
            Some(0) => {
                self.ask_unsaved = None;
                let closing = matches!(after, AfterSave::Close);
                if self.save(closing) {
                    self.run_after(after);
                }
            }
            Some(1) => {
                self.ask_unsaved = None;
                self.run_after(after);
            }
            Some(_) => self.ask_unsaved = None,
            None => {}
        }
    }
}

impl ShellApp for App {
    fn frame_input(&mut self) -> FrameInput {
        FrameInput::new(self.env.clone())
    }

    fn ui(&mut self, ui: &mut Ui) {
        let window = WindowKey::main();
        let title = self.window_title();
        AppShell::new(window)
            .window_title(&title)
            .title_bar(|_| None, |ui, _, app: &mut App| app.menus(ui))
            .status(true, |_| None, |ui, _, app: &mut App| app.status_bar(ui))
            .body(|ui, cx, app: &mut App| app.body(ui, cx))
            .show(ui, self);
        // Modals go after the shell: shown inside its body, their craft components share a memory
        // stage with the body's and trip craft's duplicate-id assertion (debug builds panic).
        self.unsaved_modal(ui);
        self.print_modal(ui);
        self.settings_modal(ui);
    }

    fn close_requested(&mut self) -> CloseDecision {
        if self.close_ok || !self.ed.history.is_dirty() {
            CloseDecision::Close
        } else {
            self.ask_unsaved = Some(AfterSave::Close);
            CloseDecision::Hold
        }
    }

    fn output(&mut self, _output: FrameOutput) {}
}
