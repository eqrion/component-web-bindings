use std::collections::{BTreeMap, HashSet};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// The input is malformed.
    Error,
    /// An item was dropped from the output.
    Dropped,
    /// An item was emitted, but it may misbehave.
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Diagnostic {
    pub severity: Severity,
    /// A short stable key for grouping, e.g. `unsupported-type`.
    pub kind: &'static str,
    /// The WebIDL item, e.g. `Element.querySelector`.
    pub item: String,
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Dropped => "dropped",
            Severity::Warning => "warning",
        };
        write!(
            f,
            "{severity}[{}] {}: {}",
            self.kind, self.item, self.message
        )
    }
}

/// Diagnostics in the order they were reported, without duplicates.
#[derive(Debug, Default)]
pub struct Diagnostics {
    list: Vec<Diagnostic>,
    seen: HashSet<Diagnostic>,
}

impl Diagnostics {
    pub fn push(
        &mut self,
        severity: Severity,
        kind: &'static str,
        item: impl Into<String>,
        message: impl Into<String>,
    ) {
        let d = Diagnostic {
            severity,
            kind,
            item: item.into(),
            message: message.into(),
        };
        if self.seen.insert(d.clone()) {
            self.list.push(d);
        }
    }

    pub fn error(
        &mut self,
        kind: &'static str,
        item: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.push(Severity::Error, kind, item, message);
    }

    pub fn dropped(
        &mut self,
        kind: &'static str,
        item: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.push(Severity::Dropped, kind, item, message);
    }

    pub fn warning(
        &mut self,
        kind: &'static str,
        item: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.push(Severity::Warning, kind, item, message);
    }

    pub fn iter(&self) -> impl Iterator<Item = &Diagnostic> {
        self.list.iter()
    }

    pub fn has_errors(&self) -> bool {
        self.list.iter().any(|d| d.severity == Severity::Error)
    }

    /// Counts per `(severity, kind)`, for tuning.
    pub fn summary(&self) -> BTreeMap<(Severity, &'static str), usize> {
        let mut counts = BTreeMap::new();
        for d in &self.list {
            *counts.entry((d.severity, d.kind)).or_default() += 1;
        }
        counts
    }
}
