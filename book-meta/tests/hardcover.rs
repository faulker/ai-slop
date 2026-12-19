//! Hardcover client + matcher integration tests over recorded fixtures (no network).

use anyhow::Result;
use book_meta::hardcover::{HardcoverClient, API_URL};
use book_meta::http::Transport;
use book_meta::matcher::{lookup, rank, to_meta, Scored};
use book_meta::model::{BookMeta, Source};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// Shared log of request bodies, one per transport call.
type CallLog = Rc<RefCell<Vec<(String, Vec<(String, String)>, Value)>>>;

/// Mock transport replying with queued fixtures in order and recording each request.
struct Mock {
    calls: CallLog,
    replies: RefCell<VecDeque<Value>>,
}

impl Transport for Mock {
    /// Records the call and pops the next canned reply (errors when the queue is empty).
    fn post_json(&self, url: &str, headers: &[(&str, &str)], body: &Value) -> Result<Value> {
        let h = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        self.calls.borrow_mut().push((url.to_string(), h, body.clone()));
        self.replies.borrow_mut().pop_front().ok_or_else(|| anyhow::anyhow!("mock: no reply queued"))
    }

    /// Unused here.
    fn get_json(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<Value> {
        anyhow::bail!("mock: GET not supported")
    }
}

/// Loads a fixture from `tests/fixtures/hardcover/`.
fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hardcover").join(name);
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

/// Builds a client over a mock replying with the named fixtures; no cache, no rate-limit delay.
fn client(fixtures: &[&str], cache: Option<PathBuf>) -> (HardcoverClient, CallLog) {
    let calls: CallLog = Rc::new(RefCell::new(Vec::new()));
    let mock = Mock { calls: calls.clone(), replies: RefCell::new(fixtures.iter().map(|f| fixture(f)).collect()) };
    (HardcoverClient::new("test-token".into(), Box::new(mock), cache, Duration::ZERO), calls)
}

/// Local metadata with a title and authors.
fn local(title: &str, authors: &[&str]) -> BookMeta {
    BookMeta { title: Some(title.into()), authors: authors.iter().map(|a| a.to_string()).collect(), ..Default::default() }
}

/// Runs a title search over two fixtures and ranks the result.
fn search_case(search: &str, books: &str, meta: &BookMeta) -> Vec<Scored> {
    let (c, _) = client(&[search, books], None);
    let hits = c.search(meta.title.as_deref().unwrap(), meta.authors.first().map(String::as_str)).unwrap();
    rank(meta, hits)
}

/// ISBN lookup returns the Hound of the Baskervilles with series, position and edition details,
/// and sends the bearer token to the documented endpoint.
#[test]
fn isbn_lookup_returns_hound_with_series() {
    let (c, calls) = client(&["editions_isbn_hound.json"], None);
    let hits = c.by_isbn("978-0-14-103432-4").unwrap();
    assert_eq!(hits.len(), 1);
    let h = &hits[0];
    assert_eq!(h.title, "The Hound of the Baskervilles");
    assert_eq!(h.authors, vec!["Arthur Conan Doyle"], "non-author roles are dropped");
    assert_eq!(h.series.as_deref(), Some("Sherlock Holmes"));
    assert_eq!(h.series_position, Some(5.0));
    assert_eq!(h.publisher.as_deref(), Some("Penguin Books"));
    assert_eq!(h.language.as_deref(), Some("en"));
    assert_eq!(h.isbn10.as_deref(), Some("0141034327"));

    let log = calls.borrow();
    let (url, headers, body) = &log[0];
    assert_eq!(url, API_URL);
    assert!(headers.contains(&("authorization".into(), "Bearer test-token".into())));
    assert_eq!(body["variables"]["isbn"], "9780141034324");
    assert!(body["query"].as_str().unwrap().contains("isbn_13: {_eq: $isbn}"));
}

/// Case 1: exact ISBN match scores ~0.97+ and to_meta carries Hardcover provenance.
#[test]
fn case_isbn_exact() {
    let (c, _) = client(&["editions_isbn_hound.json"], None);
    let meta = BookMeta { isbn13: Some("9780141034324".into()), title: Some("hound of the baskervilles".into()), ..Default::default() };
    let ranked = lookup(&c, &meta).unwrap();
    assert_eq!(ranked[0].candidate.book_id, 1001);
    assert!(ranked[0].confidence >= 0.97, "{:?}", ranked[0]);
    assert!(ranked[0].reasons[0].contains("ISBN"));
    let m = to_meta(&ranked[0]);
    assert_eq!(m.series_index, Some(5.0));
    let p = m.provenance_of("title").unwrap();
    assert_eq!(p.source, Source::Hardcover);
    assert_eq!(p.confidence, ranked[0].confidence);
}

/// Case 2: title + author picks the right book above 0.85, over a closer-ranked "Hail Mary".
#[test]
fn case_title_and_author() {
    let r = search_case("search_hail_mary.json", "books_hail_mary.json", &local("Project Hail Mary", &["Andy Weir"]));
    assert_eq!(r[0].candidate.book_id, 5001);
    assert!(r[0].confidence > 0.85, "{:?}", r[0]);
    assert!(r[1].confidence < 0.85, "{:?}", r[1]);
}

/// Search keeps Hardcover's id order even though `books(_in)` returns them shuffled.
#[test]
fn search_restores_hit_order() {
    let (c, calls) = client(&["search_way_of_kings.json", "books_way_of_kings.json"], None);
    let hits = c.search("The Way of Kings", Some("Brandon Sanderson")).unwrap();
    let ids: Vec<i64> = hits.iter().map(|h| h.book_id).collect();
    assert_eq!(ids, vec![2001, 2002, 2003, 2004]);
    let log = calls.borrow();
    assert_eq!(log[0].2["variables"]["q"], "The Way of Kings Brandon Sanderson");
    assert_eq!(log[1].2["variables"]["ids"], serde_json::json!([2001, 2002, 2003, 2004]));
    // Ebook edition preferred for ISBN-13, physical fills ISBN-10.
    assert_eq!(hits[0].isbn13.as_deref(), Some("9781429992800"));
    assert_eq!(hits[0].isbn10.as_deref(), Some("0765326353"));
    assert_eq!(hits[0].series.as_deref(), Some("The Stormlight Archive"), "featured series wins");
}

/// Case 3: series book among similar titles (Prime draft, a same-named history, the sequel).
#[test]
fn case_series_book() {
    let mut meta = local("The Way of Kings", &["Brandon Sanderson"]);
    meta.series = Some("Stormlight Archive".into());
    meta.series_index = Some(1.0);
    let r = search_case("search_way_of_kings.json", "books_way_of_kings.json", &meta);
    assert_eq!(r[0].candidate.book_id, 2001);
    assert!(r[0].confidence > 0.85);
    assert!(r[0].reasons.iter().any(|s| s.contains("series index agrees")), "{:?}", r[0]);
    assert!(r[1].confidence < r[0].confidence);
}

/// Case 4: "Dune" with no author: Frank Herbert's Dune first, but not confident enough to auto-apply.
#[test]
fn case_ambiguous_title_no_author() {
    let r = search_case("search_dune.json", "books_dune.json", &local("Dune", &[]));
    assert_eq!(r[0].candidate.book_id, 3001);
    assert!(r[0].confidence < 0.85, "{:?}", r[0]);
    assert!(r.iter().all(|s| s.confidence < 0.85));
}

/// Case 5: "Last, First" author order plus a subtitle the candidate lacks.
#[test]
fn case_last_first_and_subtitle() {
    let meta = local("The Hound of the Baskervilles: Another Adventure of Sherlock Holmes", &["Doyle, Arthur Conan"]);
    let r = search_case("search_hound.json", "books_hound.json", &meta);
    assert_eq!(r[0].candidate.book_id, 1001, "{r:?}");
    assert!(r[0].confidence > 0.85);
}

/// Case 6: missing leading article and apostrophe; the subtitled radio-scripts book ranks lower.
#[test]
fn case_leading_article_and_punctuation() {
    let r = search_case("search_hitchhiker.json", "books_hitchhiker.json", &local("Hitchhikers Guide to the Galaxy", &["Adams, Douglas"]));
    assert_eq!(r[0].candidate.book_id, 6001, "{r:?}");
    assert!(r[0].confidence > 0.85);

    let r = search_case("search_hitchhiker.json", "books_hitchhiker.json", &local("Hitchhiker's Guide to the Galaxy, The", &["D. Adams"]));
    assert_eq!(r[0].candidate.book_id, 6001, "{r:?}");
}

/// lookup falls back to title + author search when the ISBN finds nothing.
#[test]
fn lookup_falls_back_to_search() {
    let (c, calls) = client(&["editions_empty.json", "search_hail_mary.json", "books_hail_mary.json"], None);
    let mut meta = local("Project Hail Mary", &["Andy Weir"]);
    meta.isbn13 = Some("9780593135204".into());
    let r = lookup(&c, &meta).unwrap();
    assert_eq!(calls.borrow().len(), 3);
    assert_eq!(r[0].candidate.book_id, 5001);
}

/// A second identical request is served from the disk cache with zero transport calls.
#[test]
fn cache_hit_skips_transport() {
    let dir = tempfile::tempdir().unwrap();
    let (c, calls) = client(&["editions_isbn_hound.json"], Some(dir.path().to_path_buf()));
    let first = c.by_isbn("9780141034324").unwrap();
    assert_eq!(calls.borrow().len(), 1);
    let second = c.by_isbn("9780141034324").unwrap();
    assert_eq!(calls.borrow().len(), 1, "second call must not hit the transport");
    assert_eq!(first, second);

    // A fresh client (new run) reuses the same cache directory.
    let (c2, calls2) = client(&[], Some(dir.path().to_path_buf()));
    assert_eq!(c2.by_isbn("9780141034324").unwrap(), first);
    assert_eq!(calls2.borrow().len(), 0);
}

/// GraphQL `errors` propagate as an error carrying the message, and are not cached.
#[test]
fn graphql_errors_propagate() {
    let dir = tempfile::tempdir().unwrap();
    let (c, _) = client(&["graphql_errors.json"], Some(dir.path().to_path_buf()));
    let err = c.by_isbn("9780141034324").unwrap_err().to_string();
    assert!(err.contains("not found in type"), "{err}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// Missing token yields setup instructions.
#[test]
fn missing_token_error_has_instructions() {
    let err = HardcoverClient::from_token("").err().unwrap().to_string();
    assert!(err.contains("export HARDCOVER_API_TOKEN="), "{err}");
    assert!(err.contains("hardcover.app/account/api"));
}

/// For an ISBN match the edition's own title wins over the parent book's title and subtitle.
/// Mirrors a real Hardcover response where book 377309 carries "the Ultimate Collection".
#[test]
fn isbn_lookup_prefers_edition_title() {
    let (c, _) = client(&["editions_isbn_hound_book_subtitle.json"], None);
    let hits = c.by_isbn("9780141034324").unwrap();
    assert_eq!(hits[0].title, "The Hound of the Baskervilles");
    assert_eq!(hits[0].subtitle, None);
}
