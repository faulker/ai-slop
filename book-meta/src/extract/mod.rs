//! Local extraction: reads embedded metadata and front-matter text from EPUB and PDF files.

pub mod epub;
pub mod heuristics;
pub mod pdf;

use crate::model::{BookMeta, Source};
use anyhow::{bail, Result};
use heuristics::{find_isbns, is_junk_author, is_junk_title, parse_filename};
use std::path::Path;

/// Confidence given to an ISBN found by scanning text.
const TEXT_ISBN_CONF: f32 = 0.85;
/// Confidence given to fields guessed from the filename.
const FILENAME_CONF: f32 = 0.4;

/// Result of local extraction for one book.
#[derive(Debug, Clone, Default)]
pub struct Extracted {
    /// Metadata with per-field provenance.
    pub meta: BookMeta,
    /// Plain text of the first spine documents or pages.
    pub text: String,
    /// Spine item count (EPUB) or page count (PDF), when known.
    pub page_count_hint: Option<usize>,
    /// PDF Keywords field, when present.
    pub keywords: Option<String>,
}

impl Extracted {
    /// Length of extracted text in chars; Step 3 treats a tiny value on a PDF as "needs OCR".
    pub fn text_len(&self) -> usize {
        self.text.trim().chars().count()
    }
}

/// Extracts a book locally: dispatches on extension, drops junk embedded fields,
/// fills isbn13 from a text scan, and fills remaining gaps from the filename.
pub fn extract(path: &Path) -> Result<Extracted> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mut ex = match ext.as_str() {
        "epub" => epub::extract_epub(path)?,
        "pdf" => pdf::extract_pdf(path)?,
        other => bail!("unsupported file type '.{other}' for {}", path.display()),
    };
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    merge_heuristics(&mut ex, stem);
    Ok(ex)
}

/// Applies junk filtering, text ISBN scan and filename fallback to embedded results.
fn merge_heuristics(ex: &mut Extracted, stem: &str) {
    let m = &mut ex.meta;
    if m.title.as_deref().is_some_and(|t| is_junk_title(t, Some(stem))) {
        m.title = None;
        m.provenance.remove("title");
    }
    m.authors.retain(|a| !is_junk_author(a));
    if m.authors.is_empty() {
        m.provenance.remove("authors");
    }

    if m.isbn13.is_none() {
        if let Some(isbn) = find_isbns(&ex.text).into_iter().next() {
            m.isbn13 = Some(isbn);
            m.set_provenance("isbn13", Source::TextScan, TEXT_ISBN_CONF);
        }
    }

    let parsed = parse_filename(stem);
    if m.title.is_none() {
        if let Some(t) = parsed.title.filter(|t| !is_junk_title(t, Some(stem))) {
            m.title = Some(t);
            m.set_provenance("title", Source::Filename, FILENAME_CONF);
        }
    }
    if m.authors.is_empty() && !parsed.authors.is_empty() {
        m.authors = parsed.authors;
        m.set_provenance("authors", Source::Filename, FILENAME_CONF);
    }
    if m.series.is_none() && parsed.series.is_some() {
        m.series = parsed.series;
        m.set_provenance("series", Source::Filename, FILENAME_CONF);
        if m.series_index.is_none() && parsed.series_index.is_some() {
            m.series_index = parsed.series_index;
            m.set_provenance("series_index", Source::Filename, FILENAME_CONF);
        }
    }
}

/// Overall local confidence in 0-1, used by later steps to decide whether to call OCR/AI/Hardcover.
/// Rules: a valid ISBN-13 gives 0.9; else non-junk title and author give 0.7 when both are
/// embedded or 0.5 when either came from the filename; title alone gives 0.3; otherwise 0.1.
pub fn local_confidence(meta: &BookMeta) -> f32 {
    if meta.isbn13.as_deref().is_some_and(heuristics::isbn13_valid) {
        return 0.9;
    }
    let has_title = meta.title.as_deref().is_some_and(|t| !is_junk_title(t, None));
    let has_author = meta.authors.iter().any(|a| !is_junk_author(a));
    let embedded = |f: &str| meta.provenance_of(f).is_some_and(|p| p.source == Source::Embedded);
    match (has_title, has_author) {
        (true, true) if embedded("title") && embedded("authors") => 0.7,
        (true, true) => 0.5,
        (true, false) => 0.3,
        _ => 0.1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Confidence tiers follow the documented rules.
    #[test]
    fn confidence_tiers() {
        let mut m = BookMeta::default();
        assert_eq!(local_confidence(&m), 0.1);
        m.title = Some("The Hound".into());
        assert_eq!(local_confidence(&m), 0.3);
        m.authors = vec!["Doyle".into()];
        assert_eq!(local_confidence(&m), 0.5);
        m.set_provenance("title", Source::Embedded, 0.8);
        m.set_provenance("authors", Source::Embedded, 0.8);
        assert_eq!(local_confidence(&m), 0.7);
        m.isbn13 = Some("9780141034324".into());
        assert_eq!(local_confidence(&m), 0.9);
    }
}
