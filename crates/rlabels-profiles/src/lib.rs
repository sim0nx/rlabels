//! Label profiles: the printer models and the tape each takes (from ptouch-rs' device and tape
//! tables), the user's preset library and `.rlpresets` files, and the mapping from what a printer
//! reports about its cassette to a media entry.

use ptouch_core::DeviceFlags;
use ptouch_core::device::DeviceInfo;
use rlabels_model::{LabelProfile, MediaKind, MediaSpec};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The TZe width codes rlabels lists (the code is the width in mm, 4 for 3.5 mm). ptouch-rs'
/// tables also have 21 mm, which no TZe tape has.
const TZE_CODES: [u8; 7] = [4, 6, 9, 12, 18, 24, 36];

/// A printer model labels can be designed for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterModel {
    /// ptouch-rs' model name, e.g. `PT-E550W`.
    pub name: String,
    /// Head resolution in dots per inch.
    pub dpi: u16,
    /// Dots across the print head.
    pub head_dots: u16,
}

/// The model name without a mode suffix: `PT-P700 (PLite Mode)` is the `PT-P700`.
pub fn base_model(name: &str) -> &str {
    name.split(" (").next().unwrap_or(name)
}

/// ptouch-rs' entry for model `name` (its normal mode, not PLite).
fn device_info(name: &str) -> Option<&'static DeviceInfo> {
    ptouch_core::device::supported_devices().iter().find(|d| d.name == name && !d.flags.contains(DeviceFlags::PLITE))
}

/// Every printer model ptouch-rs can print to, by name.
pub fn printer_models() -> Vec<PrinterModel> {
    let mut out: Vec<PrinterModel> = Vec::new();
    for d in ptouch_core::device::supported_devices() {
        if d.flags.intersects(DeviceFlags::PLITE.union(DeviceFlags::UNSUP_RASTER)) || out.iter().any(|m| m.name == d.name) {
            continue;
        }
        out.push(PrinterModel { name: d.name.to_owned(), dpi: d.dpi, head_dots: d.max_px });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The model called `name` (a mode suffix is ignored).
pub fn printer_model(name: &str) -> Option<PrinterModel> {
    device_info(base_model(name)).map(|d| PrinterModel { name: d.name.to_owned(), dpi: d.dpi, head_dots: d.max_px })
}

/// The tape model `model` takes: TZe laminated and non-laminated, each width its head can print
/// on, with the printable dots ptouch-rs uses for it. Empty for an unknown model.
///
/// HSe heat-shrink tube and FLe flag labels are not listed: ptouch-rs has no print areas for them.
pub fn media_for(model: &str) -> Vec<MediaSpec> {
    let Some(info) = device_info(base_model(model)) else { return Vec::new() };
    let tapes: Vec<_> = ptouch_core::tape::supported_tapes_for_device(info)
        .iter()
        .filter(|t| TZE_CODES.contains(&t.width_mm))
        .filter_map(|t| ptouch_core::tape::find_tape_for_device(t.width_mm, info))
        .collect();
    let mut out = Vec::new();
    for (kind, prefix, label) in [(MediaKind::Laminated, "tze", "TZe"), (MediaKind::NonLaminated, "tzen", "TZe non-laminated")] {
        for t in &tapes {
            let mm = if t.width_mm == 4 { 3.5 } else { f64::from(t.width_mm) };
            out.push(MediaSpec {
                id: format!("{prefix}-{}", width_id(mm)),
                name: format!("{label} {} mm", width_text(mm)),
                kind,
                width_mm: mm,
                width_code: t.width_mm,
                printable_dots: t.pixels,
                dpi: info.dpi,
                die_cut_length_mm: None,
            });
        }
    }
    out
}

/// Model `model`'s media with `id`.
pub fn media_by_id(model: &str, id: &str) -> Option<MediaSpec> {
    media_for(model).into_iter().find(|m| m.id == id)
}

/// `profile` for printer `model`: the same tape if the model takes it, else the same kind of tape
/// of the nearest width. The layout (length, orientation, margins, cutting) stays. `None` for an
/// unknown model.
pub fn retarget(profile: &LabelProfile, model: &str) -> Option<LabelProfile> {
    let name = printer_model(model)?.name;
    let media = media_for(&name);
    let same = media.iter().find(|m| m.id == profile.media.id).cloned();
    let nearest = || {
        media
            .iter()
            .filter(|m| m.kind == profile.media.kind)
            .min_by(|a, b| (a.width_mm - profile.media.width_mm).abs().total_cmp(&(b.width_mm - profile.media.width_mm).abs()))
            .cloned()
    };
    let media = same.or_else(nearest).or_else(|| media.first().cloned())?;
    Some(LabelProfile { printer: name, media, ..profile.clone() })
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

/// Model `model`'s media matching what the printer reports, if any.
pub fn match_media(model: &str, detected: &DetectedMedia) -> Option<MediaSpec> {
    let kind = detected.kind()?;
    media_for(model).into_iter().find(|m| m.width_code == detected.width_code && m.kind == kind)
}

/// A readable name for the reported cassette on `model`.
pub fn detected_name(model: &str, detected: &DetectedMedia) -> String {
    match_media(model, detected).map(|m| m.name).unwrap_or_else(|| {
        let mm = if detected.width_code == 4 { "3.5".to_owned() } else { detected.width_code.to_string() };
        format!("{mm} mm {}", detected.kind().map_or("media", MediaKind::name))
    })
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

/// A profile for printer `model` and its detected cassette that keeps `current`'s layout (length,
/// orientation, margins, cutting).
pub fn adapt_profile(current: &LabelProfile, model: &str, detected: &DetectedMedia) -> Option<LabelProfile> {
    let model = printer_model(model)?.name;
    let media = match_media(&model, detected)?;
    Some(LabelProfile { printer: model, media, ..current.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_follow_the_printer_model() {
        let models = printer_models();
        assert!(models.iter().any(|m| m.name == "PT-E550W"));
        assert!(models.iter().all(|m| !m.name.contains("PLite")));
        for model in &models {
            let all = media_for(&model.name);
            assert!(!all.is_empty(), "{}", model.name);
            for m in &all {
                assert_eq!(all.iter().filter(|o| o.id == m.id).count(), 1);
                assert!(m.printable_width_mm() <= m.width_mm + 1e-9, "{} {}", model.name, m.id);
                assert!(m.printable_dots <= model.head_dots);
            }
        }
        // The E550W: TZe 3.5 to 24 mm with its own print areas.
        let e550 = media_for("PT-E550W");
        assert_eq!(e550.len(), 12);
        assert_eq!(media_by_id("PT-E550W", "tze-3_5").map(|m| m.width_code), Some(4));
        assert_eq!(media_by_id("PT-E550W", "tze-12").map(|m| m.printable_dots), Some(70));
        assert!(media_by_id("PT-E550W", "tze-36").is_none());
        // A 360 dpi model with a wide head takes 36 mm tape.
        let wide = media_by_id("PT-9700PC", "tze-36").expect("36 mm");
        assert_eq!((wide.dpi, wide.printable_dots), (360, 384));
        assert!(media_for("PT-Unknown").is_empty());
        assert_eq!(base_model("PT-P700 (PLite Mode)"), "PT-P700");
    }

    #[test]
    fn retargeting_keeps_the_tape_or_takes_the_nearest() {
        let p = LabelProfile::new(media_by_id("PT-E550W", "tze-24").expect("24 mm"));
        let r = retarget(&p, "PT-9700PC").expect("known model");
        assert_eq!((r.printer.as_str(), r.media.id.as_str(), r.media.dpi), ("PT-9700PC", "tze-24", 360));
        let wide = retarget(&r, "PT-9700PC").map(|r| LabelProfile { media: media_by_id("PT-9700PC", "tze-36").expect("36"), ..r }).expect("36");
        let back = retarget(&wide, "PT-E550W").expect("known model");
        assert_eq!(back.media.id, "tze-24");
        assert!(retarget(&p, "PT-Unknown").is_none());
    }

    #[test]
    fn detection_maps_status_to_media() {
        let d = DetectedMedia { width_code: 12, media_type: 0x01, tape_color: 1, text_color: 8 };
        let m = match_media("PT-E550W", &d).expect("12 mm");
        assert_eq!(m.id, "tze-12");
        let p = LabelProfile::new(m);
        assert!(profile_fits(&p, &d));
        let nl = DetectedMedia { media_type: 0x03, ..d };
        assert!(profile_fits(&p, &nl));
        let wide = DetectedMedia { width_code: 24, ..d };
        assert!(!profile_fits(&p, &wide));
        let adapted = adapt_profile(&p, "PT-E550W", &wide).expect("24 mm");
        assert_eq!(adapted.media.printable_dots, 128);
        assert!(match_media("PT-E550W", &DetectedMedia { media_type: 0, ..d }).is_none());
        assert_eq!(detected_name("PT-E550W", &DetectedMedia { width_code: 4, media_type: 0x11, ..d }), "3.5 mm Heat-shrink tube (HSe)");
    }

    #[test]
    fn presets_round_trip_and_import() {
        let dir = std::env::temp_dir().join(format!("rlabels-presets-{}", std::process::id()));
        let path = dir.join("presets.json");
        assert!(load_presets(&path).expect("missing is empty").is_empty());
        let p = Preset { name: "Mine".into(), profile: LabelProfile::new(media_for("PT-E550W").remove(0)) };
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
