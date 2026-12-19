//! Shared metadata model: `BookMeta` plus per-field provenance (source and confidence).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Where a metadata value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Read from the file's own metadata (OPF, PDF Info/XMP).
    Embedded,
    /// Parsed from the filename.
    Filename,
    /// Found by scanning extracted text (title page, copyright page).
    TextScan,
    /// Found in OCR output of a scanned file.
    Ocr,
    /// Returned by the Claude fallback.
    Ai,
    /// Taken from a Hardcover match.
    Hardcover,
    /// Taken from a Google Books match.
    GoogleBooks,
    /// Entered or chosen by the user in the review TUI.
    User,
}

/// Which metadata provider produced a lookup candidate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    /// Hardcover (the primary provider; the only one with series data).
    #[default]
    Hardcover,
    /// Google Books (fallback and gap filler).
    GoogleBooks,
}

impl Provider {
    /// Short tag for summaries: `hc` or `gb`.
    pub fn tag(self) -> &'static str {
        match self {
            Provider::Hardcover => "hc",
            Provider::GoogleBooks => "gb",
        }
    }

    /// The provenance source matching this provider.
    pub fn source(self) -> Source {
        match self {
            Provider::Hardcover => Source::Hardcover,
            Provider::GoogleBooks => Source::GoogleBooks,
        }
    }
}

/// Provenance of one field: which source produced it and how sure we are (0-1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    /// Origin of the value.
    pub source: Source,
    /// Confidence in the value, 0.0 to 1.0.
    pub confidence: f32,
}

/// Book metadata. Field provenance lives in a parallel map keyed by field name
/// (e.g. "title", "authors") to keep the value types plain.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BookMeta {
    /// Book title.
    pub title: Option<String>,
    /// Author names, in order; empty when unknown.
    pub authors: Vec<String>,
    /// Series name.
    pub series: Option<String>,
    /// Position within the series (may be fractional, e.g. 2.5).
    pub series_index: Option<f64>,
    /// Publisher name.
    pub publisher: Option<String>,
    /// Publication date as written (ISO-ish string).
    pub date: Option<String>,
    /// Description or synopsis.
    pub description: Option<String>,
    /// ISBN-10 (digits only, may end in X).
    pub isbn10: Option<String>,
    /// ISBN-13 (digits only).
    pub isbn13: Option<String>,
    /// Language code such as "en".
    pub language: Option<String>,
    /// Per-field provenance keyed by field name.
    #[serde(default)]
    pub provenance: BTreeMap<String, Provenance>,
}

impl BookMeta {
    /// Records the provenance for a field, replacing any previous entry.
    pub fn set_provenance(&mut self, field: &str, source: Source, confidence: f32) {
        self.provenance
            .insert(field.to_string(), Provenance { source, confidence });
    }

    /// Returns the provenance recorded for a field, if any.
    pub fn provenance_of(&self, field: &str) -> Option<&Provenance> {
        self.provenance.get(field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fully populated BookMeta survives a JSON round trip.
    #[test]
    fn serde_round_trip() {
        let mut m = BookMeta {
            title: Some("The Hound of the Baskervilles".into()),
            authors: vec!["Arthur Conan Doyle".into()],
            series: Some("Sherlock Holmes".into()),
            series_index: Some(5.0),
            isbn13: Some("9780141034324".into()),
            language: Some("en".into()),
            ..Default::default()
        };
        m.set_provenance("title", Source::Embedded, 0.9);
        m.set_provenance("series", Source::Hardcover, 0.95);
        let json = serde_json::to_string(&m).unwrap();
        let back: BookMeta = serde_json::from_str(&json).unwrap();
        assert_eq!(m, back);
        assert_eq!(back.provenance_of("series").unwrap().source, Source::Hardcover);
    }

    /// Missing provenance in JSON defaults to empty.
    #[test]
    fn provenance_defaults_when_absent() {
        let m: BookMeta = serde_json::from_str(r#"{"authors":["A"]}"#).unwrap();
        assert!(m.provenance.is_empty());
        assert_eq!(m.authors, vec!["A"]);
    }
}
