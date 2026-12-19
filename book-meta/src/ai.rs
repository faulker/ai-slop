//! Claude fallback: structured metadata extraction via the Messages API, used only when local confidence is low.
//!
//! Text only: page images are out of scope for now. The model is asked to answer through a
//! single `report_book` tool so the result arrives as schema-shaped JSON.

use crate::extract::heuristics::{classify_isbn, isbn10_to_13, Isbn};
use crate::extract::{local_confidence, Extracted};
use crate::model::{BookMeta, Source};
use anyhow::{anyhow, bail, Context, Result};
pub use crate::http::{ReqwestTransport, Transport};
use serde::Deserialize;
use serde_json::{json, Value};

/// Messages API endpoint.
const API_URL: &str = "https://api.anthropic.com/v1/messages";
/// Value of the `anthropic-version` header.
const API_VERSION: &str = "2023-06-01";
/// Default model, overridable with `--model`.
pub const DEFAULT_MODEL: &str = "claude-haiku-5-5";
/// Maximum characters of front-matter text sent to the model.
const MAX_TEXT_CHARS: usize = 7000;
/// Name of the tool the model must answer through.
const TOOL_NAME: &str = "report_book";

/// What the model reported about a book. Every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct AiGuess {
    /// Book title.
    pub title: Option<String>,
    /// Authors in order.
    #[serde(default)]
    pub authors: Vec<String>,
    /// Series name.
    pub series: Option<String>,
    /// Position in the series.
    pub series_index: Option<f64>,
    /// ISBN-10 or ISBN-13, any formatting.
    pub isbn: Option<String>,
    /// Publisher name.
    pub publisher: Option<String>,
    /// Publication year (number or string, kept loose because models vary).
    pub year: Option<Value>,
    /// Language code such as "en".
    pub language: Option<String>,
    /// Model's self-reported confidence, 0-1.
    #[serde(default)]
    pub confidence: f32,
}

/// Claude client: API key, model id, and the HTTP transport.
pub struct AiClient {
    api_key: String,
    model: String,
    transport: Box<dyn Transport>,
}

impl AiClient {
    /// Builds a client from an explicit key, model, and transport.
    pub fn new(api_key: String, model: String, transport: Box<dyn Transport>) -> Self {
        Self { api_key, model, transport }
    }

    /// Builds a client from `ANTHROPIC_API_KEY`; errors with setup instructions when it is missing or empty.
    pub fn from_env(model: Option<&str>) -> Result<Self> {
        let key = std::env::var("ANTHROPIC_API_KEY").unwrap_or_default();
        Self::from_key(&key, model)
    }

    /// Builds a client from a key string (empty means missing) with the real HTTP transport.
    fn from_key(key: &str, model: Option<&str>) -> Result<Self> {
        if key.trim().is_empty() {
            bail!(
                "ANTHROPIC_API_KEY is not set. The AI fallback needs it: export ANTHROPIC_API_KEY=sk-ant-... \
                 (create a key at https://console.anthropic.com), or pass --no-ai to skip the AI step."
            );
        }
        Ok(Self::new(
            key.trim().to_string(),
            model.unwrap_or(DEFAULT_MODEL).to_string(),
            Box::new(ReqwestTransport::new()?),
        ))
    }

    /// Asks the model to identify the book from front-matter text plus any partial metadata.
    pub fn identify(&self, ex: &Extracted) -> Result<AiGuess> {
        let body = build_request(&self.model, ex);
        let headers = [
            ("x-api-key", self.api_key.as_str()),
            ("anthropic-version", API_VERSION),
            ("content-type", "application/json"),
        ];
        let resp = self.transport.post_json(API_URL, &headers, &body)?;
        parse_response(&resp)
    }
}

/// Builds the Messages API request body: one user message and the `report_book` tool.
///
/// `tool_choice` is `auto` (not forced) because forced tool use is rejected by some current
/// models; the prompt instructs the model to call the tool and `parse_response` errors if it did not.
fn build_request(model: &str, ex: &Extracted) -> Value {
    let text: String = ex.text.chars().take(MAX_TEXT_CHARS).collect();
    let known = json!({
        "title": ex.meta.title,
        "authors": ex.meta.authors,
        "series": ex.meta.series,
        "series_index": ex.meta.series_index,
        "publisher": ex.meta.publisher,
        "date": ex.meta.date,
        "isbn13": ex.meta.isbn13,
        "isbn10": ex.meta.isbn10,
        "language": ex.meta.language,
    });
    let prompt = format!(
        "Identify this book from its front matter. Call the {TOOL_NAME} tool exactly once. \
         Use null for anything you cannot determine; never invent an ISBN. \
         Set confidence (0-1) to how sure you are of the title and authors.\n\n\
         Partial metadata already known (may be wrong):\n{known}\n\n\
         Front-matter text:\n{text}"
    );
    json!({
        "model": model,
        "max_tokens": 2048,
        "tools": [{
            "name": TOOL_NAME,
            "description": "Report the identified metadata of the book.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "title": {"type": ["string", "null"]},
                    "authors": {"type": "array", "items": {"type": "string"}},
                    "series": {"type": ["string", "null"]},
                    "series_index": {"type": ["number", "null"]},
                    "isbn": {"type": ["string", "null"]},
                    "publisher": {"type": ["string", "null"]},
                    "year": {"type": ["integer", "null"]},
                    "language": {"type": ["string", "null"]},
                    "confidence": {"type": "number", "minimum": 0, "maximum": 1}
                },
                "required": ["title", "authors", "confidence"]
            }
        }],
        "tool_choice": {"type": "auto"},
        "messages": [{"role": "user", "content": prompt}]
    })
}

/// Extracts the `report_book` tool_use input from a Messages API response and parses it into an [`AiGuess`].
fn parse_response(resp: &Value) -> Result<AiGuess> {
    let blocks = resp
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Anthropic response has no content array"))?;
    let input = blocks
        .iter()
        .find(|b| {
            b.get("type").and_then(Value::as_str) == Some("tool_use")
                && b.get("name").and_then(Value::as_str) == Some(TOOL_NAME)
        })
        .and_then(|b| b.get("input"))
        .ok_or_else(|| {
            anyhow!(
                "Anthropic response contained no {TOOL_NAME} tool call (stop_reason: {})",
                resp.get("stop_reason").and_then(Value::as_str).unwrap_or("unknown")
            )
        })?;
    serde_json::from_value(input.clone()).context("parsing report_book tool input")
}

/// Fills only the fields missing from `meta` using `guess`, tagging them `Source::Ai`
/// with confidence `guess.confidence * 0.8`. Existing values are never overwritten.
/// A guessed ISBN is used only if it passes checksum validation.
pub fn merge_ai(meta: &mut BookMeta, guess: &AiGuess) {
    let conf = (guess.confidence.clamp(0.0, 1.0)) * 0.8;
    let clean = |s: &Option<String>| s.as_ref().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

    if meta.title.is_none() {
        if let Some(t) = clean(&guess.title) {
            meta.title = Some(t);
            meta.set_provenance("title", Source::Ai, conf);
        }
    }
    if meta.authors.is_empty() {
        let authors: Vec<String> = guess
            .authors
            .iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect();
        if !authors.is_empty() {
            meta.authors = authors;
            meta.set_provenance("authors", Source::Ai, conf);
        }
    }
    if meta.series.is_none() {
        if let Some(s) = clean(&guess.series) {
            meta.series = Some(s);
            meta.set_provenance("series", Source::Ai, conf);
        }
    }
    if meta.series_index.is_none() {
        if let Some(i) = guess.series_index {
            meta.series_index = Some(i);
            meta.set_provenance("series_index", Source::Ai, conf);
        }
    }
    if meta.publisher.is_none() {
        if let Some(p) = clean(&guess.publisher) {
            meta.publisher = Some(p);
            meta.set_provenance("publisher", Source::Ai, conf);
        }
    }
    if meta.date.is_none() {
        let year = match &guess.year {
            Some(Value::Number(n)) => Some(n.to_string()),
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
            _ => None,
        };
        if let Some(y) = year {
            meta.date = Some(y);
            meta.set_provenance("date", Source::Ai, conf);
        }
    }
    if meta.language.is_none() {
        if let Some(l) = clean(&guess.language) {
            meta.language = Some(l);
            meta.set_provenance("language", Source::Ai, conf);
        }
    }
    if let Some(isbn) = guess.isbn.as_deref().and_then(classify_isbn) {
        match isbn {
            Isbn::Thirteen(d) => {
                if meta.isbn13.is_none() {
                    meta.isbn13 = Some(d);
                    meta.set_provenance("isbn13", Source::Ai, conf);
                }
            }
            Isbn::Ten(d) => {
                if meta.isbn13.is_none() {
                    if let Some(d13) = isbn10_to_13(&d) {
                        meta.isbn13 = Some(d13);
                        meta.set_provenance("isbn13", Source::Ai, conf);
                    }
                }
                if meta.isbn10.is_none() {
                    meta.isbn10 = Some(d);
                    meta.set_provenance("isbn10", Source::Ai, conf);
                }
            }
        }
    }
}

/// Runs the AI fallback when needed. Returns Ok(false) without constructing the client when `no_ai`
/// is set or local confidence already meets `threshold`; otherwise builds the client, identifies,
/// merges into `ex.meta`, and returns Ok(true). A missing API key therefore only errors when AI is required.
pub fn maybe_identify(
    ex: &mut Extracted,
    threshold: f32,
    no_ai: bool,
    client_factory: impl FnOnce() -> Result<AiClient>,
) -> Result<bool> {
    if no_ai || local_confidence(&ex.meta) >= threshold {
        return Ok(false);
    }
    let client = client_factory()?;
    let guess = client.identify(ex)?;
    merge_ai(&mut ex.meta, &guess);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// Shared log of (url, headers, body) per call.
    type CallLog = Rc<RefCell<Vec<(String, Vec<(String, String)>, Value)>>>;

    /// Mock transport recording every request and replying with a canned response.
    struct Mock {
        calls: CallLog,
        reply: Value,
    }

    impl Transport for Mock {
        /// Records the call and returns the canned reply.
        fn post_json(&self, url: &str, headers: &[(&str, &str)], body: &Value) -> Result<Value> {
            let h = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            self.calls.borrow_mut().push((url.to_string(), h, body.clone()));
            Ok(self.reply.clone())
        }

        /// Unused in these tests.
        fn get_json(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<Value> {
            anyhow::bail!("mock: GET not supported")
        }
    }

    /// Recorded-style tool_use response for a series book.
    fn tool_reply() -> Value {
        json!({
            "id": "msg_1", "type": "message", "role": "assistant", "stop_reason": "tool_use",
            "content": [
                {"type": "text", "text": "Identified."},
                {"type": "tool_use", "id": "toolu_1", "name": "report_book", "input": {
                    "title": "The Eye of the World",
                    "authors": ["Robert Jordan"],
                    "series": "The Wheel of Time",
                    "series_index": 1,
                    "isbn": "978-0-312-85009-8",
                    "publisher": "Tor",
                    "year": 1990,
                    "language": "en",
                    "confidence": 0.9
                }}
            ]
        })
    }

    /// Builds a client over a mock; returns the client and the shared call log.
    fn mock_client(reply: Value) -> (AiClient, CallLog) {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let t = Mock { calls: calls.clone(), reply };
        (AiClient::new("test-key".into(), DEFAULT_MODEL.into(), Box::new(t)), calls)
    }

    /// Extracted with no useful metadata (low confidence).
    fn low_conf() -> Extracted {
        Extracted {
            meta: BookMeta::default(),
            text: "x".repeat(20_000),
            page_count_hint: None,
            keywords: None,
        }
    }

    /// Extracted with a valid ISBN-13 (confidence 0.9).
    fn high_conf() -> Extracted {
        let mut ex = low_conf();
        ex.meta.isbn13 = Some("9780312850098".into());
        ex
    }

    /// Sanity check on the fixture ISBN so the high-confidence test is meaningful.
    #[test]
    fn fixture_is_high_confidence() {
        assert!(local_confidence(&high_conf().meta) >= 0.85);
        assert!(local_confidence(&low_conf().meta) < 0.85);
    }

    /// No transport call and no client construction when local confidence meets the threshold.
    #[test]
    fn no_call_when_confident() {
        let built = Cell::new(false);
        let mut ex = high_conf();
        let ran = maybe_identify(&mut ex, 0.85, false, || {
            built.set(true);
            bail!("should not be built")
        })
        .unwrap();
        assert!(!ran);
        assert!(!built.get());
    }

    /// no_ai skips the factory entirely even at low confidence.
    #[test]
    fn no_ai_skips_factory() {
        let built = Cell::new(false);
        let mut ex = low_conf();
        let ran = maybe_identify(&mut ex, 0.85, true, || {
            built.set(true);
            bail!("nope")
        })
        .unwrap();
        assert!(!ran);
        assert!(!built.get());
        assert!(ex.meta.title.is_none());
    }

    /// Low confidence triggers exactly one call; request shape is right and the guess is merged with Source::Ai.
    #[test]
    fn identifies_and_merges() {
        let (client, calls) = mock_client(tool_reply());
        let mut ex = low_conf();
        let ran = maybe_identify(&mut ex, 0.85, false, || Ok(client)).unwrap();
        assert!(ran);

        let calls = calls.borrow();
        assert_eq!(calls.len(), 1);
        let (url, headers, body) = &calls[0];
        assert_eq!(url, API_URL);
        assert!(headers.contains(&("x-api-key".into(), "test-key".into())));
        assert!(headers.contains(&("anthropic-version".into(), "2023-06-01".into())));
        assert_eq!(body["model"], "claude-haiku-5-5");
        assert_eq!(body["tools"][0]["name"], "report_book");
        let prompt = body["messages"][0]["content"].as_str().unwrap();
        assert!(prompt.len() < MAX_TEXT_CHARS + 1500, "text must be capped");

        let m = &ex.meta;
        assert_eq!(m.title.as_deref(), Some("The Eye of the World"));
        assert_eq!(m.authors, vec!["Robert Jordan"]);
        assert_eq!(m.series.as_deref(), Some("The Wheel of Time"));
        assert_eq!(m.series_index, Some(1.0));
        assert_eq!(m.isbn13.as_deref(), Some("9780312850098"));
        assert_eq!(m.date.as_deref(), Some("1990"));
        let p = m.provenance_of("title").unwrap();
        assert_eq!(p.source, Source::Ai);
        assert!((p.confidence - 0.72).abs() < 1e-6);
    }

    /// Merging never overwrites existing fields, and rejects a bad-checksum ISBN.
    #[test]
    fn merge_does_not_overwrite() {
        let mut meta = BookMeta {
            title: Some("Mine".into()),
            authors: vec!["Me".into()],
            isbn13: Some("9780141036144".into()),
            ..Default::default()
        };
        meta.set_provenance("title", Source::Embedded, 0.9);
        let mut guess: AiGuess = serde_json::from_value(tool_reply()["content"][1]["input"].clone()).unwrap();
        merge_ai(&mut meta, &guess);
        assert_eq!(meta.title.as_deref(), Some("Mine"));
        assert_eq!(meta.authors, vec!["Me"]);
        assert_eq!(meta.isbn13.as_deref(), Some("9780141036144"));
        assert_eq!(meta.provenance_of("title").unwrap().source, Source::Embedded);
        assert_eq!(meta.series.as_deref(), Some("The Wheel of Time"));

        guess.isbn = Some("9780312850099".into());
        let mut fresh = BookMeta::default();
        merge_ai(&mut fresh, &guess);
        assert!(fresh.isbn13.is_none());
    }

    /// The factory error (missing key) propagates only when AI is needed.
    #[test]
    fn missing_key_errors_only_when_needed() {
        let mut ex = low_conf();
        let err = maybe_identify(&mut ex, 0.85, false, || bail!("ANTHROPIC_API_KEY is not set"))
            .unwrap_err();
        assert!(err.to_string().contains("ANTHROPIC_API_KEY"));

        let mut ok = high_conf();
        assert!(maybe_identify(&mut ok, 0.85, false, || bail!("boom")).is_ok());
    }

    /// The real key check gives actionable guidance without reading the environment.
    #[test]
    fn empty_key_message_mentions_no_ai() {
        let err = AiClient::from_key("  ", None).err().unwrap().to_string();
        assert!(err.contains("ANTHROPIC_API_KEY") && err.contains("--no-ai"));
    }

    /// A response with no tool call is an error, not a silent empty guess.
    #[test]
    fn response_without_tool_use_errors() {
        let resp = json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": "hi"}]});
        assert!(parse_response(&resp).is_err());
    }
}
