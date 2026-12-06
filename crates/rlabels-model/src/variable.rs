//! Document variables: the values behind `{{name}}` placeholders. They are defined from the
//! elements that use them and shared by every element that writes the same name. Their values are
//! computed per printed label by `rlabels-merge`.

use serde::{Deserialize, Serialize};

/// A named variable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    /// The placeholder name: `{{name}}`.
    pub name: String,
    pub kind: VariableKind,
}

/// What a variable produces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum VariableKind {
    /// A column of the data table, per printed row.
    Data {
        /// The mapped column; `None` uses the column whose header equals the variable's name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        column: Option<String>,
        /// Shown and printed while no data table is loaded; empty shows `{{name}}`.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        sample: String,
    },
    /// The date or time at print, in strftime format (`%Y-%m-%d`), moved by `offset_days`.
    DateTime {
        format: String,
        #[serde(default, skip_serializing_if = "is_zero")]
        offset_days: i64,
    },
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

impl Variable {
    /// A data variable mapped to the column of the same name.
    pub fn data(name: impl Into<String>) -> Self {
        Variable { name: name.into(), kind: VariableKind::Data { column: None, sample: String::new() } }
    }

    /// A date variable in ISO format (`2026-12-06`).
    pub fn date(name: impl Into<String>) -> Self {
        Variable { name: name.into(), kind: VariableKind::DateTime { format: "%Y-%m-%d".into(), offset_days: 0 } }
    }

    /// The data column a data variable reads: its mapping, else its own name.
    pub fn column(&self) -> Option<&str> {
        match &self.kind {
            VariableKind::Data { column, .. } => Some(column.as_deref().unwrap_or(&self.name)),
            VariableKind::DateTime { .. } => None,
        }
    }
}

/// Whether `name` can be a placeholder name: not empty, no braces, no line breaks.
pub fn valid_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n.len() == name.len() && !name.contains(['{', '}', '\n', '\r'])
}
