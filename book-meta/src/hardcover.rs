//! Hardcover GraphQL client: ISBN and title/author search, with rate limiting and an on-disk response cache.
//!
//! API facts this relies on (from the Hardcover docs, https://docs.hardcover.app/api/getting-started/):
//! endpoint `https://api.hardcover.app/v1/graphql`, `authorization: Bearer <token>` header, about 60
//! requests per minute, and every top-level GraphQL field costs one request. Each query here uses
//! exactly one top-level field. Search uses `search(...) { ids }` and then loads those books in one
//! `books(where: {id: {_in: ...}})` query.

use crate::extract::heuristics::{classify_isbn, isbn10_to_13, Isbn};
use crate::http::{ReqwestTransport, Transport};
use crate::model::Provider;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// GraphQL endpoint.
pub const API_URL: &str = "https://api.hardcover.app/v1/graphql";
/// Minimum gap between live requests: the documented limit is 60 per minute.
pub const DEFAULT_MIN_INTERVAL: Duration = Duration::from_secs(1);
/// How many search hits get their full details fetched.
pub const SEARCH_DETAIL_LIMIT: usize = 5;

/// Book fields shared by the ISBN and search queries.
const BOOK_FIELDS: &str = "id title subtitle release_date release_year description \
    contributions { contribution author { name } } \
    featured_book_series { position series { name } } \
    book_series { position series { name } }";

/// Edition fields used for ISBN, publisher and language.
const EDITION_FIELDS: &str =
    "isbn_10 isbn_13 release_date publisher { name } language { code2 code3 language }";

/// One Hardcover book (plus edition details when known), ready for scoring.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    /// Which provider returned this candidate.
    #[serde(default)]
    pub provider: Provider,
    /// Fields filled in from a matching Google Books candidate (never overwrites provider values).
    #[serde(default)]
    pub gap_filled: Vec<String>,
    /// Provider book id (Hardcover id; 0 for Google Books).
    pub book_id: i64,
    /// Book title.
    pub title: String,
    /// Book subtitle, if any.
    pub subtitle: Option<String>,
    /// Author names (contributions with no role or the "Author" role).
    pub authors: Vec<String>,
    /// Featured (or first) series name.
    pub series: Option<String>,
    /// Position in that series.
    pub series_position: Option<f64>,
    /// Publisher of the edition.
    pub publisher: Option<String>,
    /// Release date (edition date preferred, else book date), ISO `YYYY-MM-DD`.
    pub release_date: Option<String>,
    /// Release year of the book.
    pub release_year: Option<i32>,
    /// Book description.
    pub description: Option<String>,
    /// Edition ISBN-10.
    pub isbn10: Option<String>,
    /// Edition ISBN-13.
    pub isbn13: Option<String>,
    /// Edition language, as a 2-letter code when known, else the language name.
    pub language: Option<String>,
}

/// Hardcover client: token, transport, optional cache directory and rate limit.
pub struct HardcoverClient {
    token: String,
    transport: Box<dyn Transport>,
    cache_dir: Option<PathBuf>,
    min_interval: Duration,
    last_request: Cell<Option<Instant>>,
}

impl HardcoverClient {
    /// Builds a client from explicit parts. `cache_dir: None` disables caching.
    pub fn new(
        token: String,
        transport: Box<dyn Transport>,
        cache_dir: Option<PathBuf>,
        min_interval: Duration,
    ) -> Self {
        Self { token, transport, cache_dir, min_interval, last_request: Cell::new(None) }
    }

    /// Builds a client from `HARDCOVER_API_TOKEN` with the real transport and the default cache dir;
    /// errors with setup instructions when the token is missing or empty.
    pub fn from_env() -> Result<Self> {
        let token = std::env::var("HARDCOVER_API_TOKEN").unwrap_or_default();
        Self::from_token(&token)
    }

    /// Builds a real client from a token string (empty means missing).
    pub fn from_token(token: &str) -> Result<Self> {
        let token = normalize_token(token).ok_or_else(missing_token_error)?;
        Ok(Self::new(token, Box::new(ReqwestTransport::new()?), default_cache_dir(), DEFAULT_MIN_INTERVAL))
    }

    /// Looks up editions by ISBN (10 or 13, any formatting) and returns one candidate per edition.
    pub fn by_isbn(&self, isbn: &str) -> Result<Vec<Candidate>> {
        let isbn13 = match classify_isbn(isbn) {
            Some(Isbn::Thirteen(d)) => d,
            Some(Isbn::Ten(d)) => isbn10_to_13(&d).ok_or_else(|| anyhow!("cannot convert ISBN {isbn}"))?,
            None => bail!("not a valid ISBN: {isbn}"),
        };
        let query = format!(
            "query EditionsByIsbn($isbn: String!) {{ editions(where: {{isbn_13: {{_eq: $isbn}}}}, limit: 5) \
             {{ title subtitle {EDITION_FIELDS} book {{ {BOOK_FIELDS} }} }} }}"
        );
        let data = self.graphql(&query, json!({ "isbn": isbn13 }))?;
        let editions = data["editions"].as_array().cloned().unwrap_or_default();
        Ok(editions
            .iter()
            .filter_map(|ed| {
                let mut c = parse_book(&ed["book"])?;
                apply_edition(&mut c, ed);
                apply_edition_title(&mut c, ed);
                Some(c)
            })
            .collect())
    }

    /// Searches books by title (plus author when given), then fetches details for the top hits
    /// in one query. Results keep Hardcover's relevance order.
    pub fn search(&self, title: &str, author: Option<&str>) -> Result<Vec<Candidate>> {
        let q = match author {
            Some(a) if !a.trim().is_empty() => format!("{} {}", title.trim(), a.trim()),
            _ => title.trim().to_string(),
        };
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let search = "query Search($q: String!, $n: Int!) { search(query: $q, query_type: \"Book\", per_page: $n, page: 1) { ids } }";
        let data = self.graphql(search, json!({ "q": q, "n": SEARCH_DETAIL_LIMIT }))?;
        let ids: Vec<i64> = data["search"]["ids"]
            .as_array()
            .map(|a| a.iter().filter_map(id_of).take(SEARCH_DETAIL_LIMIT).collect())
            .unwrap_or_default();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let details = format!(
            "query BooksById($ids: [Int!]!) {{ books(where: {{id: {{_in: $ids}}}}) {{ {BOOK_FIELDS} \
             default_ebook_edition {{ {EDITION_FIELDS} }} default_physical_edition {{ {EDITION_FIELDS} }} }} }}"
        );
        let data = self.graphql(&details, json!({ "ids": ids }))?;
        let mut books: Vec<Candidate> = data["books"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|b| {
                        let mut c = parse_book(b)?;
                        // Ebook edition first (these are ebooks), physical as fallback for gaps.
                        apply_edition(&mut c, &b["default_ebook_edition"]);
                        apply_edition(&mut c, &b["default_physical_edition"]);
                        Some(c)
                    })
                    .collect()
            })
            .unwrap_or_default();
        // `_in` does not preserve order; restore the search ranking.
        books.sort_by_key(|c| ids.iter().position(|i| *i == c.book_id).unwrap_or(usize::MAX));
        Ok(books)
    }

    /// Runs one GraphQL request, using the disk cache when possible, and returns its `data` object.
    /// A GraphQL `errors` array (or a top-level `error`) becomes an error.
    fn graphql(&self, query: &str, variables: Value) -> Result<Value> {
        let body = json!({ "query": query, "variables": variables });
        let cache_path = self.cache_dir.as_ref().map(|d| d.join(format!("{:016x}.json", fnv1a(&body.to_string()))));
        if let Some(hit) = cache_path.as_deref().and_then(read_cache) {
            return Ok(hit["data"].clone());
        }
        self.wait_for_slot();
        let auth = format!("Bearer {}", self.token);
        let headers = [("authorization", auth.as_str()), ("content-type", "application/json")];
        let resp = self.transport.post_json(API_URL, &headers, &body)?;
        check_errors(&resp)?;
        if resp.get("data").is_none_or(Value::is_null) {
            bail!("Hardcover response has no data: {resp}");
        }
        if let Some(path) = cache_path {
            write_cache(&path, &resp)?;
        }
        Ok(resp["data"].clone())
    }

    /// Sleeps so live requests are at least `min_interval` apart, then records the request time.
    fn wait_for_slot(&self) {
        if let Some(last) = self.last_request.get() {
            let elapsed = last.elapsed();
            if elapsed < self.min_interval {
                std::thread::sleep(self.min_interval - elapsed);
            }
        }
        self.last_request.set(Some(Instant::now()));
    }
}

/// Default cache directory: `<OS cache dir>/book-meta/hardcover/`, or none if the OS has no cache dir.
pub fn default_cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("book-meta").join("hardcover"))
}

/// Trims the token and strips a leading "Bearer " (the header adds it); None when empty.
fn normalize_token(raw: &str) -> Option<String> {
    let t = raw.trim();
    let t = match t.split_once(char::is_whitespace) {
        Some((first, rest)) if first.eq_ignore_ascii_case("bearer") => rest.trim(),
        None if t.eq_ignore_ascii_case("bearer") => "",
        _ => t,
    };
    (!t.is_empty()).then(|| t.to_string())
}

/// The error shown when `HARDCOVER_API_TOKEN` is missing, with setup steps.
fn missing_token_error() -> anyhow::Error {
    anyhow!(
        "HARDCOVER_API_TOKEN is not set. To get one: sign in at https://hardcover.app, open \
         Account Settings > Hardcover API (https://hardcover.app/account/api), create a key, then run \
         `export HARDCOVER_API_TOKEN=<your token>` (with or without the leading \"Bearer \")."
    )
}

/// Turns a GraphQL `errors` array or a top-level `error` field into an error with the messages.
fn check_errors(resp: &Value) -> Result<()> {
    if let Some(errs) = resp.get("errors").filter(|e| !e.is_null()) {
        let msgs: Vec<String> = match errs.as_array() {
            Some(a) => a
                .iter()
                .map(|e| e["message"].as_str().map(str::to_string).unwrap_or_else(|| e.to_string()))
                .collect(),
            None => vec![errs.to_string()],
        };
        bail!("Hardcover GraphQL error: {}", msgs.join("; "));
    }
    if let Some(err) = resp.get("error").filter(|e| !e.is_null()) {
        bail!("Hardcover API error: {err} {}", resp["error_description"].as_str().unwrap_or(""));
    }
    Ok(())
}

/// Reads a cached response; unreadable or corrupt entries count as misses.
pub(crate) fn read_cache(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Writes a response to the cache, creating the directory as needed.
pub(crate) fn write_cache(path: &Path, resp: &Value) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating cache dir {}", dir.display()))?;
    }
    std::fs::write(path, resp.to_string()).with_context(|| format!("writing cache file {}", path.display()))
}

/// 64-bit FNV-1a hash: stable across Rust versions, unlike `DefaultHasher`.
pub(crate) fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Reads an id that may be a JSON number or a numeric string.
fn id_of(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.trim().parse().ok())
}

/// Returns a trimmed, non-empty string field.
pub(crate) fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Builds a candidate from a `books` object; None when it has no id or title.
fn parse_book(b: &Value) -> Option<Candidate> {
    let book_id = id_of(&b["id"])?;
    let title = text(&b["title"])?;
    let authors = b["contributions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|c| c["contribution"].as_str().is_none_or(|r| r.eq_ignore_ascii_case("author")))
                .filter_map(|c| text(&c["author"]["name"]))
                .collect()
        })
        .unwrap_or_default();
    // Featured series wins; otherwise the first listed series.
    let series_entry = Some(&b["featured_book_series"])
        .filter(|s| !s.is_null() && !s["series"].is_null())
        .or_else(|| b["book_series"].as_array().and_then(|a| a.first()));
    let (series, series_position) = match series_entry {
        Some(s) => (text(&s["series"]["name"]), s["position"].as_f64()),
        None => (None, None),
    };
    Some(Candidate {
        book_id,
        title,
        subtitle: text(&b["subtitle"]),
        authors,
        series,
        series_position,
        release_date: text(&b["release_date"]),
        release_year: b["release_year"].as_i64().map(|y| y as i32),
        description: text(&b["description"]),
        ..Default::default()
    })
}

/// Uses the edition's own title and subtitle when present. For an ISBN match the edition is the
/// exact book in hand, while the parent book entry can carry a subtitle from another edition
/// (e.g. "the Ultimate Collection").
fn apply_edition_title(c: &mut Candidate, ed: &Value) {
    if let Some(title) = text(&ed["title"]) {
        c.title = title;
        c.subtitle = text(&ed["subtitle"]);
    }
}

/// Fills edition-level fields (ISBNs, publisher, language, date) that are still empty.
fn apply_edition(c: &mut Candidate, ed: &Value) {
    if ed.is_null() {
        return;
    }
    let fill = |slot: &mut Option<String>, v: Option<String>| {
        if slot.is_none() {
            *slot = v;
        }
    };
    fill(&mut c.isbn10, text(&ed["isbn_10"]));
    fill(&mut c.isbn13, text(&ed["isbn_13"]));
    fill(&mut c.publisher, text(&ed["publisher"]["name"]));
    let lang = text(&ed["language"]["code2"]).or_else(|| text(&ed["language"]["language"]));
    fill(&mut c.language, lang);
    if c.release_date.is_none() {
        c.release_date = text(&ed["release_date"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty or whitespace token yields the setup instructions.
    #[test]
    fn missing_token_has_instructions() {
        let err = HardcoverClient::from_token("  ").err().expect("should fail").to_string();
        assert!(err.contains("HARDCOVER_API_TOKEN"));
        assert!(err.contains("https://hardcover.app/account/api"));
        assert!(err.contains("export HARDCOVER_API_TOKEN="));
    }

    /// A pasted "Bearer xyz" token is stored without the prefix.
    #[test]
    fn bearer_prefix_is_stripped() {
        assert_eq!(normalize_token(" Bearer abc "), Some("abc".into()));
        assert_eq!(normalize_token("abc"), Some("abc".into()));
        assert_eq!(normalize_token("Bearer "), None);
    }

    /// Both `errors` arrays and top-level `error` objects are reported.
    #[test]
    fn error_shapes() {
        assert!(check_errors(&json!({"errors": [{"message": "boom"}]})).unwrap_err().to_string().contains("boom"));
        assert!(check_errors(&json!({"error": "invalid_token"})).is_err());
        assert!(check_errors(&json!({"data": {}})).is_ok());
    }

    /// Ids may arrive as numbers or strings.
    #[test]
    fn ids_number_or_string() {
        assert_eq!(id_of(&json!(5)), Some(5));
        assert_eq!(id_of(&json!("42")), Some(42));
        assert_eq!(id_of(&json!("x")), None);
    }

    /// The cache key hash is stable.
    #[test]
    fn fnv_is_stable() {
        assert_eq!(fnv1a(""), 0xcbf29ce484222325);
        assert_ne!(fnv1a("a"), fnv1a("b"));
    }
}
