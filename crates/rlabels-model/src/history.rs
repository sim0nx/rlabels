//! Undo and redo by document snapshots. Documents are small (assets are shared), so a snapshot per
//! step keeps undo exact and simple.

use crate::Document;

/// The undo history of one document.
#[derive(Debug, Clone)]
pub struct History {
    undo: Vec<(String, Document)>,
    redo: Vec<(String, Document)>,
    limit: usize,
    /// The undo depth of the saved state; `None` once no undo or redo leads back to it.
    saved: Option<usize>,
    /// The key of the current run of merged edits.
    merge_key: Option<String>,
}

impl Default for History {
    fn default() -> Self {
        History { undo: Vec::new(), redo: Vec::new(), limit: 200, saved: Some(0), merge_key: None }
    }
}

impl History {
    /// Records `before`, the document as it was before an edit named `label`.
    pub fn record(&mut self, label: impl Into<String>, before: Document) {
        // A saved state further along the redo stack is gone with it.
        if self.saved.is_some_and(|at| at > self.undo.len()) {
            self.saved = None;
        }
        self.undo.push((label.into(), before));
        if self.undo.len() > self.limit {
            self.undo.remove(0);
            self.saved = self.saved.and_then(|at| at.checked_sub(1));
        }
        self.redo.clear();
        self.merge_key = None;
    }

    /// Takes back the last edit: swaps `doc` with the snapshot before it.
    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some((label, before)) = self.undo.pop() else {
            return false;
        };
        self.merge_key = None;
        let after = std::mem::replace(doc, before);
        self.redo.push((label, after));
        true
    }

    /// Does the last undone edit again.
    pub fn redo(&mut self, doc: &mut Document) -> bool {
        let Some((label, after)) = self.redo.pop() else {
            return false;
        };
        self.merge_key = None;
        let before = std::mem::replace(doc, after);
        self.undo.push((label, before));
        true
    }

    /// Like [`record`](Self::record), but a run of edits with the same `key` (typing in one field,
    /// stepping one number) right after each other makes one undo step: only the first is kept.
    pub fn record_merged(&mut self, label: impl Into<String>, key: &str, before: Document) {
        if self.merge_key.as_deref() == Some(key) && self.redo.is_empty() && !self.undo.is_empty() {
            // The current state changes in place: if it was the saved one, it is no longer.
            if self.saved == Some(self.undo.len()) {
                self.saved = None;
            }
            return;
        }
        self.record(label, before);
        self.merge_key = Some(key.to_owned());
    }

    /// Ends a run of merged edits: the next edit is its own undo step.
    pub fn break_merge(&mut self) {
        self.merge_key = None;
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|(l, _)| l.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|(l, _)| l.as_str())
    }

    /// Whether the document differs from the last saved (or loaded) state. Undoing or redoing back
    /// to that state makes it clean again.
    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.undo.len())
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_round_trip() {
        let mut doc = Document::default();
        let mut h = History::default();
        h.record("rename", doc.clone());
        doc.name = "B".into();
        assert!(h.undo(&mut doc));
        assert_eq!(doc.name, "");
        assert!(h.redo(&mut doc));
        assert_eq!(doc.name, "B");
        assert!(!h.redo(&mut doc));
    }

    #[test]
    fn merged_edits_make_one_step() {
        let mut doc = Document::default();
        let mut h = History::default();
        for name in ["a", "ab", "abc"] {
            h.record_merged("name", "doc.name", doc.clone());
            doc.name = name.into();
        }
        h.break_merge();
        h.record_merged("name", "doc.name", doc.clone());
        doc.name = "x".into();
        assert!(h.undo(&mut doc));
        assert_eq!(doc.name, "abc");
        assert!(h.undo(&mut doc));
        assert_eq!(doc.name, "");
        assert!(!h.undo(&mut doc));
    }

    #[test]
    fn dirty_follows_the_saved_state() {
        let mut h = History::default();
        let mut doc = Document::default();
        assert!(!h.is_dirty());
        let edit = |h: &mut History, doc: &mut Document, n: &str| {
            let before = doc.clone();
            doc.name = n.into();
            h.record("Name", before);
        };
        edit(&mut h, &mut doc, "a");
        assert!(h.is_dirty());
        h.mark_saved();
        assert!(!h.is_dirty());
        edit(&mut h, &mut doc, "b");
        assert!(h.is_dirty());
        h.undo(&mut doc);
        assert!(!h.is_dirty(), "undo back to the saved state");
        h.undo(&mut doc);
        assert!(h.is_dirty());
        h.redo(&mut doc);
        assert!(!h.is_dirty(), "redo back to the saved state");
        // A merged edit changes the saved state in place.
        let before = doc.clone();
        doc.name = "c".into();
        h.record_merged("Name", "k", before.clone());
        let before = doc.clone();
        doc.name = "cc".into();
        h.record_merged("Name", "k", before);
        h.undo(&mut doc);
        assert!(!h.is_dirty());
        // Branching off after undoing past the save loses it.
        h.undo(&mut doc);
        edit(&mut h, &mut doc, "d");
        assert!(h.is_dirty());
        h.undo(&mut doc);
        assert!(h.is_dirty());
    }
}
