//! Missing-binary behavior of the OCR fallback. Own test binary because it mutates process env.

use book_meta::ocr::ocr_pdf;
use std::path::Path;

/// Pointing the override at a nonexistent path yields an error with the brew hint.
#[test]
fn missing_binary_has_brew_hint() {
    std::env::set_var("BOOK_META_PDFTOPPM", "/nonexistent/pdftoppm");
    let err = ocr_pdf(Path::new("tests/fixtures/scanned.pdf"), 1).unwrap_err();
    assert!(err.to_string().contains("brew install poppler tesseract"), "{err}");
}
