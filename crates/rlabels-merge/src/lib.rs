//! Merge data and variables: the CSV/TSV data table, the values of `{{name}}` placeholders (data
//! variables mapped to table columns, date variables) and the sequence of labels a batch prints.

use chrono::{DateTime, Local};
use rlabels_model::{Document, MergeSettings, Variable, VariableKind};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Most fields one record keeps.
const MAX_FIELDS: usize = 1024;
/// Largest merge file read.
const MAX_FILE: u64 = 256 * 1024 * 1024;

/// Why merge data could not be read.
#[derive(Debug, thiserror::Error)]
pub enum MergeError {
    #[error("cannot read {path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{0} is larger than 256 MB")]
    TooLarge(PathBuf),
}

/// Loaded merge records.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MergeData {
    /// Field names: the header row, or `1`, `2`, ... without one.
    pub fields: Vec<String>,
    /// Records, each as long as `fields`.
    pub records: Vec<Vec<String>>,
    /// The delimiter used.
    pub delimiter: char,
}

impl MergeData {
    /// Parses delimited text. `delimiter: None` sniffs comma, semicolon or tab; `csv_name`
    /// prefers comma (the file is named `.csv`).
    pub fn parse(bytes: &[u8], delimiter: Option<char>, has_header: bool, csv_name: bool) -> Self {
        let text = decode_text(bytes);
        // The csv reader takes a one-byte delimiter; anything else falls back to sniffing.
        let delimiter = delimiter.filter(char::is_ascii).unwrap_or_else(|| sniff_delimiter(&text, csv_name));
        let mut rows = records(&text, delimiter, usize::MAX);
        rows.retain(|r| r.iter().any(|f| !f.trim().is_empty()));
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        let fields: Vec<String> = if has_header && !rows.is_empty() {
            let header = rows.remove(0);
            (0..width.max(header.len()))
                .map(|i| match header.get(i).map(|h| h.trim()) {
                    Some(h) if !h.is_empty() => h.to_owned(),
                    _ => (i + 1).to_string(),
                })
                .collect()
        } else {
            (1..=width).map(|i| i.to_string()).collect()
        };
        for r in &mut rows {
            r.resize(fields.len(), String::new());
        }
        MergeData { fields, records: rows, delimiter }
    }

    /// Reads `path` with `settings`.
    pub fn load(path: &Path, settings: &MergeSettings) -> Result<Self, MergeError> {
        let io = |source| MergeError::Io { path: path.to_owned(), source };
        let len = std::fs::metadata(path).map_err(io)?.len();
        if len > MAX_FILE {
            return Err(MergeError::TooLarge(path.to_owned()));
        }
        let bytes = std::fs::read(path).map_err(io)?;
        let csv_name = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("csv"));
        Ok(Self::parse(&bytes, settings.delimiter, settings.has_header, csv_name))
    }

    /// The value of field `name` in record `record`.
    pub fn value(&self, record: usize, name: &str) -> Option<&str> {
        let col = self.fields.iter().position(|f| f == name)?;
        self.records.get(record)?.get(col).map(String::as_str)
    }
}

/// Text of a data file: UTF-8 or UTF-16 by byte order mark, UTF-8 without one, else Windows-1252
/// (what spreadsheet programs on Windows write).
fn decode_text(bytes: &[u8]) -> String {
    if let Some((encoding, bom)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _) = encoding.decode_without_bom_handling(&bytes[bom..]);
        return text.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

/// Up to `max` records of `text`, each cut to [`MAX_FIELDS`] fields. Rows may differ in length.
fn records(text: &str, delimiter: char, max: usize) -> Vec<Vec<String>> {
    let mut reader =
        csv::ReaderBuilder::new().delimiter(u8::try_from(delimiter).unwrap_or(b',')).has_headers(false).flexible(true).from_reader(text.as_bytes());
    // The text is valid UTF-8, so the reader only fails on I/O, which a byte slice cannot.
    reader.records().map_while(Result::ok).take(max).map(|r| r.iter().take(MAX_FIELDS).map(str::to_owned).collect()).collect()
}

/// Picks comma, tab or semicolon: the one splitting the most of the first records into the same
/// number (more than one) of fields as the first record. Ties prefer comma, then tab. A `.csv`
/// file keeps comma when it splits every sampled record evenly.
fn sniff_delimiter(text: &str, csv_name: bool) -> char {
    const SAMPLE_RECORDS: usize = 50;
    let score = |d: char| {
        let rows = records(text, d, SAMPLE_RECORDS);
        let rows: Vec<usize> = rows.iter().filter(|r| r.iter().any(|f| !f.trim().is_empty())).map(Vec::len).collect();
        let first = rows.first().copied().unwrap_or(0);
        let even = if first > 1 { rows.iter().filter(|&&n| n == first).count() } else { 0 };
        (even, rows.len())
    };
    let scores = [',', '\t', ';'].map(|d| (d, score(d)));
    if csv_name
        && let Some((_, (even, total))) = scores.first()
        && *even > 0
        && even == total
    {
        return ',';
    }
    // max_by_key keeps the last maximum, so search in reverse to prefer the order above.
    scores.iter().rev().max_by_key(|(_, (even, _))| *even).filter(|(_, (even, _))| *even > 0).map_or(',', |(d, _)| *d)
}

/// The merge file of `settings`, resolved against the document's folder.
pub fn resolve_source(document_path: Option<&Path>, settings: &MergeSettings) -> PathBuf {
    let p = PathBuf::from(&settings.source);
    if p.is_absolute() {
        return p;
    }
    match document_path.and_then(Path::parent) {
        Some(dir) => dir.join(p),
        None => p,
    }
}

/// `source` written relative to the document's folder when it lies inside it.
pub fn relative_source(document_path: Option<&Path>, source: &Path) -> String {
    if let Some(dir) = document_path.and_then(Path::parent)
        && let Ok(rel) = source.strip_prefix(dir)
    {
        return rel.to_string_lossy().into_owned();
    }
    source.to_string_lossy().into_owned()
}

/// The value of a date variable printed at `now`; `None` for a data variable.
pub fn variable_value(var: &Variable, now: &DateTime<Local>) -> Option<String> {
    match &var.kind {
        VariableKind::Data { .. } => None,
        VariableKind::DateTime { format, offset_days } => {
            let at = now.checked_add_signed(chrono::TimeDelta::days(*offset_days)).unwrap_or(*now);
            let mut s = String::new();
            // An invalid format string makes chrono's Display fail; show the format instead.
            if write!(s, "{}", at.format(format)).is_err() {
                return Some(format.clone());
            }
            Some(s)
        }
    }
}

/// One label of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelItem {
    /// The merge record, or `None` without merge data.
    pub record: Option<usize>,
    /// The label's place in the job, 0-based (drives counters).
    pub index: u64,
}

/// The labels a job prints: every record (or one label without data) `copies` times. With
/// `collate`, the whole set repeats `copies` times; without, each record's copies come together.
pub fn job_items(records: Option<usize>, copies: u32, collate: bool) -> Vec<LabelItem> {
    let copies = copies.max(1) as usize;
    let recs: Vec<Option<usize>> = match records {
        Some(n) => (0..n).map(Some).collect(),
        None => vec![None],
    };
    let order: Vec<Option<usize>> = if collate {
        (0..copies).flat_map(|_| recs.iter().copied()).collect()
    } else {
        recs.iter().flat_map(|r| std::iter::repeat_n(*r, copies)).collect()
    };
    order.into_iter().enumerate().map(|(i, record)| LabelItem { record, index: i as u64 }).collect()
}

/// Placeholder values for one label: merge fields first, then variables.
pub struct LabelValues<'a> {
    pub doc: &'a Document,
    pub data: Option<&'a MergeData>,
    pub item: LabelItem,
    pub now: DateTime<Local>,
}

impl LabelValues<'_> {
    /// The value of `{{name}}`: a defined variable first (a data variable reads its mapped column
    /// of the current row, or its sample without data), else the column called `name`. `None`
    /// leaves the placeholder as written.
    pub fn get(&self, name: &str) -> Option<String> {
        let row = |column: &str| {
            let (data, r) = (self.data?, self.item.record?);
            data.value(r, column).map(str::to_owned)
        };
        match self.doc.variables.iter().find(|v| v.name == name) {
            Some(var) => match &var.kind {
                VariableKind::Data { sample, .. } => {
                    let column = var.column().unwrap_or(name);
                    if self.item.record.is_some() && self.data.is_some() { row(column) } else { (!sample.is_empty()).then(|| sample.clone()) }
                }
                VariableKind::DateTime { .. } => variable_value(var, &self.now),
            },
            None => row(name),
        }
    }
}

/// The variables that read `column` of the data table.
pub fn variables_on_column<'a>(doc: &'a Document, column: &str) -> Vec<&'a str> {
    doc.variables.iter().filter(|v| v.column() == Some(column)).map(|v| v.name.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_with_header_and_sniffs_delimiter() {
        let d = MergeData::parse("name;sku\nBolt;\"B-1\"\n\nNut;N-2;extra\n".as_bytes(), None, true, false);
        assert_eq!(d.delimiter, ';');
        assert_eq!(d.fields, ["name", "sku", "3"]);
        assert_eq!(d.records.len(), 2);
        assert_eq!(d.value(0, "sku"), Some("B-1"));
        assert_eq!(d.value(0, "3"), Some(""));
        assert_eq!(d.value(1, "3"), Some("extra"));
    }

    #[test]
    fn quoted_fields_and_comma_preference() {
        let d = MergeData::parse(b"name,note\n\"Bolt, M4\",\"a;b\"\n", None, true, true);
        assert_eq!(d.delimiter, ',');
        assert_eq!(d.value(0, "name"), Some("Bolt, M4"));
        assert_eq!(d.value(0, "note"), Some("a;b"));
        // A .csv file written with semicolons (as some locales do) is still read right.
        let d = MergeData::parse(b"a;b\n1;2\n", None, true, true);
        assert_eq!(d.delimiter, ';');
        // One column: comma, one field per row.
        let d = MergeData::parse(b"name\nx\n", None, true, false);
        assert_eq!(d.fields, ["name"]);
        assert_eq!(d.value(0, "name"), Some("x"));
    }

    #[test]
    fn decodes_utf16() {
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend("n\nä\n".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(MergeData::parse(&bytes, None, true, false).value(0, "n"), Some("ä"));
    }

    #[test]
    fn without_header_fields_are_numbered() {
        let d = MergeData::parse(b"a\tb\nc\td\n", None, false, false);
        assert_eq!(d.delimiter, '\t');
        assert_eq!(d.fields, ["1", "2"]);
        assert_eq!(d.value(1, "2"), Some("d"));
    }

    #[test]
    fn decodes_utf8_bom_and_latin1() {
        let d = MergeData::parse(b"\xef\xbb\xbfname\nGr\xc3\xbc\xc3\x9fe\n", Some(','), true, true);
        assert_eq!(d.value(0, "name"), Some("Grüße"));
        let d = MergeData::parse(b"name\nGr\xfc\xdfe\n", Some(','), true, true);
        assert_eq!(d.value(0, "name"), Some("Grüße"));
    }

    #[test]
    fn dates() {
        let now = Local::now();
        let mut d = Variable::date("d");
        d.kind = VariableKind::DateTime { format: "%Y-%m-%d".into(), offset_days: 1 };
        let tomorrow = now + chrono::TimeDelta::days(1);
        assert_eq!(variable_value(&d, &now), Some(tomorrow.format("%Y-%m-%d").to_string()));
        let bad = Variable { name: "d".into(), kind: VariableKind::DateTime { format: "%Q".into(), offset_days: 0 } };
        assert_eq!(variable_value(&bad, &now).as_deref(), Some("%Q"));
        assert_eq!(variable_value(&Variable::data("x"), &now), None);
    }

    #[test]
    fn job_order_and_values() {
        let items = job_items(Some(2), 2, false);
        assert_eq!(items.iter().map(|i| i.record).collect::<Vec<_>>(), [Some(0), Some(0), Some(1), Some(1)]);
        let items = job_items(Some(2), 2, true);
        assert_eq!(items.iter().map(|i| i.record).collect::<Vec<_>>(), [Some(0), Some(1), Some(0), Some(1)]);
        assert_eq!(job_items(None, 3, false).len(), 3);

        let mut doc = Document::default();
        doc.variables.push(Variable { name: "who".into(), kind: VariableKind::Data { column: Some("name".into()), sample: "Sample".into() } });
        doc.variables.push(Variable::data("sku"));
        let data = MergeData::parse(b"name,sku\nA,1\nB,2\n", None, true, true);
        let at = |item, data| LabelValues { doc: &doc, data, item, now: Local::now() };
        let v = at(items[3], Some(&data));
        assert_eq!(v.get("who").as_deref(), Some("B"));
        assert_eq!(v.get("sku").as_deref(), Some("2"));
        // An undefined placeholder reads the column of that name.
        assert_eq!(v.get("name").as_deref(), Some("B"));
        assert_eq!(v.get("other"), None);
        // Without data: the sample, or nothing.
        let none = LabelItem { record: None, index: 0 };
        let v = at(none, None);
        assert_eq!(v.get("who").as_deref(), Some("Sample"));
        assert_eq!(v.get("sku"), None);
        assert_eq!(variables_on_column(&doc, "name"), ["who"]);
        assert_eq!(variables_on_column(&doc, "sku"), ["sku"]);
    }

    #[test]
    fn sources_resolve_against_the_document() {
        let doc = Path::new("/labels/shelf.rlabel");
        let s = MergeSettings { source: "data/items.csv".into(), delimiter: None, has_header: true };
        assert_eq!(resolve_source(Some(doc), &s), PathBuf::from("/labels/data/items.csv"));
        assert_eq!(relative_source(Some(doc), Path::new("/labels/data/items.csv")), "data/items.csv");
        assert_eq!(relative_source(Some(doc), Path::new("/other/x.csv")), "/other/x.csv");
    }
}
