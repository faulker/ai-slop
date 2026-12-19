//! `book-meta scan`: walks a folder of EPUB/PDF files, identifies each book (local extraction,
//! optional AI fallback, Hardcover lookup), applies confident matches and queues the rest for review.

use crate::ai::{maybe_identify, AiClient};
use crate::extract::Extracted;
use crate::google_books::GoogleBooksClient;
use crate::hardcover::HardcoverClient;
use crate::matcher::{lookup_all, to_meta, Scored};
use crate::model::{BookMeta, Provider};
use crate::ocr::extract_with_ocr;
use crate::review_queue::{ReviewCandidate, ReviewItem, ReviewQueue, QUEUE_FILE};
use crate::writer::{apply, WriteOptions};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Maximum candidates stored per review item.
const MAX_CANDIDATES: usize = 5;

/// Hint printed once when OCR is unavailable.
const OCR_HINT: &str = "OCR unavailable, continuing without it. Install the tools with: brew install poppler tesseract";

/// Builds the AI client on demand (only called when the AI fallback is actually needed).
pub type AiFactory = Box<dyn Fn() -> Result<AiClient>>;

/// External services a scan depends on, injected so tests can use mock transports.
pub struct Deps {
    /// Hardcover client, built once for the whole run (absent without `HARDCOVER_API_TOKEN`).
    pub hardcover: Option<HardcoverClient>,
    /// Google Books client: fallback when Hardcover is missing or unsure, and gap filler.
    pub google: Option<GoogleBooksClient>,
    /// Factory for the Claude client.
    pub ai_factory: AiFactory,
}

impl Deps {
    /// Builds real dependencies from the environment. A missing `HARDCOVER_API_TOKEN` prints one
    /// warning (with setup steps) and the run continues with Google Books only; it fails only when no
    /// provider can be built. The Claude key is only needed (and checked) when the AI fallback runs.
    pub fn from_env(model: Option<String>) -> Result<Self> {
        let hardcover = match HardcoverClient::from_env() {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("warning: {e:#}\nContinuing with Google Books only (no series information).");
                None
            }
        };
        let google = GoogleBooksClient::from_env().map_err(|e| eprintln!("warning: Google Books unavailable: {e:#}")).ok();
        if hardcover.is_none() && google.is_none() {
            return Err(anyhow!("no metadata provider available: set HARDCOVER_API_TOKEN or fix the Google Books client"));
        }
        Ok(Self { hardcover, google, ai_factory: Box::new(move || AiClient::from_env(model.as_deref())) })
    }
}

/// Options controlling a scan.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// Minimum confidence to auto-apply.
    pub threshold: f32,
    /// Write no book files.
    pub dry_run: bool,
    /// Never call the Claude API.
    pub no_ai: bool,
    /// Copy fixed files here instead of editing in place.
    pub out_dir: Option<PathBuf>,
    /// Where originals are backed up before in-place edits.
    pub backup_dir: Option<PathBuf>,
}

impl Default for ScanOptions {
    /// Defaults matching the CLI: threshold 0.85, in place, AI allowed.
    fn default() -> Self {
        Self { threshold: 0.85, dry_run: false, no_ai: false, out_dir: None, backup_dir: None }
    }
}

/// Outcome of one book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    /// Metadata written (to the file or to its copy in the out dir).
    Applied,
    /// Dry run: confident match that would have been written.
    WouldApply,
    /// Below threshold or no match; queued for review.
    NeedsReview,
    /// Processing failed; see the entry's `error`.
    Error,
}

impl Status {
    /// Short label for the summary table.
    fn label(self) -> &'static str {
        match self {
            Status::Applied => "applied",
            Status::WouldApply => "would-apply",
            Status::NeedsReview => "review",
            Status::Error => "error",
        }
    }
}

/// Result for one book.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookResult {
    /// Source file.
    pub path: PathBuf,
    /// What happened.
    pub status: Status,
    /// Confidence of the top match, when there was one.
    pub confidence: Option<f32>,
    /// Provider of the top match, when there was one.
    #[serde(default)]
    pub provider: Option<Provider>,
    /// Proposed metadata (top match merged with local fields).
    pub proposed: Option<BookMeta>,
    /// File that was written (applied runs only).
    pub written: Option<PathBuf>,
    /// Non-fatal problems (OCR or AI unavailable).
    pub warnings: Vec<String>,
    /// Failure message when `status` is `Error`.
    pub error: Option<String>,
}

/// Counts per status.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    /// Books scanned.
    pub books: usize,
    /// Metadata written.
    pub applied: usize,
    /// Would be written (dry run).
    pub would_apply: usize,
    /// Queued for review.
    pub needs_review: usize,
    /// Failed.
    pub errors: usize,
}

/// Full scan result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    /// Whether this was a dry run.
    pub dry_run: bool,
    /// Threshold used.
    pub threshold: f32,
    /// Per-book results in path order.
    pub books: Vec<BookResult>,
    /// Counts.
    pub totals: Totals,
    /// Where the review queue was written.
    pub queue_path: PathBuf,
}

/// Scans `dir` recursively and returns the report. Writes the review queue (also in dry run, since it
/// changes no book files). Per-book failures are recorded; only setup problems return `Err`.
pub fn scan(dir: &Path, opts: &ScanOptions, deps: &Deps) -> Result<ScanReport> {
    if !dir.is_dir() {
        return Err(anyhow!("{} is not a directory", dir.display()));
    }
    let dir = dir.canonicalize().with_context(|| format!("resolving {}", dir.display()))?;
    let skip = opts.out_dir.as_ref().map(|o| resolve(o));
    let mut files = Vec::new();
    collect_books(&dir, skip.as_deref(), &mut files)?;
    files.sort();

    let write_opts = WriteOptions { dry_run: opts.dry_run, backup_dir: opts.backup_dir.clone(), out_dir: opts.out_dir.clone() };
    let mut hint_shown = false;
    let mut books = Vec::new();
    let mut queue = Vec::new();
    for path in files {
        let mut warnings = Vec::new();
        let result = match process(&path, opts, deps, &write_opts, &mut warnings, &mut hint_shown) {
            Ok((mut r, item)) => {
                queue.extend(item);
                r.warnings = warnings;
                r
            }
            Err(e) => BookResult {
                path: path.clone(),
                status: Status::Error,
                confidence: None,
                provider: None,
                proposed: None,
                written: None,
                warnings,
                error: Some(format!("{e:#}")),
            },
        };
        books.push(result);
    }

    let totals = count(&books);
    let queue_dir = opts.out_dir.clone().unwrap_or_else(|| dir.clone());
    std::fs::create_dir_all(&queue_dir).with_context(|| format!("creating {}", queue_dir.display()))?;
    let queue_path = queue_dir.join(QUEUE_FILE);
    ReviewQueue::new(queue).save(&queue_path)?;
    Ok(ScanReport { dry_run: opts.dry_run, threshold: opts.threshold, books, totals, queue_path })
}

/// Makes a path absolute and resolves symlinks when it exists.
fn resolve(p: &Path) -> PathBuf {
    p.canonicalize().or_else(|_| std::path::absolute(p)).unwrap_or_else(|_| p.to_path_buf())
}

/// Recursively collects .epub/.pdf files, skipping hidden entries and the `skip` directory.
pub fn collect_books(dir: &Path, skip: Option<&Path>, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let ft = entry.file_type()?;
        if ft.is_dir() {
            if skip.is_some_and(|s| path == s) {
                continue;
            }
            collect_books(&path, skip, out)?;
        } else if ft.is_file() {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            if ext == "epub" || ext == "pdf" {
                out.push(path);
            }
        }
    }
    Ok(())
}

/// Extracts with OCR when possible; if OCR fails, records a warning and retries without it.
fn extract_book(path: &Path, warnings: &mut Vec<String>, hint_shown: &mut bool) -> Result<Extracted> {
    match extract_with_ocr(path, true) {
        Ok(ex) => Ok(ex),
        Err(ocr_err) => {
            let ex = extract_with_ocr(path, false)?;
            warnings.push(format!("OCR failed: {ocr_err:#}"));
            if !*hint_shown {
                eprintln!("{OCR_HINT}");
                *hint_shown = true;
            }
            Ok(ex)
        }
    }
}

/// Identifies and (when confident) writes one book. Returns its result plus a queue item when it
/// needs review.
fn process(
    path: &Path,
    opts: &ScanOptions,
    deps: &Deps,
    write_opts: &WriteOptions,
    warnings: &mut Vec<String>,
    hint_shown: &mut bool,
) -> Result<(BookResult, Option<ReviewItem>)> {
    let mut ex = extract_book(path, warnings, hint_shown)?;
    if let Err(e) = maybe_identify(&mut ex, opts.threshold, opts.no_ai, || (deps.ai_factory)()) {
        warnings.push(format!("AI identification skipped: {e:#}"));
    }
    let found = lookup_all(deps.hardcover.as_ref(), deps.google.as_ref(), &ex.meta, opts.threshold)?;
    warnings.extend(found.warnings);
    let ranked = found.ranked;
    let mut result = BookResult {
        path: path.to_path_buf(),
        status: Status::NeedsReview,
        confidence: None,
        provider: None,
        proposed: None,
        written: None,
        warnings: Vec::new(),
        error: None,
    };
    let Some(top) = ranked.first() else {
        let item = ReviewItem { path: path.to_path_buf(), current: ex.meta, candidates: Vec::new() };
        return Ok((result, Some(item)));
    };
    let proposed = propose(top, &ex.meta);
    result.confidence = Some(top.confidence);
    result.provider = Some(top.candidate.provider);
    result.proposed = Some(proposed.clone());

    if top.confidence >= opts.threshold {
        let outcome = apply(path, &proposed, write_opts)?;
        result.written = outcome.written;
        result.status = if opts.dry_run { Status::WouldApply } else { Status::Applied };
        return Ok((result, None));
    }
    let candidates = ranked
        .iter()
        .take(MAX_CANDIDATES)
        .map(|s| ReviewCandidate { meta: propose(s, &ex.meta), confidence: s.confidence, reasons: s.reasons.clone() })
        .collect();
    Ok((result, Some(ReviewItem { path: path.to_path_buf(), current: ex.meta, candidates })))
}

/// Builds the proposed metadata: the provider match, with local values kept where Hardcover has none.
pub fn propose(scored: &Scored, local: &BookMeta) -> BookMeta {
    fill_from_local(to_meta(scored), local)
}

/// Fills fields `m` lacks from `local` (with their provenance); used for proposals and TUI drafts.
pub fn fill_from_local(mut m: BookMeta, local: &BookMeta) -> BookMeta {
    macro_rules! keep {
        ($($f:ident),*) => {$(
            if m.$f.is_none() && local.$f.is_some() {
                m.$f = local.$f.clone();
                if let Some(p) = local.provenance_of(stringify!($f)) {
                    m.provenance.insert(stringify!($f).to_string(), *p);
                }
            }
        )*};
    }
    keep!(title, series, series_index, publisher, date, description, isbn10, isbn13, language);
    if m.authors.is_empty() && !local.authors.is_empty() {
        m.authors = local.authors.clone();
        if let Some(p) = local.provenance_of("authors") {
            m.provenance.insert("authors".to_string(), *p);
        }
    }
    m
}

/// Tallies statuses.
fn count(books: &[BookResult]) -> Totals {
    let mut t = Totals { books: books.len(), ..Default::default() };
    for b in books {
        match b.status {
            Status::Applied => t.applied += 1,
            Status::WouldApply => t.would_apply += 1,
            Status::NeedsReview => t.needs_review += 1,
            Status::Error => t.errors += 1,
        }
    }
    t
}

/// Renders the human-readable summary table and totals.
pub fn render_summary(report: &ScanReport) -> String {
    let mut s = String::new();
    for b in &report.books {
        let conf = b.confidence.map_or("-".to_string(), |c| format!("{c:.2}"));
        let (title, author, series) = match &b.proposed {
            Some(m) => (
                m.title.clone().unwrap_or_else(|| "-".into()),
                if m.authors.is_empty() { "-".into() } else { m.authors.join(", ") },
                match (&m.series, m.series_index) {
                    (Some(n), Some(i)) => format!("{n} #{i}"),
                    (Some(n), None) => n.clone(),
                    _ => "-".into(),
                },
            ),
            None => ("-".into(), "-".into(), "-".into()),
        };
        let file = b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let tag = b.provider.map_or(String::new(), |p| format!("[{}]", p.tag()));
        s.push_str(&format!("{file:<24} {:<11} {conf:>5} {:<4} {title} / {author} / {series}\n", b.status.label(), tag));
        for w in &b.warnings {
            s.push_str(&format!("    warning: {w}\n"));
        }
        if let Some(e) = &b.error {
            s.push_str(&format!("    error: {e}\n"));
        }
    }
    let t = &report.totals;
    s.push_str(&format!(
        "\n{} books: {} applied, {} would apply, {} need review, {} errors\n",
        t.books, t.applied, t.would_apply, t.needs_review, t.errors
    ));
    let note = if report.dry_run { " (written even in dry run; no book files were changed)" } else { "" };
    s.push_str(&format!("Review queue: {}{note}\n", report.queue_path.display()));
    s
}
