//! Google Books client: ISBN and title/author lookups via the public Volumes API, with rate limiting
//! and an on-disk response cache. Used as a fallback and gap filler behind Hardcover.
//!
//! API facts (https://developers.google.com/books/docs/v1/using): `GET
//! https://www.googleapis.com/books/v1/volumes?q=<query>&maxResults=10`, optionally `&key=<API key>`.
//! Works without a key at low volume. `items` is absent when nothing matches; errors come back as
//! `{ "error": { "code", "message" } }` with an HTTP 4xx status. The key is never cached or logged:
//! cache keys hash the URL without it and error text has it redacted.

use crate::extract::heuristics::{classify_isbn, isbn10_to_13, Isbn};
use crate::hardcover::{fnv1a, read_cache, text, write_cache, Candidate};
use crate::http::{ReqwestTransport, Transport};
use crate::model::Provider;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Volumes endpoint.
pub const API_URL: &str = "https://www.googleapis.com/books/v1/volumes";
/// Minimum gap between live requests (the anonymous quota is modest; stay polite).
pub const DEFAULT_MIN_INTERVAL: Duration = Duration::from_millis(250);
/// Results requested per query.
const MAX_RESULTS: usize = 10;

/// Google Books client: optional API key, transport, optional cache directory and rate limit.
pub struct GoogleBooksClient {
    api_key: Option<String>,
    transport: Box<dyn Transport>,
    cache_dir: Option<PathBuf>,
    min_interval: Duration,
    last_request: Cell<Option<Instant>>,
}

impl GoogleBooksClient {
    /// Builds a client from explicit parts. `cache_dir: None` disables caching; an empty key counts as none.
    pub fn new(
        api_key: Option<String>,
        transport: Box<dyn Transport>,
        cache_dir: Option<PathBuf>,
        min_interval: Duration,
    ) -> Self {
        let api_key = api_key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        Self { api_key, transport, cache_dir, min_interval, last_request: Cell::new(None) }
    }

    /// Builds a real client using the optional `GOOGLE_BOOKS_API_KEY` and the default cache dir.
    pub fn from_env() -> Result<Self> {
        let key = std::env::var("GOOGLE_BOOKS_API_KEY").ok();
        Ok(Self::new(key, Box::new(ReqwestTransport::new()?), default_cache_dir(), DEFAULT_MIN_INTERVAL))
    }

    /// Looks up volumes by ISBN (10 or 13, any formatting).
    pub fn by_isbn(&self, isbn: &str) -> Result<Vec<Candidate>> {
        let digits = match classify_isbn(isbn) {
            Some(Isbn::Thirteen(d)) => d,
            Some(Isbn::Ten(d)) => isbn10_to_13(&d).ok_or_else(|| anyhow!("cannot convert ISBN {isbn}"))?,
            None => bail!("not a valid ISBN: {isbn}"),
        };
        self.query(&format!("isbn:{digits}"))
    }

    /// Searches by title (plus author when given); results keep Google's relevance order.
    pub fn search(&self, title: &str, author: Option<&str>) -> Result<Vec<Candidate>> {
        let title = title.trim();
        if title.is_empty() {
            return Ok(Vec::new());
        }
        self.query(&search_query(title, author))
    }

    /// Runs one volumes query (already encoded) and parses the hits.
    fn query(&self, q: &str) -> Result<Vec<Candidate>> {
        let resp = self.get(&format!("{API_URL}?q={q}&maxResults={MAX_RESULTS}"))?;
        Ok(resp["items"].as_array().map(|a| a.iter().filter_map(parse_volume).collect()).unwrap_or_default())
    }

    /// GETs a URL via the cache and rate limiter, appending the key only for the live request.
    /// An `error` object in the body (or a failed request) becomes an error with the key redacted.
    fn get(&self, url: &str) -> Result<Value> {
        let cache_path = self.cache_dir.as_ref().map(|d| d.join(format!("{:016x}.json", fnv1a(url))));
        if let Some(hit) = cache_path.as_deref().and_then(read_cache) {
            return Ok(hit);
        }
        self.wait_for_slot();
        let full = match &self.api_key {
            Some(k) => format!("{url}&key={}", encode(k)),
            None => url.to_string(),
        };
        let resp = self.transport.get_json(&full, &[]).map_err(|e| self.with_quota_hint(self.redact(e)))?;
        if let Some(err) = resp.get("error").filter(|e| !e.is_null()) {
            let msg = err["message"].as_str().unwrap_or("unknown error");
            bail!("Google Books API error {}: {msg}", err["code"]);
        }
        if let Some(path) = cache_path {
            write_cache(&path, &resp)?;
        }
        Ok(resp)
    }

    /// Replaces the API key in an error's text so it never reaches logs or the terminal.
    fn redact(&self, e: anyhow::Error) -> anyhow::Error {
        let msg = format!("{e:#}");
        match &self.api_key {
            Some(k) => anyhow!("{}", msg.replace(k.as_str(), "<redacted>").replace(&encode(k), "<redacted>")),
            None => anyhow!("{msg}"),
        }
    }

    /// Adds a GOOGLE_BOOKS_API_KEY hint to quota (429) errors when no key is set, since keyless
    /// requests share one global daily quota that is often exhausted.
    fn with_quota_hint(&self, e: anyhow::Error) -> anyhow::Error {
        let msg = format!("{e:#}");
        if self.api_key.is_none() && msg.contains("429") {
            anyhow!("{msg} (keyless Google Books quota is shared and often used up; set GOOGLE_BOOKS_API_KEY, see README)")
        } else {
            anyhow!("{msg}")
        }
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

/// Default cache directory: `<OS cache dir>/book-meta/google-books/`, or none if the OS has no cache dir.
pub fn default_cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("book-meta").join("google-books"))
}

/// Builds the encoded `q` value: `intitle:<title>+inauthor:<author>`, or `intitle:` alone without an author.
pub fn search_query(title: &str, author: Option<&str>) -> String {
    match author.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => format!("intitle:{}+inauthor:{}", encode(title.trim()), encode(a)),
        None => format!("intitle:{}", encode(title.trim())),
    }
}

/// Percent-encodes a query value: unreserved characters stay, spaces become `+`, everything else is `%XX`.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Builds a candidate from one volume; None when it has no title.
fn parse_volume(v: &Value) -> Option<Candidate> {
    let info = &v["volumeInfo"];
    let title = text(&info["title"])?;
    let authors = info["authors"].as_array().map(|a| a.iter().filter_map(text).collect()).unwrap_or_default();
    let mut c = Candidate {
        provider: Provider::GoogleBooks,
        title,
        subtitle: text(&info["subtitle"]),
        authors,
        publisher: text(&info["publisher"]),
        release_date: text(&info["publishedDate"]),
        description: text(&info["description"]),
        language: text(&info["language"]),
        ..Default::default()
    };
    c.release_year = c.release_date.as_deref().and_then(|d| d.get(..4)).and_then(|y| y.parse().ok());
    for id in info["industryIdentifiers"].as_array().into_iter().flatten() {
        let Some(raw) = text(&id["identifier"]) else { continue };
        match (id["type"].as_str(), classify_isbn(&raw)) {
            (Some("ISBN_13"), Some(Isbn::Thirteen(d))) if c.isbn13.is_none() => c.isbn13 = Some(d),
            (Some("ISBN_10"), Some(Isbn::Ten(d))) if c.isbn10.is_none() => c.isbn10 = Some(d),
            _ => {}
        }
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spaces become plus signs, reserved characters are percent-encoded, non-ASCII is UTF-8 encoded.
    #[test]
    fn encoding() {
        assert_eq!(encode("The Hound & Co: 1+1"), "The+Hound+%26+Co%3A+1%2B1");
        assert_eq!(encode("Café"), "Caf%C3%A9");
    }

    /// The search query uses both operators, or only intitle without an author.
    #[test]
    fn query_shapes() {
        assert_eq!(search_query("The Hound", Some("A. Doyle")), "intitle:The+Hound+inauthor:A.+Doyle");
        assert_eq!(search_query("Dune", Some("  ")), "intitle:Dune");
        assert_eq!(search_query("Dune", None), "intitle:Dune");
    }
}
