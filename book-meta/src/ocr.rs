//! OCR fallback: renders scanned PDF pages with pdftoppm and runs tesseract, with clear errors when binaries are missing.

use crate::extract::{self, heuristics, Extracted};
use crate::model::Source;
use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Hint appended to every missing-binary error.
const INSTALL_HINT: &str = "brew install poppler tesseract";
/// Minimum text chars per page below which a PDF is treated as scanned.
const MIN_CHARS_PER_PAGE: usize = 50;
/// Pages rendered and OCRed by default.
pub const DEFAULT_OCR_PAGES: usize = 5;
/// Confidence for a title guessed from OCR text.
const OCR_TITLE_CONF: f32 = 0.3;
/// Confidence for an ISBN found in OCR text (OCR can misread digits).
const OCR_ISBN_CONF: f32 = 0.7;

/// Returns true when the extracted text (of a PDF; callers check the type) has too little text to be useful (likely image-only).
pub fn needs_ocr(ex: &Extracted) -> bool {
    let pages = ex.page_count_hint.unwrap_or(1).max(1);
    ex.text_len() < MIN_CHARS_PER_PAGE * pages
}

/// Locates a binary: the env override if set (used verbatim), else a PATH search.
/// Errors with the brew install hint when it cannot be found.
fn find_binary(name: &str, env_var: &str) -> Result<PathBuf> {
    if let Ok(p) = std::env::var(env_var) {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Ok(p);
        }
        bail!("`{name}` not found at {env_var}={}; install with: {INSTALL_HINT}", p.display());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|c| c.is_file())
        .ok_or_else(|| anyhow!("`{name}` not found on PATH; install with: {INSTALL_HINT}"))
}

/// Runs a command, failing with its stderr on a non-zero exit.
fn run(cmd: &mut Command, what: &str) -> Result<std::process::Output> {
    let out = cmd.output().with_context(|| format!("failed to launch {what}"))?;
    if !out.status.success() {
        bail!("{what} failed ({}): {}", out.status, String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(out)
}

/// Renders the first `pages` pages of a PDF at 300 dpi and OCRs each with tesseract,
/// returning the concatenated text. Env overrides: BOOK_META_PDFTOPPM, BOOK_META_TESSERACT.
pub fn ocr_pdf(path: &Path, pages: usize) -> Result<String> {
    let pdftoppm = find_binary("pdftoppm", "BOOK_META_PDFTOPPM")?;
    let tesseract = find_binary("tesseract", "BOOK_META_TESSERACT")?;
    let dir = tempfile::tempdir().context("creating temp dir for OCR")?;
    let prefix = dir.path().join("page");
    run(
        Command::new(&pdftoppm)
            .args(["-r", "300", "-gray", "-png", "-f", "1", "-l"])
            .arg(pages.max(1).to_string())
            .arg(path)
            .arg(&prefix),
        "pdftoppm",
    )?;
    let mut images: Vec<PathBuf> = std::fs::read_dir(dir.path())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect();
    images.sort();
    if images.is_empty() {
        bail!("pdftoppm produced no images for {}", path.display());
    }
    let mut text = String::new();
    for img in &images {
        let out = run(Command::new(&tesseract).arg(img).arg("stdout"), "tesseract")?;
        text.push_str(&String::from_utf8_lossy(&out.stdout));
        text.push('\n');
    }
    Ok(text)
}

/// Merges OCR text into the extraction: appends it, fills a missing isbn13 and a
/// missing title (low confidence) with Source::Ocr provenance.
pub fn apply_ocr(ex: &mut Extracted, ocr_text: &str) {
    if !ex.text.is_empty() {
        ex.text.push('\n');
    }
    ex.text.push_str(ocr_text);
    if ex.meta.isbn13.is_none() {
        if let Some(isbn) = heuristics::find_isbns(ocr_text).into_iter().find(|i| i.len() == 13) {
            ex.meta.isbn13 = Some(isbn);
            ex.meta.set_provenance("isbn13", Source::Ocr, OCR_ISBN_CONF);
        }
    }
    if ex.meta.title.is_none() {
        if let Some(t) = heuristics::title_page_guess(ocr_text).into_iter().next() {
            ex.meta.title = Some(t);
            ex.meta.set_provenance("title", Source::Ocr, OCR_TITLE_CONF);
        }
    }
}

/// Extracts locally, then OCRs the first pages when the PDF looks scanned and `allow_ocr` is set.
pub fn extract_with_ocr(path: &Path, allow_ocr: bool) -> Result<Extracted> {
    let mut ex = extract::extract(path)?;
    let is_pdf = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if allow_ocr && is_pdf && needs_ocr(&ex) {
        let text = ocr_pdf(path, DEFAULT_OCR_PAGES)?;
        apply_ocr(&mut ex, &text);
    }
    Ok(ex)
}
