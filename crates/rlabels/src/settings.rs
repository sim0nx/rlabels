//! The settings dialog: the preset library (saved label setups), with import from and export to
//! `.rlpresets` files. The library lives in `presets.json` in the settings folder.

use crate::widgets::{WARN, heading, icon_button, icon_text_button, text_button, weak};
use crate::{App, Message, icons};
use iced::widget::{Column, column, container, row, scrollable, space, text, text_input};
use iced::{Element, Length, Task};
use rlabels_profiles::{OnConflict, PRESET_EXTENSION, Preset};
use std::path::{Path, PathBuf};

/// The open settings dialog.
#[derive(Debug, Default)]
pub struct SettingsDialog {
    /// The name typed for a new preset.
    new_name: String,
    /// Presets read from a file whose names the library has already, waiting for a decision.
    pending_import: Option<Vec<Preset>>,
}

#[derive(Debug, Clone)]
pub enum SettingsMsg {
    Open,
    Close,
    NewName(String),
    SaveCurrent,
    Apply(usize),
    Delete(usize),
    /// Export one preset, or all with `None`.
    Export(Option<usize>),
    ExportTo(Option<PathBuf>, Vec<Preset>),
    Import,
    ImportFrom(Option<PathBuf>),
    Resolve(OnConflict),
}

/// The preset library file.
pub fn presets_path() -> Option<PathBuf> {
    crate::config_dir().map(|d| d.join("presets.json"))
}

pub fn update(app: &mut App, msg: SettingsMsg) -> Task<Message> {
    match msg {
        SettingsMsg::Open => {
            app.settings.get_or_insert_with(SettingsDialog::default);
        }
        SettingsMsg::Close => app.settings = None,
        SettingsMsg::NewName(n) => {
            if let Some(s) = &mut app.settings {
                s.new_name = n;
            }
        }
        SettingsMsg::SaveCurrent => {
            let Some(name) = app.settings.as_mut().map(|s| std::mem::take(&mut s.new_name).trim().to_owned()) else { return Task::none() };
            if name.is_empty() {
                return Task::none();
            }
            let preset = Preset { name: name.clone(), profile: app.ed.doc.profile.clone() };
            match app.presets.iter_mut().find(|p| p.name == name) {
                Some(p) => *p = preset,
                None => app.presets.push(preset),
            }
            store(app, &format!("Saved preset {name}"));
        }
        SettingsMsg::Apply(i) => {
            if let Some(profile) = app.presets.get(i).map(|p| p.profile.clone()) {
                app.ed.edit("Apply preset", |d| d.profile = profile);
                app.view.fit = true;
            }
        }
        SettingsMsg::Delete(i) => {
            if i < app.presets.len() {
                let n = app.presets.remove(i).name;
                store(app, &format!("Deleted preset {n}"));
            }
        }
        SettingsMsg::Export(which) => {
            let (presets, name) = match which {
                Some(i) => match app.presets.get(i) {
                    Some(p) => (vec![p.clone()], p.name.clone()),
                    None => return Task::none(),
                },
                None => (app.presets.clone(), "presets".to_owned()),
            };
            let file: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
            let dialog = rfd::AsyncFileDialog::new()
                .set_title("Export presets")
                .add_filter("rlabels presets", &[PRESET_EXTENSION])
                .set_file_name(format!("{file}.{PRESET_EXTENSION}"));
            return Task::perform(async move { dialog.save_file().await.map(|f| f.path().to_owned()) }, move |p| {
                Message::Settings(SettingsMsg::ExportTo(p, presets.clone()))
            });
        }
        SettingsMsg::ExportTo(Some(path), presets) => export(app, &path, &presets),
        SettingsMsg::Import => {
            let dialog = rfd::AsyncFileDialog::new().set_title("Import presets").add_filter("rlabels presets", &[PRESET_EXTENSION, "json"]);
            return Task::perform(async move { dialog.pick_file().await.map(|f| f.path().to_owned()) }, |p| {
                Message::Settings(SettingsMsg::ImportFrom(p))
            });
        }
        SettingsMsg::ImportFrom(Some(path)) => import(app, &path),
        SettingsMsg::Resolve(how) => {
            if let Some(incoming) = app.settings.as_mut().and_then(|s| s.pending_import.take()) {
                finish_import(app, incoming, how);
            }
        }
        SettingsMsg::ExportTo(None, _) | SettingsMsg::ImportFrom(None) => {}
    }
    Task::none()
}

/// Writes the library to the settings folder and reports `done` in the status bar.
fn store(app: &mut App, done: &str) {
    let Some(path) = presets_path() else {
        app.status = "No settings folder: presets are not saved".into();
        return;
    };
    app.status = match rlabels_profiles::save_presets(&path, &app.presets) {
        Ok(()) => done.to_owned(),
        Err(e) => format!("Cannot save presets: {e}"),
    };
}

fn export(app: &mut App, path: &Path, presets: &[Preset]) {
    let mut path = path.to_owned();
    if path.extension().is_none() {
        path.set_extension(PRESET_EXTENSION);
    }
    app.status = match rlabels_profiles::save_presets(&path, presets) {
        Ok(()) => format!("Exported {} preset(s) to {}", presets.len(), path.display()),
        Err(e) => format!("Cannot export presets: {e}"),
    };
}

fn import(app: &mut App, path: &Path) {
    let incoming = match rlabels_profiles::load_presets(path) {
        Ok(p) => p,
        Err(e) => {
            app.status = format!("Cannot import {}: {e}", path.display());
            return;
        }
    };
    if rlabels_profiles::conflicts(&app.presets, &incoming).is_empty() {
        finish_import(app, incoming, OnConflict::Skip);
    } else {
        app.settings.get_or_insert_with(SettingsDialog::default).pending_import = Some(incoming);
    }
}

fn finish_import(app: &mut App, incoming: Vec<Preset>, how: OnConflict) {
    let n = rlabels_profiles::import_presets(&mut app.presets, incoming, how);
    store(app, &format!("Imported {n} preset(s)"));
}

fn msg(m: SettingsMsg) -> Message {
    Message::Settings(m)
}

/// The dialog's content, when it is open.
pub fn dialog(app: &App) -> Option<Element<'_, Message>> {
    let s = app.settings.as_ref()?;
    let name = s.new_name.trim();
    let mut col = column![
        text("Settings").size(18),
        heading("Label presets"),
        weak("A preset stores a label setup: tape, length, margins, orientation and cutting. Pick one under Label to apply it."),
        preset_list(app),
        row![
            text_input("Name for the current setup", &s.new_name)
                .on_input(|v| msg(SettingsMsg::NewName(v)))
                .on_submit(msg(SettingsMsg::SaveCurrent))
                .size(13)
                .padding([3, 8]),
            icon_text_button(icons::ADD, "Save", (!name.is_empty()).then_some(msg(SettingsMsg::SaveCurrent))),
        ]
        .spacing(6)
        .align_y(iced::Center),
        row![
            icon_text_button(icons::IMPORT, "Import…", Some(msg(SettingsMsg::Import))),
            icon_text_button(icons::EXPORT, "Export all…", (!app.presets.is_empty()).then_some(msg(SettingsMsg::Export(None)))),
        ]
        .spacing(8),
    ]
    .spacing(10)
    .width(480);
    if let Some(incoming) = &s.pending_import {
        let names = rlabels_profiles::conflicts(&app.presets, incoming);
        col = col.push(text(format!("The library already has: {}.", names.join(", "))).size(13).color(WARN)).push(
            row![
                text_button("Replace them", Some(msg(SettingsMsg::Resolve(OnConflict::Replace)))),
                text_button("Keep both", Some(msg(SettingsMsg::Resolve(OnConflict::KeepBoth)))),
                text_button("Skip them", Some(msg(SettingsMsg::Resolve(OnConflict::Skip)))),
            ]
            .spacing(8),
        );
    }
    Some(col.push(row![space::horizontal(), text_button("Close", Some(msg(SettingsMsg::Close)))]).into())
}

fn preset_list(app: &App) -> Element<'_, Message> {
    if app.presets.is_empty() {
        return weak("No presets yet.").into();
    }
    let mut list = Column::new().spacing(2);
    for (i, p) in app.presets.iter().enumerate() {
        list = list.push(
            row![
                column![text(p.name.clone()).size(13), weak(format!("{}, {}", p.profile.media.name, describe(p))).size(12)].width(Length::Fill),
                text_button("Apply", Some(msg(SettingsMsg::Apply(i)))),
                icon_button(icons::EXPORT, "Export…", Some(msg(SettingsMsg::Export(Some(i))))),
                icon_button(icons::DELETE, "Delete", Some(msg(SettingsMsg::Delete(i)))),
            ]
            .spacing(4)
            .align_y(iced::Center),
        );
    }
    container(scrollable(container(list).padding(iced::Padding { right: 12.0, ..iced::Padding::ZERO }))).max_height(220).into()
}

/// A short description of a preset's layout.
fn describe(p: &Preset) -> String {
    let length = match p.profile.length {
        rlabels_model::LengthMode::Auto { .. } => "grows with content".to_owned(),
        rlabels_model::LengthMode::Fixed { length_mm } => format!("{length_mm} mm long"),
    };
    let orient = match p.profile.orientation {
        rlabels_model::Orientation::Vertical => "vertical",
        rlabels_model::Orientation::Horizontal => "horizontal",
    };
    format!("{}, {orient}, {length}", p.profile.printer)
}
