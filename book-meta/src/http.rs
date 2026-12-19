//! Shared HTTP seam: a tiny `Transport` trait (JSON POST and GET) plus the real blocking-reqwest
//! implementation. The Claude fallback and the Hardcover and Google Books clients both use it, and tests swap in mocks.

use anyhow::{bail, Context, Result};
use serde_json::Value;

/// User-Agent sent on every request (Hardcover recommends scripts identify themselves).
const USER_AGENT: &str = concat!("book-meta/", env!("CARGO_PKG_VERSION"), " (ebook metadata tool)");

/// Minimal HTTP seam so tests never touch the network.
pub trait Transport {
    /// POSTs `body` as JSON to `url` with the given headers and returns the parsed JSON response.
    fn post_json(&self, url: &str, headers: &[(&str, &str)], body: &Value) -> Result<Value>;

    /// GETs `url` (query string included) with the given headers and returns the parsed JSON response.
    fn get_json(&self, url: &str, headers: &[(&str, &str)]) -> Result<Value>;
}

/// Real transport backed by blocking reqwest.
pub struct ReqwestTransport {
    client: reqwest::blocking::Client,
}

impl ReqwestTransport {
    /// Builds a transport with a generous timeout (model calls can be slow).
    pub fn new() -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .user_agent(USER_AGENT)
            .build()
            .context("building HTTP client")?;
        Ok(Self { client })
    }
}

impl Transport for ReqwestTransport {
    /// Sends the request and returns the JSON body, or an error carrying the URL, status and body text.
    fn post_json(&self, url: &str, headers: &[(&str, &str)], body: &Value) -> Result<Value> {
        finish(self.client.post(url).json(body), url, headers)
    }

    /// Sends the GET request and returns the JSON body, or an error carrying the URL, status and body text.
    fn get_json(&self, url: &str, headers: &[(&str, &str)]) -> Result<Value> {
        finish(self.client.get(url), url, headers)
    }
}

/// Adds headers, sends the request and parses the JSON reply; non-2xx statuses become errors with the body text.
fn finish(mut req: reqwest::blocking::RequestBuilder, url: &str, headers: &[(&str, &str)]) -> Result<Value> {
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let resp = req.send().with_context(|| format!("sending request to {url}"))?;
    let status = resp.status();
    let text = resp.text().with_context(|| format!("reading response from {url}"))?;
    if !status.is_success() {
        bail!("{url} returned {status}: {}", short_error(&text));
    }
    serde_json::from_str(&text).with_context(|| format!("parsing response from {url} as JSON"))
}

/// Shortens an error body to its message: `error.message` (Google), `error_description`, or a
/// string `error`, falling back to the first 200 chars of the raw text.
pub(crate) fn short_error(text: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        let msg = v["error"]["message"]
            .as_str()
            .or_else(|| v["error_description"].as_str())
            .or_else(|| v["error"].as_str());
        if let Some(m) = msg {
            return m.to_string();
        }
    }
    text.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::short_error;

    #[test]
    fn short_error_extracts_messages() {
        let google = r#"{"error":{"code":429,"message":"Quota exceeded","errors":[]}}"#;
        assert_eq!(short_error(google), "Quota exceeded");
        let hc = r#"{"error":"invalid_request","error_description":"No Authorization header"}"#;
        assert_eq!(short_error(hc), "No Authorization header");
        assert_eq!(short_error(&"x".repeat(500)).len(), 200);
    }
}
