//! Integration tests for local extraction against the generated fixtures.

use book_meta::extract::{extract, local_confidence};
use book_meta::model::Source;
use std::path::PathBuf;

/// Returns the path of a fixture file.
fn fx(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

/// good.epub yields full embedded metadata including calibre series.
#[test]
fn good_epub() {
    let e = extract(&fx("good.epub")).unwrap();
    let m = &e.meta;
    assert_eq!(m.title.as_deref(), Some("The Hound of the Baskervilles"));
    assert_eq!(m.authors, vec!["Arthur Conan Doyle"]);
    assert_eq!(m.series.as_deref(), Some("Sherlock Holmes"));
    assert_eq!(m.series_index, Some(5.0));
    assert_eq!(m.isbn13.as_deref(), Some("9780141034324"));
    assert_eq!(m.language.as_deref(), Some("en"));
    assert_eq!(m.provenance_of("title").unwrap().source, Source::Embedded);
    assert!(!e.text.is_empty());
    assert!(local_confidence(m) >= 0.85);
}

/// junk.epub drops the Unknown fields and finds the ISBN on the copyright page.
#[test]
fn junk_epub() {
    let e = extract(&fx("junk.epub")).unwrap();
    assert!(e.meta.title.is_none(), "{:?}", e.meta.title);
    assert!(e.meta.authors.is_empty());
    assert_eq!(e.meta.isbn13.as_deref(), Some("9780141034324"));
    assert_eq!(e.meta.provenance_of("isbn13").unwrap().source, Source::TextScan);
}

/// bare.epub has a filename-like title which is dropped, not refilled from the stem.
#[test]
fn bare_epub() {
    let e = extract(&fx("bare.epub")).unwrap();
    assert!(e.meta.title.is_none());
    assert!(e.text.contains("Baskervilles"));
    assert!(local_confidence(&e.meta) < 0.5);
}

/// good.pdf Info dict is read and text extracted.
#[test]
fn good_pdf() {
    let e = extract(&fx("good.pdf")).unwrap();
    assert_eq!(e.meta.title.as_deref(), Some("The Hound of the Baskervilles"));
    assert_eq!(e.meta.authors, vec!["Arthur Conan Doyle"]);
    assert!(e.text_len() > 100);
}

/// junk.pdf title and empty author are dropped.
#[test]
fn junk_pdf() {
    let e = extract(&fx("junk.pdf")).unwrap();
    assert!(e.meta.title.is_none());
    assert!(e.meta.authors.is_empty());
    assert!(e.text_len() > 100);
}

/// scanned.pdf reports (almost) no text so OCR can be triggered.
#[test]
fn scanned_pdf() {
    let e = extract(&fx("scanned.pdf")).unwrap();
    assert!(e.text_len() < 20);
}

/// Unsupported extensions are rejected with an error.
#[test]
fn unsupported() {
    assert!(extract(&fx("README.md")).is_err());
}
