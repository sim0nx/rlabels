//! Label profiles: the built-in media database, the user's preset library and `.rlpresets` files,
//! and the mapping from what a printer reports about its cassette to a media entry.

use rlabels_model::{LabelProfile, MediaKind, MediaSpec};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// TZe widths on the PT-E550W: (nominal mm, width code, printable dots at 180 dpi). The print
/// areas are the ones ptouch-core uses for this model.
const E550W_TZE: [(f64, u8, u16); 6] = [(3.5, 4, 24), (6.0, 6, 32), (9.0, 9, 50), (12.0, 12, 70), (18.0, 18, 112), (24.0, 24, 128)];

/// Head resolution of the PT-E550W.
pub const E550W_DPI: u16 = 180;

/// The built-in media: TZe laminated and non-laminated tape for the PT-E550W.
///
/// HSe heat-shrink tube and FLe flag labels are not listed: the driver (ptouch-core) prints TZe
/// only on this model for now. Users can add other media as custom presets.
pub fn builtin_media() -> Vec<MediaSpec> {
    let mut out = Vec::new();
    for (kind, prefix, label) in [(MediaKind::Laminated, "tze", "TZe"), (MediaKind::NonLaminated, "tzen", "TZe non-laminated")] {
        for (mm, code, dots) in E550W_TZE {
            out.push(MediaSpec {
                id: format!("{prefix}-{}", width_id(mm)),
                name: format!("{label} {} mm", width_text(mm)),
                kind,
                width_mm: mm,
                width_code: code,
                printable_dots: dots,
                dpi: E550W_DPI,
                die_cut_length_mm: None,
            });
        }
    }
    out
}

/// The built-in media with `id`.
pub fn media_by_id(id: &str) -> Option<MediaSpec> {
    builtin_media().into_iter().find(|m| m.id == id)
}

fn width_id(mm: f64) -> String {
    width_text(mm).replace('.', "_")
}

fn width_text(mm: f64) -> String {
    if mm.fract() == 0.0 { format!("{mm:.0}") } else { format!("{mm}") }
}

/// A named label profile the user saved: tape, length, margins, orientation and cutting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub profile: LabelProfile,
}

/// The extension of preset files, without the dot.
pub const PRESET_EXTENSION: &str = "rlpresets";
const PRESET_FORMAT: &str = "rlpresets";
const PRESET_VERSION: u32 = 1;

/// Why presets could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum PresetError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid presets file: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not an rlabels presets file")]
    NotPresets,
    #[error("the presets file is from a newer rlabels (version {0})")]
    TooNew(u32),
}

/// A presets file: the library in the settings folder and exported `.rlpresets` files alike.
#[derive(Serialize, Deserialize)]
struct PresetFile {
    /// `rlpresets`; missing in libraries written before the format had a name.
    #[serde(default)]
    format: Option<String>,
    version: u32,
    presets: Vec<Preset>,
}

/// `presets` as a `.rlpresets` document.
pub fn presets_to_json(presets: &[Preset]) -> Result<Vec<u8>, PresetError> {
    let file = PresetFile { format: Some(PRESET_FORMAT.into()), version: PRESET_VERSION, presets: presets.to_vec() };
    Ok(serde_json::to_vec_pretty(&file)?)
}

/// The presets of a `.rlpresets` document.
pub fn presets_from_json(bytes: &[u8]) -> Result<Vec<Preset>, PresetError> {
    let file: PresetFile = serde_json::from_slice(bytes)?;
    if file.format.as_deref().is_some_and(|f| f != PRESET_FORMAT) {
        return Err(PresetError::NotPresets);
    }
    if file.version > PRESET_VERSION {
        return Err(PresetError::TooNew(file.version));
    }
    Ok(file.presets)
}

/// Reads presets from `path`; a missing file is an empty list.
pub fn load_presets(path: &Path) -> Result<Vec<Preset>, PresetError> {
    match std::fs::read(path) {
        Ok(bytes) => presets_from_json(&bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

/// Writes presets to `path` (beside it first, then renamed over it).
pub fn save_presets(path: &Path, presets: &[Preset]) -> Result<(), PresetError> {
    let bytes = presets_to_json(presets)?;
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// How an import treats a preset whose name the library has already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnConflict {
    Replace,
    /// Adds it under a free name: `Name (2)`.
    KeepBoth,
    Skip,
}

/// The names in `incoming` that `library` has already.
pub fn conflicts(library: &[Preset], incoming: &[Preset]) -> Vec<String> {
    incoming.iter().filter(|p| library.iter().any(|l| l.name == p.name)).map(|p| p.name.clone()).collect()
}

/// Adds `incoming` to `library`; returns how many were added or replaced.
pub fn import_presets(library: &mut Vec<Preset>, incoming: Vec<Preset>, on_conflict: OnConflict) -> usize {
    let mut n = 0;
    for mut p in incoming {
        match library.iter().position(|l| l.name == p.name) {
            None => library.push(p),
            Some(at) => match on_conflict {
                OnConflict::Replace => library[at] = p,
                OnConflict::KeepBoth => {
                    let base = p.name.clone();
                    p.name = (2..).map(|i| format!("{base} ({i})")).find(|c| library.iter().all(|l| &l.name != c)).unwrap_or(base);
                    library.push(p);
                }
                OnConflict::Skip => continue,
            },
        }
        n += 1;
    }
    n
}

/// What a printer reports about the inserted cassette (Brother status bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectedMedia {
    /// Media width code in mm (4 for 3.5 mm); 0 when no cassette.
    pub width_code: u8,
    /// Brother media type byte.
    pub media_type: u8,
    /// Brother tape colour byte.
    pub tape_color: u8,
    /// Brother text colour byte.
    pub text_color: u8,
}

impl DetectedMedia {
    /// The media kind the type byte names.
    pub fn kind(&self) -> Option<MediaKind> {
        match self.media_type {
            0x00 => None,
            0x01 => Some(MediaKind::Laminated),
            0x03 => Some(MediaKind::NonLaminated),
            0x11 | 0x17 => Some(MediaKind::HeatShrink),
            0x13 => Some(MediaKind::FlagLabel),
            _ => Some(MediaKind::Other),
        }
    }
}

/// The built-in media matching what the printer reports, if any.
pub fn match_media(detected: &DetectedMedia) -> Option<MediaSpec> {
    let kind = detected.kind()?;
    builtin_media().into_iter().find(|m| m.width_code == detected.width_code && m.kind == kind)
}

/// Whether `profile` was designed for the cassette the printer reports. Laminated and
/// non-laminated tape of one width print the same, so only the width and family must agree.
pub fn profile_fits(profile: &LabelProfile, detected: &DetectedMedia) -> bool {
    let tze = |k: MediaKind| matches!(k, MediaKind::Laminated | MediaKind::NonLaminated);
    match detected.kind() {
        Some(kind) => profile.media.width_code == detected.width_code && (kind == profile.media.kind || (tze(kind) && tze(profile.media.kind))),
        None => false,
    }
}

/// A profile for the detected cassette that keeps `current`'s layout (length, orientation,
/// margins, cutting) and swaps the media.
pub fn adapt_profile(current: &LabelProfile, detected: &DetectedMedia) -> Option<LabelProfile> {
    let media = match_media(detected)?;
    Some(LabelProfile { media, ..current.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_ids_are_unique_and_findable() {
        let all = builtin_media();
        assert_eq!(all.len(), 12);
        for m in &all {
            assert_eq!(all.iter().filter(|o| o.id == m.id).count(), 1);
            assert!(m.printable_width_mm() <= m.width_mm + 1e-9, "{}", m.id);
        }
        assert_eq!(media_by_id("tze-3_5").map(|m| m.width_code), Some(4));
    }

    #[test]
    fn detection_maps_status_to_media() {
        let d = DetectedMedia { width_code: 12, media_type: 0x01, tape_color: 1, text_color: 8 };
        let m = match_media(&d).expect("12 mm");
        assert_eq!(m.id, "tze-12");
        let p = LabelProfile::new(m);
        assert!(profile_fits(&p, &d));
        let nl = DetectedMedia { media_type: 0x03, ..d };
        assert!(profile_fits(&p, &nl));
        let wide = DetectedMedia { width_code: 24, ..d };
        assert!(!profile_fits(&p, &wide));
        let adapted = adapt_profile(&p, &wide).expect("24 mm");
        assert_eq!(adapted.media.printable_dots, 128);
        assert!(match_media(&DetectedMedia { media_type: 0, ..d }).is_none());
    }

    #[test]
    fn presets_round_trip_and_import() {
        let dir = std::env::temp_dir().join(format!("rlabels-presets-{}", std::process::id()));
        let path = dir.join("presets.json");
        assert!(load_presets(&path).expect("missing is empty").is_empty());
        let p = Preset { name: "Mine".into(), profile: LabelProfile::new(builtin_media().remove(0)) };
        save_presets(&path, std::slice::from_ref(&p)).expect("save");
        assert_eq!(load_presets(&path).expect("load"), vec![p.clone()]);
        let _ = std::fs::remove_dir_all(dir);

        // A library written before the format was named still loads.
        let old = serde_json::json!({"version": 1, "presets": [p]}).to_string();
        assert_eq!(presets_from_json(old.as_bytes()).expect("old").len(), 1);
        let other = serde_json::json!({"format": "x", "version": 1, "presets": []}).to_string();
        assert!(matches!(presets_from_json(other.as_bytes()), Err(PresetError::NotPresets)));

        let mut lib = vec![p.clone()];
        let mut q = p.clone();
        q.profile.leading_mm = 5.0;
        assert_eq!(conflicts(&lib, std::slice::from_ref(&q)), ["Mine"]);
        assert_eq!(import_presets(&mut lib, vec![q.clone()], OnConflict::Skip), 0);
        assert_eq!(import_presets(&mut lib, vec![q.clone()], OnConflict::KeepBoth), 1);
        assert_eq!(lib[1].name, "Mine (2)");
        assert_eq!(import_presets(&mut lib, vec![q.clone()], OnConflict::Replace), 1);
        assert_eq!(lib[0], q);
    }
}
