//! The settings dialog: the preset library (saved label setups), with import from and export to
//! `.rlpresets` files.

use super::widgets::{button, heading, icon_button, icon_text_button, text};
use super::{App, Pending, icons};
use craft::dialogs::FileDialog;
use craft::egui::{self, Ui};
use rlabels_profiles::{OnConflict, PRESET_EXTENSION, Preset};
use std::path::Path;

/// The open settings dialog.
#[derive(Default)]
pub struct SettingsDialog {
    /// The name typed for a new preset.
    new_name: String,
    /// Presets read from a file whose names the library has already, waiting for a decision.
    pending_import: Option<Vec<Preset>>,
}

impl App {
    pub(super) fn open_settings(&mut self) {
        self.settings.get_or_insert_with(SettingsDialog::default);
    }

    /// Writes the library to the settings folder and reports `done` in the status bar.
    pub(super) fn store_presets(&mut self, done: &str) {
        let Some(path) = self.presets_path.clone() else {
            self.status = "No settings folder: presets are not saved".into();
            return;
        };
        self.status = match rlabels_profiles::save_presets(&path, &self.presets) {
            Ok(()) => done.to_owned(),
            Err(e) => format!("Cannot save presets: {e}"),
        };
    }

    fn ask_export(&mut self, presets: Vec<Preset>, name: &str) {
        let file: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
        self.dialogs.ask(
            FileDialog::save().title("Export presets").filter("rlabels presets", &[PRESET_EXTENSION]).file_name(format!("{file}.{PRESET_EXTENSION}")),
            Pending::ExportPresets(presets),
        );
    }

    pub(super) fn export_presets(&mut self, path: &Path, presets: &[Preset]) {
        let mut path = path.to_owned();
        if path.extension().is_none() {
            path.set_extension(PRESET_EXTENSION);
        }
        self.status = match rlabels_profiles::save_presets(&path, presets) {
            Ok(()) => format!("Exported {} preset(s) to {}", presets.len(), path.display()),
            Err(e) => format!("Cannot export presets: {e}"),
        };
    }

    pub(super) fn import_presets(&mut self, path: &Path) {
        let incoming = match rlabels_profiles::load_presets(path) {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("Cannot import {}: {e}", path.display());
                return;
            }
        };
        if rlabels_profiles::conflicts(&self.presets, &incoming).is_empty() {
            self.finish_import(incoming, OnConflict::Skip);
        } else {
            self.open_settings();
            if let Some(s) = &mut self.settings {
                s.pending_import = Some(incoming);
            }
        }
    }

    fn finish_import(&mut self, incoming: Vec<Preset>, how: OnConflict) {
        let n = rlabels_profiles::import_presets(&mut self.presets, incoming, how);
        self.store_presets(&format!("Imported {n} preset(s)"));
    }

    pub(super) fn settings_modal(&mut self, ui: &mut Ui) {
        let Some(mut s) = self.settings.take() else { return };
        let mut close = false;
        egui::Modal::new(egui::Id::unique("settings")).show(ui.ctx(), |ui| {
            ui.set_width(520.0);
            ui.heading("Settings");
            heading(ui, "Label presets");
            ui.weak(
                "A preset stores a label setup: tape, length, margins, orientation and cutting. \
                 Pick one under Label to apply it.",
            );
            ui.add_space(4.0);
            self.preset_list(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if let Some(v) = text(ui, "Save the current setup as", &s.new_name) {
                    s.new_name = v;
                }
                let name = s.new_name.trim().to_owned();
                ui.add_enabled_ui(!name.is_empty(), |ui| {
                    if icon_text_button(ui, icons::ADD, "Save") {
                        let preset = Preset { name: name.clone(), profile: self.ed.doc.profile.clone() };
                        match self.presets.iter_mut().find(|p| p.name == name) {
                            Some(p) => *p = preset,
                            None => self.presets.push(preset),
                        }
                        self.store_presets(&format!("Saved preset {name}"));
                        s.new_name.clear();
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if icon_text_button(ui, icons::IMPORT, "Import…") {
                    self.dialogs.ask(
                        FileDialog::open().title("Import presets").filter("rlabels presets", &[PRESET_EXTENSION, "json"]),
                        Pending::ImportPresets,
                    );
                }
                ui.add_enabled_ui(!self.presets.is_empty(), |ui| {
                    if icon_text_button(ui, icons::EXPORT, "Export all…") {
                        self.ask_export(self.presets.clone(), "presets");
                    }
                });
            });
            if let Some(incoming) = s.pending_import.clone() {
                let names = rlabels_profiles::conflicts(&self.presets, &incoming);
                ui.add_space(6.0);
                ui.colored_label(egui::Color32::from_rgb(200, 120, 0), format!("The library already has: {}.", names.join(", ")));
                ui.horizontal(|ui| {
                    let mut how = None;
                    if button(ui, "Replace them") {
                        how = Some(OnConflict::Replace);
                    }
                    if button(ui, "Keep both") {
                        how = Some(OnConflict::KeepBoth);
                    }
                    if button(ui, "Skip them") {
                        how = Some(OnConflict::Skip);
                    }
                    if let Some(how) = how {
                        s.pending_import = None;
                        self.finish_import(incoming, how);
                    }
                });
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, "Close") {
                    close = true;
                }
            });
        });
        if !close {
            self.settings = Some(s);
        }
    }

    fn preset_list(&mut self, ui: &mut Ui) {
        if self.presets.is_empty() {
            ui.weak("No presets yet.");
            return;
        }
        let mut apply = None;
        let mut export = None;
        let mut delete = None;
        egui::ScrollArea::vertical().id_salt("preset-list").max_height(220.0).show(ui, |ui| {
            for (i, p) in self.presets.iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(&p.name);
                        ui.weak(format!("{}, {}", p.profile.media.name, describe(p)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::DELETE, "Delete") {
                                delete = Some(i);
                            }
                            if icon_button(ui, icons::EXPORT, "Export…") {
                                export = Some(i);
                            }
                            if button(ui, "Apply") {
                                apply = Some(i);
                            }
                        });
                    });
                });
            }
        });
        if let Some(i) = apply {
            let profile = self.presets[i].profile.clone();
            self.ed.edit("Apply preset", |d| d.profile = profile);
            self.view.fit = true;
        }
        if let Some(i) = export {
            let p = self.presets[i].clone();
            let name = p.name.clone();
            self.ask_export(vec![p], &name);
        }
        if let Some(i) = delete {
            let n = self.presets.remove(i).name;
            self.store_presets(&format!("Deleted preset {n}"));
        }
    }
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
    format!("{orient}, {length}")
}
