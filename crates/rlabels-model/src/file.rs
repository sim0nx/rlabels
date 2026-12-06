//! The `.rlabel` file: a zip holding `mimetype`, `document.json`, `assets/<key>` and an optional
//! `preview.png`. `document.json` is `{"format": "rlabel", "version": N, "document": {...}}`;
//! older versions are migrated on load.

use crate::document::{Asset, Document};
use serde_json::Value;
use std::io::{Cursor, Read, Seek, Write};
use std::path::Path;

/// The file extension, without the dot.
pub const EXTENSION: &str = "rlabel";
/// The media type stored first in the zip.
pub const MIME_TYPE: &str = "application/x-rlabel+zip";
/// The document schema version this build writes.
pub const FORMAT_VERSION: u32 = 3;

const FORMAT_TAG: &str = "rlabel";
const MAX_ENTRY: u64 = 64 * 1024 * 1024;

/// Why a file could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("not an rlabel file: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("invalid document: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not an rlabel document")]
    NotRlabel,
    #[error("the file was written by a newer rlabels (format {0}); this build reads up to {FORMAT_VERSION}")]
    TooNew(u32),
    #[error("entry {0} is larger than {MAX_ENTRY} bytes")]
    TooLarge(String),
}

/// Writes `doc` (and an optional PNG preview) as `.rlabel` bytes.
pub fn to_bytes(doc: &Document, preview_png: Option<&[u8]>) -> Result<Vec<u8>, FileError> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    zip.start_file("mimetype", stored)?;
    zip.write_all(MIME_TYPE.as_bytes())?;

    let json = serde_json::json!({
        "format": FORMAT_TAG,
        "version": FORMAT_VERSION,
        "document": doc,
    });
    zip.start_file("document.json", deflated)?;
    zip.write_all(&serde_json::to_vec_pretty(&json)?)?;

    for (key, asset) in &doc.assets {
        zip.start_file(format!("assets/{key}"), deflated)?;
        zip.write_all(&asset.bytes)?;
        if asset.file_name != *key {
            zip.start_file(format!("assets/{key}.name"), deflated)?;
            zip.write_all(asset.file_name.as_bytes())?;
        }
    }
    if let Some(png) = preview_png {
        zip.start_file("preview.png", stored)?;
        zip.write_all(png)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// Reads a document from `.rlabel` bytes.
pub fn from_bytes(bytes: &[u8]) -> Result<Document, FileError> {
    from_reader(Cursor::new(bytes))
}

/// Reads a document from a `.rlabel` stream.
pub fn from_reader<R: Read + Seek>(reader: R) -> Result<Document, FileError> {
    let mut zip = zip::ZipArchive::new(reader)?;
    let json = read_entry(&mut zip, "document.json")?;
    let value: Value = serde_json::from_slice(&json)?;
    let value = migrate(value)?;
    let mut doc: Document = serde_json::from_value(value)?;

    let keys: Vec<String> = zip
        .file_names()
        .filter_map(|n| Some(n.ok()?.strip_prefix("assets/")?.to_owned()))
        .filter(|k| valid_key(k) && !k.ends_with(".name"))
        .collect();
    for key in keys {
        let bytes = read_entry(&mut zip, &format!("assets/{key}"))?;
        let file_name = match read_entry(&mut zip, &format!("assets/{key}.name")) {
            Ok(name) => String::from_utf8_lossy(&name).into_owned(),
            Err(_) => key.clone(),
        };
        doc.assets.insert(key, Asset { file_name, bytes: bytes.into() });
    }
    Ok(doc)
}

/// The preview image of a `.rlabel` file, if it has one.
pub fn preview_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    read_entry(&mut zip, "preview.png").ok()
}

/// Saves `doc` to `path` atomically: written beside it, flushed, then renamed over it.
pub fn save(doc: &Document, path: &Path, preview_png: Option<&[u8]>) -> Result<(), FileError> {
    let bytes = to_bytes(doc, preview_png)?;
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("label");
    let tmp = dir.join(format!(".{file_name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Loads a document from `path`.
pub fn load(path: &Path) -> Result<Document, FileError> {
    let f = std::fs::File::open(path)?;
    from_reader(std::io::BufReader::new(f))
}

fn read_entry<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Result<Vec<u8>, FileError> {
    let entry = zip.by_name(name)?;
    if entry.size() > MAX_ENTRY {
        return Err(FileError::TooLarge(name.to_owned()));
    }
    let mut out = Vec::with_capacity(entry.size() as usize);
    entry.take(MAX_ENTRY + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_ENTRY {
        return Err(FileError::TooLarge(name.to_owned()));
    }
    Ok(out)
}

fn valid_key(key: &str) -> bool {
    !key.is_empty() && !key.starts_with('.') && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Brings a `document.json` value of any known version to the current schema and returns the
/// inner document.
fn migrate(value: Value) -> Result<Value, FileError> {
    if value.get("format").and_then(Value::as_str) != Some(FORMAT_TAG) {
        return Err(FileError::NotRlabel);
    }
    let version = value.get("version").and_then(Value::as_u64).ok_or(FileError::NotRlabel)? as u32;
    if version > FORMAT_VERSION {
        return Err(FileError::TooNew(version));
    }
    let mut doc = value.get("document").cloned().ok_or(FileError::NotRlabel)?;
    // One step per version.
    if version < 2 {
        v1_to_v2(&mut doc);
    }
    if version < 3 {
        v2_to_v3(&mut doc);
    }
    Ok(doc)
}

/// Version 3 has data and date variables only: a counter becomes a data variable whose sample is
/// its first value, a fixed text one whose sample is the text.
fn v2_to_v3(doc: &mut Value) {
    let Some(vars) = doc.get_mut("variables").and_then(Value::as_array_mut) else {
        return;
    };
    for var in vars {
        let Some(kind) = var.get_mut("kind") else { continue };
        let sample = match kind.get("type").and_then(Value::as_str) {
            Some("counter") => {
                let text = |k: &str| kind.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
                let start = kind.get("start").and_then(Value::as_i64).unwrap_or(1);
                let width = kind.get("width").and_then(Value::as_u64).unwrap_or(0) as usize;
                format!("{}{start:0width$}{}", text("prefix"), text("suffix"))
            }
            Some("text") => kind.get("value").and_then(Value::as_str).unwrap_or("").to_owned(),
            _ => continue,
        };
        *kind = serde_json::json!({"type": "data", "sample": sample});
    }
}

/// Version 2 writes placeholders as `{{name}}` instead of `${name}`: rewrites every object's
/// `text` and `data` string.
fn v1_to_v2(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                match v {
                    Value::String(s) if key == "text" || key == "data" => {
                        *s = crate::template::from_dollar_syntax(s);
                    }
                    _ => v1_to_v2(v),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(v1_to_v2),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::*;

    fn sample() -> Document {
        let mut d = Document { name: "Sample".into(), ..Default::default() };
        let key = d.add_asset("logo.PNG", vec![1, 2, 3]);
        let id = d.alloc_id();
        d.objects.push(Object::new(id, 1.0, 1.0, 20.0, 8.0, ObjectKind::Text(TextObject::default())));
        let id = d.alloc_id();
        d.objects.push(Object::new(
            id,
            22.0,
            1.0,
            8.0,
            8.0,
            ObjectKind::Image(ImageObject { asset: key, fit: Fit::Contain, monochrome: Monochrome::Dither }),
        ));
        let id = d.alloc_id();
        d.objects.push(Object::new(id, 31.0, 1.0, 8.0, 8.0, ObjectKind::Barcode(BarcodeObject::new(Symbology::Qr, "{{sku}}"))));
        d
    }

    #[test]
    fn round_trips() {
        let d = sample();
        let bytes = to_bytes(&d, Some(b"png")).expect("write");
        let back = from_bytes(&bytes).expect("read");
        assert_eq!(back, d);
        assert_eq!(back.assets["image-1.png"].file_name, "logo.PNG");
        assert_eq!(preview_png(&bytes).as_deref(), Some(&b"png"[..]));
    }

    #[test]
    fn rejects_newer_and_foreign_files() {
        let v = serde_json::json!({"format": "rlabel", "version": FORMAT_VERSION + 1, "document": {}});
        assert!(matches!(migrate(v), Err(FileError::TooNew(_))));
        assert!(matches!(migrate(serde_json::json!({"format": "x"})), Err(FileError::NotRlabel)));
    }

    #[test]
    fn asset_keys_cannot_escape() {
        assert!(!valid_key("../x"));
        assert!(!valid_key("a/b"));
        assert!(valid_key("image-1.png"));
    }

    #[test]
    fn version_1_placeholders_migrate() {
        let v = serde_json::json!({"format": "rlabel", "version": 1, "document": {
            "objects": [{"kind": {"text": "Hi ${ name }, $$1"}}, {"kind": {"data": "${sku}"}}]
        }});
        let doc = migrate(v).unwrap();
        assert_eq!(doc["objects"][0]["kind"]["text"], "Hi {{name}}, $1");
        assert_eq!(doc["objects"][1]["kind"]["data"], "{{sku}}");
    }

    #[test]
    fn version_2_variables_migrate() {
        let v = serde_json::json!({"format": "rlabel", "version": 2, "document": {"variables": [
            {"name": "n", "kind": {"type": "counter", "start": 7, "width": 3, "prefix": "S"}},
            {"name": "t", "kind": {"type": "text", "value": "ACME"}},
            {"name": "d", "kind": {"type": "date-time", "format": "%Y"}}
        ]}});
        let doc = migrate(v).unwrap();
        let vars: Vec<crate::Variable> = serde_json::from_value(doc["variables"].clone()).unwrap();
        assert_eq!(vars[0].kind, crate::VariableKind::Data { column: None, sample: "S007".into() });
        assert_eq!(vars[1].kind, crate::VariableKind::Data { column: None, sample: "ACME".into() });
        assert_eq!(vars[2].kind, crate::VariableKind::DateTime { format: "%Y".into(), offset_days: 0 });
    }
}
