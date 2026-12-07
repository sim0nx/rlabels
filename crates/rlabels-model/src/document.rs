//! The label document.

use crate::object::{Object, ObjectId};
use crate::profile::{LabelProfile, LengthMode, MediaKind, MediaSpec, Orientation};
use crate::variable::Variable;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A file embedded in the document (an image).
#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    /// The original file name, for display.
    pub file_name: String,
    pub bytes: Arc<[u8]>,
}

/// Where merge data comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeSettings {
    /// The CSV/TSV file, relative to the document's folder where possible.
    pub source: String,
    /// Field delimiter; `None` sniffs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delimiter: Option<char>,
    /// The first row names the fields. Without it fields are `1`, `2`, ...
    #[serde(default = "yes")]
    pub has_header: bool,
}

fn yes() -> bool {
    true
}

/// A label design.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    #[serde(default)]
    pub name: String,
    pub profile: LabelProfile,
    #[serde(default)]
    pub objects: Vec<Object>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeSettings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<Variable>,
    /// Embedded files by key. Stored next to `document.json` in the `.rlabel` zip.
    #[serde(skip)]
    pub assets: BTreeMap<String, Asset>,
    /// The next free object id.
    #[serde(default)]
    pub next_id: u64,
}

impl Default for Document {
    fn default() -> Self {
        Document::new(LabelProfile::new(default_media()))
    }
}

/// TZe 12 mm on the default printer (PT-E550W, 180 dpi), the default for new documents.
pub fn default_media() -> MediaSpec {
    MediaSpec {
        id: "tze-12".into(),
        name: "TZe 12 mm".into(),
        kind: MediaKind::Laminated,
        width_mm: 12.0,
        width_code: 12,
        printable_dots: 70,
        dpi: 180,
        die_cut_length_mm: None,
    }
}

impl Document {
    pub fn new(profile: LabelProfile) -> Self {
        Document { name: String::new(), profile, objects: Vec::new(), merge: None, variables: Vec::new(), assets: BTreeMap::new(), next_id: 1 }
    }

    /// A fresh object id.
    pub fn alloc_id(&mut self) -> ObjectId {
        let used = self.objects.iter().map(|o| o.id.0).max().unwrap_or(0);
        self.next_id = self.next_id.max(used + 1);
        let id = ObjectId(self.next_id);
        self.next_id += 1;
        id
    }

    pub fn object(&self, id: ObjectId) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }

    pub fn object_mut(&mut self, id: ObjectId) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.id == id)
    }

    pub fn index_of(&self, id: ObjectId) -> Option<usize> {
        self.objects.iter().position(|o| o.id == id)
    }

    /// The label length along the tape in mm, from the profile and, for automatic length, the
    /// objects' extent plus the trailing margin.
    pub fn length_mm(&self) -> f64 {
        match self.profile.length {
            LengthMode::Fixed { length_mm } => length_mm.max(1.0),
            LengthMode::Auto { min_mm } => {
                let extent = self
                    .objects
                    .iter()
                    .filter(|o| o.visible)
                    .map(|o| {
                        let (_, _, x1, y1) = o.bounds();
                        match self.profile.orientation {
                            Orientation::Horizontal => x1,
                            Orientation::Vertical => y1,
                        }
                    })
                    .fold(0.0, f64::max);
                (extent + self.profile.trailing_mm).max(min_mm).max(1.0)
            }
        }
    }

    /// The design size `(width, height)` in mm.
    pub fn size_mm(&self) -> (f64, f64) {
        self.profile.design_size(self.length_mm())
    }

    /// The area the head prints, `(x0, y0, x1, y1)` in mm: the printable band across the tape and
    /// the whole label along it.
    pub fn print_area(&self) -> (f64, f64, f64, f64) {
        let (x, y, w, h) = self.profile.printable_rect(self.length_mm());
        (x, y, x + w, y + h)
    }

    /// The printable band across the tape, `(start, end)` in mm on the design axis that runs
    /// across it (x for vertical labels, y for horizontal ones).
    pub fn band(&self) -> (f64, f64) {
        let (x0, y0, x1, y1) = self.print_area();
        match self.profile.orientation {
            Orientation::Vertical => (x0, x1),
            Orientation::Horizontal => (y0, y1),
        }
    }

    /// Whether any part of `o` lies outside the print area (and would be cut off).
    pub fn outside_print_area(&self, o: &Object) -> bool {
        const EPS: f64 = 0.01;
        let (ax0, ay0, ax1, ay1) = self.print_area();
        let (x0, y0, x1, y1) = o.bounds();
        x0 < ax0 - EPS || y0 < ay0 - EPS || x1 > ax1 + EPS || y1 > ay1 + EPS
    }

    /// Every `{{name}}` used by text and barcode objects.
    pub fn placeholders(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for o in &self.objects {
            let text = match &o.kind {
                crate::ObjectKind::Text(t) => &t.text,
                crate::ObjectKind::Barcode(b) => &b.data,
                _ => continue,
            };
            for n in crate::template::placeholders(text) {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
        names
    }

    /// Adds `bytes` as an asset and returns its key.
    pub fn add_asset(&mut self, file_name: &str, bytes: Vec<u8>) -> String {
        let ext: String = std::path::Path::new(file_name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin")
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(8)
            .collect::<String>()
            .to_ascii_lowercase();
        let mut n = self.assets.len() + 1;
        let key = loop {
            let key = format!("image-{n}.{ext}");
            if !self.assets.contains_key(&key) {
                break key;
            }
            n += 1;
        };
        self.assets.insert(key.clone(), Asset { file_name: file_name.to_owned(), bytes: bytes.into() });
        key
    }

    /// Drops assets no object uses.
    pub fn prune_assets(&mut self) {
        let used: Vec<&str> = self
            .objects
            .iter()
            .filter_map(|o| match &o.kind {
                crate::ObjectKind::Image(i) => Some(i.asset.as_str()),
                _ => None,
            })
            .collect();
        let unused: Vec<String> = self.assets.keys().filter(|k| !used.contains(&k.as_str())).cloned().collect();
        for k in unused {
            self.assets.remove(&k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::{ObjectKind, ShapeStyle};

    #[test]
    fn auto_length_follows_content() {
        let mut d = Document::default();
        assert_eq!(d.profile.orientation, Orientation::Vertical);
        d.profile.orientation = Orientation::Horizontal;
        assert_eq!(d.length_mm(), 10.0);
        let id = d.alloc_id();
        d.objects.push(Object::new(id, 2.0, 1.0, 30.0, 5.0, ObjectKind::Box(ShapeStyle::default())));
        assert_eq!(d.length_mm(), 34.0);
        assert_eq!(d.size_mm(), (34.0, 12.0));
        d.profile.orientation = Orientation::Vertical;
        assert_eq!(d.size_mm(), (12.0, 10.0));
    }

    #[test]
    fn ids_are_unique() {
        let mut d = Document::default();
        let a = d.alloc_id();
        d.next_id = 0;
        d.objects.push(Object::new(a, 0.0, 0.0, 1.0, 1.0, ObjectKind::Box(ShapeStyle::default())));
        assert_ne!(d.alloc_id(), a);
    }

    #[test]
    fn print_area_and_outside() {
        let mut d = Document::default();
        d.profile.length = LengthMode::Fixed { length_mm: 30.0 };
        // TZe 12 mm: 70 dots at 180 dpi = 9.88 mm band, 1.06 mm edge each side.
        let (b0, b1) = d.band();
        assert!((b0 - 1.061).abs() < 0.01 && (b1 - 10.939).abs() < 0.01);
        let inside = Object::new(ObjectId(1), 2.0, 1.0, 8.0, 5.0, ObjectKind::Box(ShapeStyle::default()));
        assert!(!d.outside_print_area(&inside));
        let wide = Object::new(ObjectId(2), 0.5, 1.0, 8.0, 5.0, ObjectKind::Box(ShapeStyle::default()));
        assert!(d.outside_print_area(&wide));
        let long = Object::new(ObjectId(3), 2.0, 28.0, 8.0, 5.0, ObjectKind::Box(ShapeStyle::default()));
        assert!(d.outside_print_area(&long));
        d.profile.orientation = Orientation::Horizontal;
        assert_eq!(d.band(), (b0, b1));
        assert!(!d.outside_print_area(&Object::new(ObjectId(4), 1.0, 2.0, 20.0, 5.0, ObjectKind::Box(ShapeStyle::default()))));
    }
}
