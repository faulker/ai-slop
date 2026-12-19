//! OCR fallback tests against the scanned and good PDF fixtures.

use book_meta::extract::extract;
use book_meta::ocr::{apply_ocr, needs_ocr, ocr_pdf};
use book_meta::model::Source;
use std::path::PathBuf;

/// Path to a fixture file.
fn fx(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

/// True when both external binaries are on PATH.
fn have_ocr_tools() -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    ["pdftoppm", "tesseract"]
        .iter()
        .all(|b| std::env::split_paths(&path).any(|d| d.join(b).is_file()))
}

/// Scanned PDF needs OCR; a PDF with a text layer does not.
#[test]
fn needs_ocr_detection() {
    assert!(needs_ocr(&extract(&fx("scanned.pdf")).unwrap()));
    assert!(!needs_ocr(&extract(&fx("good.pdf")).unwrap()));
}

/// apply_ocr appends text, fills ISBN and a low-confidence title with Ocr provenance.
#[test]
fn apply_ocr_fills_fields() {
    let mut ex = extract(&fx("scanned.pdf")).unwrap();
    ex.meta.title = None;
    apply_ocr(&mut ex, "The Hound\nof the Baskervilles\nISBN 978-0-306-40615-7\n");
    assert_eq!(ex.meta.isbn13.as_deref(), Some("9780306406157"));
    assert_eq!(ex.meta.provenance_of("isbn13").unwrap().source, Source::Ocr);
    assert_eq!(ex.meta.title.as_deref(), Some("The Hound"));
    assert_eq!(ex.meta.provenance_of("title").unwrap().confidence, 0.3);
}

/// Full OCR of the scanned fixture finds the title text.
#[test]
fn ocr_scanned_fixture() {
    if !have_ocr_tools() {
        println!("skipping: tesseract not installed");
        return;
    }
    let text = ocr_pdf(&fx("scanned.pdf"), 1).unwrap();
    assert!(text.to_lowercase().contains("baskervilles"), "{text}");
}
