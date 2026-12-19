//! Google Books client, provider fallback and gap-fill tests over recorded fixtures (no network).

use anyhow::{anyhow, Result};
use book_meta::google_books::GoogleBooksClient;
use book_meta::hardcover::HardcoverClient;
use book_meta::http::Transport;
use book_meta::matcher::{lookup_all, to_meta, Lookup};
use book_meta::model::{BookMeta, Provider, Source};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// URLs requested from the Google Books mock, in order.
type UrlLog = Rc<RefCell<Vec<String>>>;

/// Google Books mock replying with queued results (fixture or error) and recording each URL.
struct GbMock {
    urls: UrlLog,
    replies: RefCell<VecDeque<Result<Value, String>>>,
}

impl Transport for GbMock {
    /// Unused here.
    fn post_json(&self, _url: &str, _headers: &[(&str, &str)], _body: &Value) -> Result<Value> {
        Err(anyhow!("mock: POST not supported"))
    }

    /// Records the URL and pops the next canned reply.
    fn get_json(&self, url: &str, _headers: &[(&str, &str)]) -> Result<Value> {
        self.urls.borrow_mut().push(url.to_string());
        match self.replies.borrow_mut().pop_front() {
            Some(Ok(v)) => Ok(v),
            Some(Err(msg)) => Err(anyhow!("{url} returned 429: {msg}")),
            None => Err(anyhow!("mock: no reply queued")),
        }
    }
}

/// Loads a fixture from `tests/fixtures/google_books/`.
fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/google_books").join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Google client over the named fixtures; no cache, no delay.
fn gb(key: Option<&str>, fixtures: &[&str]) -> (GoogleBooksClient, UrlLog) {
    gb_cached(key, fixtures, None)
}

/// Like [`gb`], with an optional cache directory.
fn gb_cached(key: Option<&str>, fixtures: &[&str], cache: Option<PathBuf>) -> (GoogleBooksClient, UrlLog) {
    let urls: UrlLog = Rc::new(RefCell::new(Vec::new()));
    let replies = fixtures.iter().map(|f| Ok(fixture(f))).collect();
    let mock = GbMock { urls: urls.clone(), replies: RefCell::new(replies) };
    (GoogleBooksClient::new(key.map(String::from), Box::new(mock), cache, Duration::ZERO), urls)
}

/// Hardcover mock that replies with fixed JSON per query kind.
struct HcMock {
    editions: Value,
    search: Value,
    books: Value,
}

impl Transport for HcMock {
    /// Routes ISBN, search and detail queries to the configured replies.
    fn post_json(&self, _url: &str, _headers: &[(&str, &str)], body: &Value) -> Result<Value> {
        let q = body["query"].as_str().unwrap_or("");
        Ok(if q.contains("editions(") {
            self.editions.clone()
        } else if q.contains("search(") {
            self.search.clone()
        } else {
            self.books.clone()
        })
    }

    /// Unused here.
    fn get_json(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<Value> {
        Err(anyhow!("mock: GET not supported"))
    }
}

/// Hardcover client whose search yields one book (or nothing for `None`). The book has a series and
/// the given description and publisher; everything else edition-level is missing.
fn hc(book: Option<(&str, &str, Option<&str>, Option<&str>)>) -> HardcoverClient {
    let (search, books) = match book {
        Some((title, author, description, publisher)) => (
            json!({"data": {"search": {"ids": [7]}}}),
            json!({"data": {"books": [{
                "id": 7, "title": title, "subtitle": null, "release_date": "1902-04-01", "release_year": 1902,
                "description": description,
                "contributions": [{"contribution": null, "author": {"name": author}}],
                "featured_book_series": {"position": 5, "series": {"name": "Sherlock Holmes"}},
                "book_series": [],
                "default_ebook_edition": publisher.map(|p| json!({"publisher": {"name": p}})),
                "default_physical_edition": null
            }]}}),
        ),
        None => (json!({"data": {"search": {"ids": []}}}), json!({"data": {"books": []}})),
    };
    let editions = json!({"data": {"editions": []}});
    let mock = HcMock { editions, search, books };
    HardcoverClient::new("t".into(), Box::new(mock), None, Duration::ZERO)
}

/// Local metadata with a title and one author.
fn local(title: &str, author: &str) -> BookMeta {
    BookMeta { title: Some(title.into()), authors: vec![author.into()], ..Default::default() }
}

/// Runs the multi-provider lookup at the default threshold.
fn run(h: Option<&HardcoverClient>, g: Option<&GoogleBooksClient>, l: &BookMeta) -> Lookup {
    lookup_all(h, g, l, 0.85).unwrap()
}

/// ISBN lookup parses title, authors, publisher, date, both ISBNs, language and description.
#[test]
fn isbn_lookup_parses_volume() {
    let (c, urls) = gb(None, &["isbn_hound.json"]);
    let hits = c.by_isbn("978-0-14-103432-4").unwrap();
    assert_eq!(urls.borrow()[0], "https://www.googleapis.com/books/v1/volumes?q=isbn:9780141034324&maxResults=10");
    let h = &hits[0];
    assert_eq!(h.provider, Provider::GoogleBooks);
    assert_eq!(h.title, "The Hound of the Baskervilles");
    assert_eq!(h.authors, vec!["Arthur Conan Doyle"]);
    assert_eq!(h.publisher.as_deref(), Some("Penguin Classics"));
    assert_eq!(h.release_date.as_deref(), Some("2008-03-04"));
    assert_eq!(h.release_year, Some(2008));
    assert_eq!(h.isbn13.as_deref(), Some("9780141034324"));
    assert_eq!(h.isbn10.as_deref(), Some("0141034327"));
    assert_eq!(h.language.as_deref(), Some("en"));
    assert!(h.description.as_deref().unwrap().starts_with("Google description"));
    assert!(h.series.is_none());
}

/// ISBN-10 input is converted, and an invalid ISBN is rejected before any request.
#[test]
fn isbn10_converted_and_invalid_rejected() {
    let (c, urls) = gb(None, &["isbn_hound.json"]);
    c.by_isbn("0141034327").unwrap();
    assert!(urls.borrow()[0].contains("q=isbn:9780141034324&"));
    assert!(c.by_isbn("12345").is_err());
    assert_eq!(urls.borrow().len(), 1);
}

/// Search builds `intitle:` + `inauthor:` with proper encoding, falls back to `intitle:` alone,
/// and tolerates volumes with missing optional fields and `OTHER` identifiers.
#[test]
fn search_query_is_built_and_encoded() {
    let (c, urls) = gb(None, &["search_hound.json", "search_hound.json"]);
    let hits = c.search("The Hound & Co: 1+1", Some("Arthur Conan Doyle")).unwrap();
    c.search("Dune", None).unwrap();
    let u = urls.borrow();
    assert_eq!(
        u[0],
        "https://www.googleapis.com/books/v1/volumes?q=intitle:The+Hound+%26+Co%3A+1%2B1+inauthor:Arthur+Conan+Doyle&maxResults=10"
    );
    assert_eq!(u[1], "https://www.googleapis.com/books/v1/volumes?q=intitle:Dune&maxResults=10");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].release_year, Some(2008), "year-only date");
    assert_eq!(hits[0].isbn13.as_deref(), Some("9780141034324"));
    assert!(hits[1].publisher.is_none() && hits[1].isbn13.is_none());
    assert_eq!(hits[1].subtitle.as_deref(), Some("A Graphic Novel"));
    assert_eq!(hits[1].release_year, Some(2009), "year-month date");
}

/// `key=` is appended only when a key is set (an empty key counts as unset).
#[test]
fn api_key_only_when_set() {
    let (c, urls) = gb(Some("SECRET"), &["empty.json"]);
    c.search("Dune", None).unwrap();
    assert!(urls.borrow()[0].ends_with("&key=SECRET"));
    for key in [None, Some("  ")] {
        let (c, urls) = gb(key, &["empty.json"]);
        c.search("Dune", None).unwrap();
        assert!(!urls.borrow()[0].contains("key="));
    }
}

/// A response without `items` gives an empty vec; an `error` object gives an error with the message.
#[test]
fn empty_and_error_responses() {
    let (c, _) = gb(None, &["empty.json", "error_quota.json"]);
    assert!(c.search("Nothing", None).unwrap().is_empty());
    let err = c.search("Dune", None).unwrap_err().to_string();
    assert!(err.contains("429") && err.contains("Quota exceeded"), "{err}");
}

/// Transport failures never leak the API key into the error text.
#[test]
fn key_is_redacted_from_errors() {
    let urls: UrlLog = Rc::new(RefCell::new(Vec::new()));
    let mock = GbMock { urls, replies: RefCell::new(VecDeque::from([Err("denied".to_string())])) };
    let c = GoogleBooksClient::new(Some("SECRET".into()), Box::new(mock), None, Duration::ZERO);
    let err = format!("{:#}", c.search("Dune", None).unwrap_err());
    assert!(err.contains("denied") && !err.contains("SECRET"), "{err}");
}

/// A 429 without a key suggests setting GOOGLE_BOOKS_API_KEY; with a key, no hint is added.
#[test]
fn quota_error_hints_at_key_only_when_keyless() {
    let quota = || GbMock {
        urls: Rc::new(RefCell::new(Vec::new())),
        replies: RefCell::new(VecDeque::from([Err("Quota exceeded".to_string())])),
    };
    let keyless = GoogleBooksClient::new(None, Box::new(quota()), None, Duration::ZERO);
    let err = format!("{:#}", keyless.search("Dune", None).unwrap_err());
    assert!(err.contains("GOOGLE_BOOKS_API_KEY"), "{err}");
    let keyed = GoogleBooksClient::new(Some("K".into()), Box::new(quota()), None, Duration::ZERO);
    let err = format!("{:#}", keyed.search("Dune", None).unwrap_err());
    assert!(!err.contains("GOOGLE_BOOKS_API_KEY"), "{err}");
}

/// The cache key ignores the API key, so a different key still hits, and the key is not stored.
#[test]
fn cache_ignores_key() {
    let dir = tempfile::tempdir().unwrap();
    let (c1, u1) = gb_cached(Some("KEY-ONE"), &["search_hound.json"], Some(dir.path().to_path_buf()));
    c1.search("Hound", None).unwrap();
    assert_eq!(u1.borrow().len(), 1);
    let (c2, u2) = gb_cached(Some("KEY-TWO"), &[], Some(dir.path().to_path_buf()));
    assert_eq!(c2.search("Hound", None).unwrap().len(), 2);
    assert!(u2.borrow().is_empty(), "second client must be served from cache");
    for e in std::fs::read_dir(dir.path()).unwrap() {
        let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
        assert!(!text.contains("KEY-ONE"));
    }
}

/// Hardcover confident with full details: Google is never called.
#[test]
fn confident_hardcover_without_gaps_skips_google() {
    let h = {
        // Full edition details so nothing is missing.
        let mock = HcMock {
            editions: json!({"data": {"editions": []}}),
            search: json!({"data": {"search": {"ids": [7]}}}),
            books: json!({"data": {"books": [{
                "id": 7, "title": "The Hound of the Baskervilles", "subtitle": null, "release_date": "1902-04-01",
                "release_year": 1902, "description": "HC text",
                "contributions": [{"contribution": null, "author": {"name": "Arthur Conan Doyle"}}],
                "featured_book_series": null, "book_series": [],
                "default_ebook_edition": {"isbn_10": "0141034327", "isbn_13": "9780141034324",
                    "publisher": {"name": "HC Pub"}, "language": {"code2": "en"}},
                "default_physical_edition": null
            }]}}),
        };
        HardcoverClient::new("t".into(), Box::new(mock), None, Duration::ZERO)
    };
    let (g, urls) = gb(None, &["search_hound.json"]);
    let r = run(Some(&h), Some(&g), &local("The Hound of the Baskervilles", "Arthur Conan Doyle"));
    assert!(urls.borrow().is_empty());
    assert_eq!(r.ranked[0].candidate.provider, Provider::Hardcover);
}

/// Hardcover returns nothing: the Google candidate is chosen and tagged GoogleBooks.
#[test]
fn hardcover_empty_falls_back_to_google() {
    let h = hc(None);
    let (g, urls) = gb(None, &["search_orchard.json"]);
    let r = run(Some(&h), Some(&g), &local("The Silent Orchard", "Jane Roe"));
    assert_eq!(urls.borrow().len(), 1);
    let top = &r.ranked[0];
    assert_eq!(top.candidate.provider, Provider::GoogleBooks);
    assert!(top.confidence >= 0.85);
    let m = to_meta(top);
    assert_eq!(m.provenance_of("title").unwrap().source, Source::GoogleBooks);
    assert!(m.series.is_none());
}

/// Hardcover low confidence and Google higher: Google is chosen, with Hardcover's hit still queued.
#[test]
fn low_confidence_hardcover_loses_to_better_google() {
    let h = hc(Some(("Silent Garden", "Somebody Else", Some("x"), Some("y"))));
    let (g, _) = gb(None, &["search_orchard.json"]);
    let r = run(Some(&h), Some(&g), &local("The Silent Orchard", "Jane Roe"));
    assert_eq!(r.ranked[0].candidate.provider, Provider::GoogleBooks);
    assert_eq!(r.ranked.len(), 2);
    assert!(r.ranked[0].confidence > r.ranked[1].confidence);
}

/// Hardcover low confidence but still better than Google: Hardcover stays on top.
#[test]
fn better_low_confidence_hardcover_is_kept() {
    let h = hc(Some(("The Silent Orchard", "Somebody Else", Some("x"), Some("y"))));
    let (g, _) = gb(None, &["search_hound_graphic.json"]);
    let r = run(Some(&h), Some(&g), &local("The Silent Orchard", "Jane Roe"));
    assert_eq!(r.ranked[0].candidate.provider, Provider::Hardcover);
}

/// Hardcover unavailable: Google alone answers.
#[test]
fn hardcover_unavailable_uses_google_only() {
    let (g, _) = gb(None, &["search_orchard.json"]);
    let r = run(None, Some(&g), &local("The Silent Orchard", "Jane Roe"));
    assert_eq!(r.ranked.len(), 1);
    assert_eq!(r.ranked[0].candidate.provider, Provider::GoogleBooks);
}

/// No providers at all yields an empty result, and a lone failing provider is an error.
#[test]
fn no_provider_and_all_failing() {
    assert!(run(None, None, &local("X", "Y")).ranked.is_empty());
    let (g, _) = gb(None, &["error_quota.json"]);
    assert!(lookup_all(None, Some(&g), &local("Dune", "Frank Herbert"), 0.85).is_err());
}

/// A Google failure next to a working Hardcover is a warning, not an error.
#[test]
fn google_failure_is_a_warning() {
    let h = hc(Some(("The Hound of the Baskervilles", "Arthur Conan Doyle", None, None)));
    let (g, _) = gb(None, &["error_quota.json"]);
    let r = run(Some(&h), Some(&g), &local("The Hound of the Baskervilles", "Arthur Conan Doyle"));
    assert_eq!(r.ranked[0].candidate.provider, Provider::Hardcover);
    assert!(r.warnings.iter().any(|w| w.contains("Google Books lookup failed")), "{:?}", r.warnings);
}

/// Hardcover match missing description (and edition details) gets them from a matching Google
/// candidate, tagged as Google-sourced; series and Hardcover's own fields stay as they were.
#[test]
fn gap_fill_adds_missing_fields_only() {
    let h = hc(Some(("The Hound of the Baskervilles", "Arthur Conan Doyle", None, Some("HC Pub"))));
    let (g, urls) = gb(None, &["search_hound.json"]);
    let r = run(Some(&h), Some(&g), &local("The Hound of the Baskervilles", "Arthur Conan Doyle"));
    assert_eq!(urls.borrow().len(), 1, "Google is queried for the gap fill");
    let top = &r.ranked[0];
    assert_eq!(top.candidate.provider, Provider::Hardcover);
    assert_eq!(r.ranked.len(), 1, "gap-fill sources are not merged into the ranking");
    let m = to_meta(top);
    assert!(m.description.as_deref().unwrap().starts_with("Google description"));
    assert_eq!(m.provenance_of("description").unwrap().source, Source::GoogleBooks);
    assert_eq!(m.isbn13.as_deref(), Some("9780141034324"));
    assert_eq!(m.language.as_deref(), Some("en"));
    assert_eq!(m.publisher.as_deref(), Some("HC Pub"), "Hardcover value not overwritten");
    assert_eq!(m.provenance_of("publisher").unwrap().source, Source::Hardcover);
    assert_eq!(m.date.as_deref(), Some("1902-04-01"), "Hardcover date kept");
    assert_eq!(m.series.as_deref(), Some("Sherlock Holmes"));
    assert_eq!(m.series_index, Some(5.0));
    assert_eq!(m.provenance_of("series").unwrap().source, Source::Hardcover);
}

/// A Hardcover description is never replaced, even when Google has a different one.
#[test]
fn gap_fill_keeps_existing_description() {
    let h = hc(Some(("The Hound of the Baskervilles", "Arthur Conan Doyle", Some("HC description"), None)));
    let (g, _) = gb(None, &["search_hound.json"]);
    let r = run(Some(&h), Some(&g), &local("The Hound of the Baskervilles", "Arthur Conan Doyle"));
    let m = to_meta(&r.ranked[0]);
    assert_eq!(m.description.as_deref(), Some("HC description"));
    assert_eq!(m.publisher.as_deref(), Some("Penguin Classics"), "gap still filled");
}

/// A Google candidate for a different book (low score, different ISBN) is not used for gap fill.
#[test]
fn gap_fill_ignores_non_matching_google() {
    let h = hc(Some(("The Hound of the Baskervilles", "Arthur Conan Doyle", None, None)));
    let (g, urls) = gb(None, &["search_hound_graphic.json"]);
    let r = run(Some(&h), Some(&g), &local("The Hound of the Baskervilles", "Arthur Conan Doyle"));
    assert_eq!(urls.borrow().len(), 1);
    let m = to_meta(&r.ranked[0]);
    assert!(m.description.is_none() && m.publisher.is_none() && m.isbn13.is_none());
    assert!(r.ranked[0].candidate.gap_filled.is_empty());
}
