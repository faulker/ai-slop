//! Scan flow tests over recorded Hardcover fixtures and a routing mock transport (no network).

use anyhow::Result;
use assert_cmd::Command;
use book_meta::extract::extract;
use book_meta::google_books::GoogleBooksClient;
use book_meta::hardcover::HardcoverClient;
use book_meta::http::Transport;
use book_meta::model::BookMeta;
use book_meta::review_queue::{ReviewQueue, QUEUE_FILE};
use book_meta::scan::{render_summary, scan, Deps, ScanOptions, Status};
use book_meta::writer::{apply, WriteOptions};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Mock Hardcover that routes by query kind and search text, replying with recorded fixtures.
struct Router {
    last_search: RefCell<&'static str>,
}

/// Loads a fixture from `tests/fixtures/hardcover/`.
fn hc_fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hardcover").join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

impl Transport for Router {
    /// Picks the fixture for ISBN lookups (Hound only), searches (by keyword) and book details.
    fn post_json(&self, _url: &str, _headers: &[(&str, &str)], body: &Value) -> Result<Value> {
        let query = body["query"].as_str().unwrap_or("");
        if query.contains("editions(") {
            let isbn = body["variables"]["isbn"].as_str().unwrap_or("");
            return Ok(hc_fixture(if isbn == "9780141034324" { "editions_isbn_hound.json" } else { "editions_empty.json" }));
        }
        if query.contains("search(") {
            let q = body["variables"]["q"].as_str().unwrap_or("").to_lowercase();
            let (kind, file) = if q.contains("hound") || q.contains("baskerville") {
                ("hound", "search_hound.json")
            } else if q.contains("dune") {
                ("dune", "search_dune.json")
            } else {
                ("none", "")
            };
            *self.last_search.borrow_mut() = kind;
            return Ok(if file.is_empty() { json!({"data": {"search": {"ids": []}}}) } else { hc_fixture(file) });
        }
        let file = if *self.last_search.borrow() == "dune" { "books_dune.json" } else { "books_hound.json" };
        Ok(hc_fixture(file))
    }

    /// Unused here.
    fn get_json(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<Value> {
        anyhow::bail!("mock: GET not supported")
    }
}

/// Deps with the routing mock and an AI factory that must never be needed.
fn deps() -> Deps {
    let router = Router { last_search: RefCell::new("none") };
    Deps {
        hardcover: Some(HardcoverClient::new("test-token".into(), Box::new(router), None, Duration::ZERO)),
        google: None,
        ai_factory: Box::new(|| anyhow::bail!("AI disabled in tests")),
    }
}

/// Options for tests: no AI, defaults otherwise.
fn opts() -> ScanOptions {
    ScanOptions { no_ai: true, ..Default::default() }
}

/// Tempdir with good.epub, junk.epub, junk.pdf, ambiguous.epub (title only, ambiguous), a hidden
/// backup dir holding another book, and a nested copy of good.pdf.
fn library() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for n in ["good.epub", "junk.epub", "junk.pdf"] {
        std::fs::copy(fx.join(n), dir.path().join(n)).unwrap();
    }
    let dune = dir.path().join("ambiguous.epub");
    std::fs::copy(fx.join("bare.epub"), &dune).unwrap();
    let meta = BookMeta { title: Some("Dune".into()), ..Default::default() };
    apply(&dune, &meta, &WriteOptions { backup_dir: Some(dir.path().join(".book-meta-backup")), ..Default::default() }).unwrap();
    std::fs::copy(fx.join("good.epub"), dir.path().join(".book-meta-backup/old.epub")).unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    std::fs::copy(fx.join("good.pdf"), dir.path().join("sub/GOOD.PDF")).unwrap();
    dir
}

/// Reads every book file under `dir` (non-recursive into hidden dirs) as (name, bytes).
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut v = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x != "json") {
                v.push((p.clone(), std::fs::read(&p).unwrap()));
            }
        }
    }
    v.sort();
    v
}

/// Finds a result by file name.
fn status_of(r: &book_meta::scan::ScanReport, name: &str) -> Status {
    r.books.iter().find(|b| b.path.file_name().unwrap() == name).unwrap_or_else(|| panic!("{name} missing")).status
}

/// Dry run: confident books WouldApply, the title-only book is queued, nothing on disk changes,
/// hidden dirs are skipped, extension matching is case-insensitive, and the queue round-trips.
#[test]
fn dry_run_reports_and_queues_without_touching_files() {
    let dir = library();
    let before = snapshot(dir.path());
    let report = scan(dir.path(), &ScanOptions { dry_run: true, ..opts() }, &deps()).unwrap();
    assert_eq!(snapshot(dir.path()), before, "dry run must not change book files");

    assert_eq!(report.books.len(), 5, "{:?}", report.books.iter().map(|b| &b.path).collect::<Vec<_>>());
    assert!(report.books.iter().all(|b| !b.path.to_string_lossy().contains(".book-meta-backup")));
    assert_eq!(status_of(&report, "good.epub"), Status::WouldApply);
    assert_eq!(status_of(&report, "junk.epub"), Status::WouldApply);
    assert_eq!(status_of(&report, "GOOD.PDF"), Status::WouldApply);
    assert_eq!(status_of(&report, "ambiguous.epub"), Status::NeedsReview);
    assert_eq!(report.totals.errors, 0, "{:?}", report.books);

    let q = ReviewQueue::load(&dir.path().join(QUEUE_FILE)).unwrap();
    assert_eq!(report.queue_path, dir.path().canonicalize().unwrap().join(QUEUE_FILE));
    assert!(q.items.iter().any(|i| i.path.ends_with("ambiguous.epub") && !i.candidates.is_empty() && i.candidates.len() <= 5));
    assert_eq!(q.items.len(), 1);

    let text = render_summary(&report);
    println!("{text}");
    assert!(text.contains("would-apply") && text.contains("review") && text.contains("dry run"));
    let json = serde_json::to_string(&report).unwrap();
    assert!(json.contains("WouldApply"));
}

/// Non-dry run with out_dir: sources untouched, confident books copied with corrected metadata,
/// low-confidence ones not copied, queue written into the out dir.
#[test]
fn out_dir_leaves_sources_untouched() {
    let dir = library();
    let out = tempfile::tempdir().unwrap();
    let out_dir = out.path().join("import");
    let before = snapshot(dir.path());
    let report = scan(dir.path(), &ScanOptions { out_dir: Some(out_dir.clone()), ..opts() }, &deps()).unwrap();
    assert_eq!(snapshot(dir.path()), before, "sources must stay byte-identical");
    assert_eq!(status_of(&report, "junk.epub"), Status::Applied);

    let fixed = extract(&out_dir.join("junk.epub")).unwrap().meta;
    assert_eq!(fixed.title.as_deref(), Some("The Hound of the Baskervilles"));
    assert_eq!(fixed.series.as_deref(), Some("Sherlock Holmes"));
    assert_eq!(fixed.series_index, Some(5.0));
    assert!(!out_dir.join("ambiguous.epub").exists(), "below-threshold files are not copied");
    assert!(out_dir.join(QUEUE_FILE).exists());
    assert!(!dir.path().join(QUEUE_FILE).exists());
}

/// In-place run backs up originals and rewrites metadata; a rerun with the out dir inside the
/// scanned folder skips that folder.
#[test]
fn in_place_backs_up_and_out_dir_inside_is_skipped() {
    let dir = library();
    let report = scan(dir.path(), &opts(), &deps()).unwrap();
    assert_eq!(status_of(&report, "junk.epub"), Status::Applied);
    let m = extract(&dir.path().join("junk.epub")).unwrap().meta;
    assert_eq!(m.series_index, Some(5.0));
    assert!(std::fs::read_dir(dir.path().join(".book-meta-backup")).unwrap().count() >= 3);

    let inner = dir.path().join("fixed");
    let first = scan(dir.path(), &ScanOptions { out_dir: Some(inner.clone()), ..opts() }, &deps()).unwrap();
    assert!(first.totals.applied > 0);
    let second = scan(dir.path(), &ScanOptions { out_dir: Some(inner), ..opts() }, &deps()).unwrap();
    assert!(second.books.iter().all(|b| !b.path.to_string_lossy().contains("/fixed/")));
}

/// A bad directory is a fatal error; a file with no search hits is queued with no candidates.
#[test]
fn bad_dir_errors_and_no_match_is_queued() {
    assert!(scan(Path::new("/nonexistent/book-meta-dir"), &opts(), &deps()).is_err());
    let dir = tempfile::tempdir().unwrap();
    let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let p = dir.path().join("mystery.epub");
    std::fs::copy(fx.join("bare.epub"), &p).unwrap();
    apply(&p, &BookMeta { title: Some("Zzyzx Qwerty".into()), ..Default::default() }, &WriteOptions::default()).unwrap();
    let report = scan(dir.path(), &opts(), &deps()).unwrap();
    assert_eq!(status_of(&report, "mystery.epub"), Status::NeedsReview);
    let q = ReviewQueue::load(&report.queue_path).unwrap();
    assert!(q.items[0].candidates.is_empty());
}

/// Without HARDCOVER_API_TOKEN the CLI warns once with setup instructions and still runs (an empty
/// folder means no lookups happen, so no network is touched).
#[test]
fn cli_runs_without_hardcover_token() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::cargo_bin("book-meta")
        .unwrap()
        .args(["scan", dir.path().to_str().unwrap(), "--no-ai"])
        .env_remove("HARDCOVER_API_TOKEN")
        .assert()
        .success();
    let stderr = String::from_utf8_lossy(&out.get_output().stderr).to_string();
    assert!(stderr.contains("HARDCOVER_API_TOKEN is not set") && stderr.contains("hardcover.app"), "{stderr}");
    assert_eq!(stderr.matches("HARDCOVER_API_TOKEN is not set").count(), 1, "warn once: {stderr}");
    assert!(stderr.contains("Google Books only"), "{stderr}");
}

/// Google Books mock returning fixtures by query kind: ISBN queries get the Hound, searches for the
/// Hound or the orchard book get their fixtures, anything else is empty.
struct GbRouter;

impl Transport for GbRouter {
    /// Unused here.
    fn post_json(&self, _url: &str, _headers: &[(&str, &str)], _body: &Value) -> Result<Value> {
        anyhow::bail!("mock: POST not supported")
    }

    /// Routes by query text to recorded Google Books fixtures.
    fn get_json(&self, url: &str, _headers: &[(&str, &str)]) -> Result<Value> {
        let name = if url.contains("q=isbn:9780141034324") {
            "isbn_hound.json"
        } else if url.contains("Hound") {
            "search_hound.json"
        } else if url.contains("Orchard") {
            "search_orchard.json"
        } else {
            "empty.json"
        };
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/google_books").join(name);
        Ok(serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap())
    }
}

/// Scan with Hardcover unavailable (None) still runs on Google Books alone, tags the provider,
/// and never produces series data.
#[test]
fn scan_without_hardcover_uses_google() {
    let dir = library();
    let deps = Deps {
        hardcover: None,
        google: Some(GoogleBooksClient::new(None, Box::new(GbRouter), None, Duration::ZERO)),
        ai_factory: Box::new(|| anyhow::bail!("AI disabled in tests")),
    };
    let report = scan(dir.path(), &ScanOptions { dry_run: true, ..opts() }, &deps).unwrap();
    assert_eq!(report.totals.errors, 0, "{:?}", report.books);
    assert_eq!(status_of(&report, "junk.epub"), Status::WouldApply);
    let junk = report.books.iter().find(|b| b.path.ends_with("junk.epub")).unwrap();
    assert_eq!(junk.provider, Some(book_meta::model::Provider::GoogleBooks));
    let proposed = junk.proposed.as_ref().unwrap();
    assert_eq!(proposed.publisher.as_deref(), Some("Penguin Classics"));
    let local_series = extract(&dir.path().join("junk.epub")).unwrap().meta.series;
    assert_eq!(proposed.series, local_series, "series never comes from Google");
    let text = render_summary(&report);
    assert!(text.contains("[gb]"), "{text}");
}
