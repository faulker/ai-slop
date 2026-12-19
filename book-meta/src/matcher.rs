//! Matcher: scores provider candidates (Hardcover, Google Books) against extracted metadata and ranks them with a 0-1 confidence.
//!
//! Scoring (all values 0-1):
//! - **ISBN match** (local ISBN-13, or ISBN-10 converted, equals the candidate's): `0.97 + 0.03 * T`,
//!   where T is title similarity. If the titles clearly disagree (T < 0.5) it drops to 0.90.
//! - **Otherwise** a weighted blend:
//!   - T, title similarity: titles are normalized (lowercase, apostrophes dropped, other punctuation
//!     to spaces, "&" to "and", leading "the/a/an" and trailing ", The" removed). Similarity is the mean
//!     of Jaro-Winkler and normalized Levenshtein. Variants (main title before ':' or '(' and the
//!     candidate's "title: subtitle") are compared both ways; a match that needed a variant is scaled
//!     by 0.95 so an exact full-title match wins ties.
//!   - A, author overlap: share of local authors whose surname matches a candidate author
//!     ("Last, First" is reordered; surnames compare with Jaro-Winkler >= 0.93). A matching first
//!     name or initial scores 1.0, surname only 0.7. A candidate with no authors scores 0.3.
//!   - With local authors: `0.6 * T + 0.4 * A`. Without: `0.75 * T` (no author means a title alone
//!     can never pass 0.85, so ambiguous titles go to review).
//!   - Series: +0.05 when series names agree, +0.03 more when the index agrees; -0.05 when the local
//!     file names a series the candidate does not share.
//!   - The non-ISBN total is clamped to 0-1 and then scaled by 0.96, so an ISBN match always ranks
//!     above it while near-perfect matches still order correctly.
//!
//! A correct title + author match therefore lands around 0.90-0.96; a bare title with no author
//! tops out at 0.72 (about 0.80 with matching series info).

use crate::extract::heuristics::{classify_isbn, isbn10_to_13, Isbn};
use crate::google_books::GoogleBooksClient;
use crate::hardcover::{Candidate, HardcoverClient};
use crate::model::{BookMeta, Provider, Source};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use strsim::{jaro_winkler, normalized_levenshtein};

/// Scale applied to non-ISBN scores: the highest confidence possible without an ISBN match.
const NON_ISBN_CAP: f32 = 0.96;

/// A candidate with its confidence and human-readable reasons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scored {
    /// The provider candidate.
    pub candidate: Candidate,
    /// Confidence that this is the right book, 0-1.
    pub confidence: f32,
    /// Why it scored the way it did.
    pub reasons: Vec<String>,
}

/// Scores every candidate against the local metadata and returns them sorted by confidence, highest
/// first. Ties keep Hardcover's order (its relevance/popularity ranking).
pub fn rank(local: &BookMeta, candidates: Vec<Candidate>) -> Vec<Scored> {
    let mut scored: Vec<Scored> = candidates.into_iter().map(|c| score(local, c)).collect();
    scored.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    scored
}

/// Searches Hardcover for a book: by ISBN first, then by title + first author when there is no
/// ISBN or it found nothing. Returns ranked candidates (empty when there is nothing to search with).
pub fn lookup(client: &HardcoverClient, local: &BookMeta) -> Result<Vec<Scored>> {
    lookup_with(local, |isbn| client.by_isbn(isbn), |t, a| client.search(t, a))
}

/// Same strategy as [`lookup`], against Google Books.
pub fn lookup_google(client: &GoogleBooksClient, local: &BookMeta) -> Result<Vec<Scored>> {
    lookup_with(local, |isbn| client.by_isbn(isbn), |t, a| client.search(t, a))
}

/// Shared ISBN-then-title lookup over any provider's two query functions.
fn lookup_with(
    local: &BookMeta,
    by_isbn: impl Fn(&str) -> Result<Vec<Candidate>>,
    search: impl Fn(&str, Option<&str>) -> Result<Vec<Candidate>>,
) -> Result<Vec<Scored>> {
    if let Some(isbn) = local_isbn13(local) {
        let hits = by_isbn(&isbn)?;
        if !hits.is_empty() {
            return Ok(rank(local, hits));
        }
    }
    match local.title.as_deref().filter(|t| !t.trim().is_empty()) {
        Some(title) => Ok(rank(local, search(title, local.authors.first().map(String::as_str))?)),
        None => Ok(Vec::new()),
    }
}

/// Result of a multi-provider lookup.
#[derive(Debug, Clone, Default)]
pub struct Lookup {
    /// Ranked candidates, best first (Hardcover wins ties).
    pub ranked: Vec<Scored>,
    /// Non-fatal provider problems (a provider failed but another answered).
    pub warnings: Vec<String>,
}

/// Looks a book up across providers. Rules:
/// 1. Hardcover goes first (when available). A Hardcover failure is a warning if Google can answer.
/// 2. Google Books is queried when Hardcover is unavailable, found nothing, or its top confidence is
///    below `threshold`. Its candidates are then merged into the ranking, so the higher-scoring top
///    candidate wins (Hardcover on ties).
/// 3. When the top candidate is from Hardcover and lacks description, publisher, date, ISBNs or
///    language, the best Google candidate fills those gaps if it matches by ISBN or scores at least
///    `threshold`. Hardcover values are never overwritten and series never comes from Google. Google
///    is queried for this even when Hardcover was confident, but skipped if nothing is missing.
///
/// Errors only when every provider that was tried failed.
pub fn lookup_all(
    hardcover: Option<&HardcoverClient>,
    google: Option<&GoogleBooksClient>,
    local: &BookMeta,
    threshold: f32,
) -> Result<Lookup> {
    let mut warnings = Vec::new();
    let (mut tried, mut failed) = (0, 0);
    let mut first_err = None;
    let mut hc = Vec::new();
    if let Some(client) = hardcover {
        tried += 1;
        match lookup(client, local) {
            Ok(r) => hc = r,
            Err(e) => {
                failed += 1;
                warnings.push(format!("Hardcover lookup failed: {e:#}"));
                first_err = Some(e);
            }
        }
    }
    let hc_confident = hc.first().is_some_and(|t| t.confidence >= threshold);
    let hc_has_gaps = hc.first().is_some_and(|t| has_gaps(&t.candidate));
    let mut gb = Vec::new();
    if let Some(client) = google.filter(|_| !hc_confident || hc_has_gaps) {
        tried += 1;
        match lookup_google(client, local) {
            Ok(r) => gb = r,
            Err(e) => {
                failed += 1;
                warnings.push(format!("Google Books lookup failed: {e:#}"));
                first_err.get_or_insert(e);
            }
        }
    }
    if let Some(e) = first_err.filter(|_| tried > 0 && failed == tried) {
        return Err(e);
    }

    let mut ranked = hc;
    if !hc_confident {
        ranked.extend(gb.iter().cloned());
        ranked.sort_by(|a, b| b.confidence.total_cmp(&a.confidence)); // stable: Hardcover first on ties
    }
    if let Some(top) = ranked.first_mut().filter(|t| t.candidate.provider == Provider::Hardcover) {
        gap_fill(top, &gb, local, threshold);
    }
    Ok(Lookup { ranked, warnings })
}

/// True when a candidate lacks any field Google Books could fill.
fn has_gaps(c: &Candidate) -> bool {
    c.description.is_none()
        || c.publisher.is_none()
        || (c.release_date.is_none() && c.release_year.is_none())
        || c.isbn10.is_none()
        || c.isbn13.is_none()
        || c.language.is_none()
}

/// Fills `top`'s missing fields from the best Google candidate that is the same book (shares an ISBN
/// with `top` or the local file, or scores at least `threshold`). Records filled field names in
/// `gap_filled`. Never overwrites existing values; touches no series data.
fn gap_fill(top: &mut Scored, google: &[Scored], local: &BookMeta, threshold: f32) {
    let same_book = |g: &&Scored| {
        g.confidence >= threshold || isbn_matches(local, &g.candidate) || shares_isbn(&top.candidate, &g.candidate)
    };
    let Some(g) = google.iter().find(same_book) else { return };
    let (c, g) = (&mut top.candidate, &g.candidate);
    macro_rules! fill {
        ($($f:ident),*) => {$(
            if c.$f.is_none() && g.$f.is_some() {
                c.$f = g.$f.clone();
                c.gap_filled.push(stringify!($f).to_string());
            }
        )*};
    }
    fill!(description, publisher, isbn10, isbn13, language);
    if c.release_date.is_none() && c.release_year.is_none() && g.release_date.is_some() {
        c.release_date = g.release_date.clone();
        c.gap_filled.push("date".to_string());
    }
}

/// True when two candidates share an ISBN (compared as ISBN-13).
fn shares_isbn(a: &Candidate, b: &Candidate) -> bool {
    let as13 = |c: &Candidate| -> Vec<String> {
        [c.isbn13.as_deref(), c.isbn10.as_deref()]
            .into_iter()
            .flatten()
            .filter_map(|i| match classify_isbn(i)? {
                Isbn::Thirteen(d) => Some(d),
                Isbn::Ten(d) => isbn10_to_13(&d),
            })
            .collect()
    };
    let theirs = as13(b);
    as13(a).iter().any(|i| theirs.contains(i))
}

/// Converts a scored candidate into `BookMeta`, tagging every filled field with the candidate's
/// provider (Google Books for gap-filled fields) at the scored confidence.
pub fn to_meta(scored: &Scored) -> BookMeta {
    let c = &scored.candidate;
    let title = match &c.subtitle {
        Some(sub) => format!("{}: {}", c.title, sub),
        None => c.title.clone(),
    };
    let mut m = BookMeta {
        title: Some(title),
        authors: c.authors.clone(),
        series: c.series.clone(),
        series_index: c.series.as_ref().and(c.series_position),
        publisher: c.publisher.clone(),
        date: c.release_date.clone().or_else(|| c.release_year.map(|y| y.to_string())),
        description: c.description.clone(),
        isbn10: c.isbn10.clone(),
        isbn13: c.isbn13.clone(),
        language: c.language.clone(),
        ..Default::default()
    };
    let present = [
        ("title", m.title.is_some()),
        ("authors", !m.authors.is_empty()),
        ("series", m.series.is_some()),
        ("series_index", m.series_index.is_some()),
        ("publisher", m.publisher.is_some()),
        ("date", m.date.is_some()),
        ("description", m.description.is_some()),
        ("isbn10", m.isbn10.is_some()),
        ("isbn13", m.isbn13.is_some()),
        ("language", m.language.is_some()),
    ];
    for (field, has) in present {
        if has {
            let gap = |name: &str| c.gap_filled.iter().any(|f| f == name);
            let source = if gap(field) { Source::GoogleBooks } else { c.provider.source() };
            m.set_provenance(field, source, scored.confidence);
        }
    }
    m
}

/// Scores one candidate (see the module docs for the formula).
fn score(local: &BookMeta, c: Candidate) -> Scored {
    let mut reasons = Vec::new();
    let t = local.title.as_deref().map(|lt| title_similarity(lt, &c));
    if let Some(t) = t {
        reasons.push(format!("title similarity {t:.2}"));
    }

    if isbn_matches(local, &c) {
        reasons.insert(0, "exact ISBN match".into());
        let conf = match t {
            Some(t) if t < 0.5 => {
                reasons.push("title disagrees despite ISBN match".into());
                0.90
            }
            Some(t) => 0.97 + 0.03 * t,
            None => 0.97,
        };
        return Scored { candidate: c, confidence: conf.clamp(0.0, 1.0), reasons };
    }

    let t = t.unwrap_or(0.0);
    let mut conf = if local.authors.is_empty() {
        reasons.push("no local author: title-only match".into());
        0.75 * t
    } else {
        let a = author_overlap(&local.authors, &c.authors);
        if c.authors.is_empty() {
            reasons.push("candidate has no author info".into());
        } else {
            reasons.push(format!("author overlap {a:.2}"));
        }
        0.6 * t + 0.4 * a
    };

    if let Some(ls) = local.series.as_deref() {
        match c.series.as_deref() {
            Some(cs) if text_similarity(&normalize(ls), &normalize(cs)) >= 0.85 => {
                conf += 0.05;
                reasons.push("series agrees".into());
                if let (Some(li), Some(ci)) = (local.series_index, c.series_position) {
                    if (li - ci).abs() < 1e-6 {
                        conf += 0.03;
                        reasons.push("series index agrees".into());
                    }
                }
            }
            _ => {
                conf -= 0.05;
                reasons.push("series differs".into());
            }
        }
    }

    // Scale rather than clamp so near-perfect matches stay distinguishable below the ISBN tier.
    Scored { candidate: c, confidence: conf.clamp(0.0, 1.0) * NON_ISBN_CAP, reasons }
}

/// The local ISBN as ISBN-13 digits, converting an ISBN-10 if that is all we have.
fn local_isbn13(local: &BookMeta) -> Option<String> {
    let from13 = local.isbn13.as_deref().and_then(classify_isbn);
    let from10 = local.isbn10.as_deref().and_then(classify_isbn);
    match from13.or(from10)? {
        Isbn::Thirteen(d) => Some(d),
        Isbn::Ten(d) => isbn10_to_13(&d),
    }
}

/// True when the local ISBN (normalized to 13 digits) equals the candidate's ISBN-13 or converted ISBN-10.
fn isbn_matches(local: &BookMeta, c: &Candidate) -> bool {
    let Some(mine) = local_isbn13(local) else { return false };
    let theirs13 = c.isbn13.as_deref().and_then(classify_isbn);
    let theirs10 = c.isbn10.as_deref().and_then(classify_isbn);
    [theirs13, theirs10].into_iter().flatten().any(|i| match i {
        Isbn::Thirteen(d) => d == mine,
        Isbn::Ten(d) => isbn10_to_13(&d).as_deref() == Some(mine.as_str()),
    })
}

/// Normalizes text for comparison: lowercase, apostrophes dropped, "&" to "and", other punctuation to
/// spaces, whitespace collapsed, leading article and trailing ", the" style article removed.
pub fn normalize(s: &str) -> String {
    let lowered = s.to_lowercase().replace('&', " and ");
    let cleaned: String = lowered
        .chars()
        .filter(|c| !matches!(c, '\'' | '\u{2019}' | '\u{2018}'))
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let mut words: Vec<&str> = cleaned.split_whitespace().collect();
    let articles = ["the", "a", "an"];
    if words.len() > 1 && articles.contains(&words[0]) {
        words.remove(0);
    } else if words.len() > 1 && articles.contains(words.last().unwrap()) && s.trim_end().contains(',') {
        words.pop();
    }
    words.join(" ")
}

/// Mean of Jaro-Winkler and normalized Levenshtein; 1.0 for identical strings, 0.0 if either is empty.
fn text_similarity(a: &str, b: &str) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    ((jaro_winkler(a, b) + normalized_levenshtein(a, b)) / 2.0) as f32
}

/// Main title: the part before ':' or '(' (drops subtitles and "(Series, #1)" annotations).
fn main_title(s: &str) -> &str {
    s.split([':', '(']).next().unwrap_or(s).trim()
}

/// Best title similarity between the local title and a candidate. The full strings ("title: subtitle"
/// on both sides) compare at face value; main-title variants are tried both ways at a 0.95 factor.
fn title_similarity(local: &str, c: &Candidate) -> f32 {
    let cand_full_raw = match &c.subtitle {
        Some(sub) => format!("{}: {}", c.title, sub),
        None => c.title.clone(),
    };
    let full_local = normalize(local);
    let full_cand = normalize(&cand_full_raw);
    let mut best = text_similarity(&full_local, &full_cand);

    let local_variants = [full_local.clone(), normalize(main_title(local))];
    let cand_variants = [full_cand.clone(), normalize(&c.title), normalize(main_title(&c.title))];
    for lv in &local_variants {
        for cv in &cand_variants {
            if lv != &full_local || cv != &full_cand {
                best = best.max(0.95 * text_similarity(lv, cv));
            }
        }
    }
    best
}

/// A person's name split into lowercase given-name tokens and surname.
struct Name {
    given: Vec<String>,
    surname: String,
}

/// Parses "First Middle Last" or "Last, First"; drops suffixes like "Jr." and periods in initials.
fn parse_name(raw: &str) -> Option<Name> {
    let reordered = match raw.split_once(',') {
        Some((last, first)) if !first.trim().is_empty() => format!("{} {}", first.trim(), last.trim()),
        _ => raw.to_string(),
    };
    let mut tokens: Vec<String> = reordered
        .split(|c: char| c.is_whitespace() || c == '.')
        .filter(|t| !t.is_empty())
        .map(|t| t.to_lowercase())
        .collect();
    while tokens.len() > 1 && matches!(tokens.last().map(String::as_str), Some("jr" | "sr" | "ii" | "iii" | "phd")) {
        tokens.pop();
    }
    let surname = tokens.pop()?;
    Some(Name { given: tokens, surname })
}

/// 1.0 for surname + compatible first name (or initial), 0.7 for surname only, 0.0 otherwise.
fn name_match(a: &Name, b: &Name) -> f32 {
    if jaro_winkler(&a.surname, &b.surname) < 0.93 {
        return 0.0;
    }
    match (a.given.first(), b.given.first()) {
        (Some(x), Some(y)) => {
            let compatible = x == y
                || (x.len() == 1 && y.starts_with(x.as_str()))
                || (y.len() == 1 && x.starts_with(y.as_str()));
            if compatible { 1.0 } else { 0.7 }
        }
        _ => 0.7,
    }
}

/// True when two author strings name the same person: same surname and compatible first name or
/// initial ("Arthur Conan Doyle" = "Doyle, Arthur Conan" = "A. C. Doyle").
pub fn same_author(a: &str, b: &str) -> bool {
    match (parse_name(a), parse_name(b)) {
        (Some(x), Some(y)) => name_match(&x, &y) >= 1.0,
        _ => false,
    }
}

/// Mean best name match over local authors; 0.3 when the candidate lists no authors.
fn author_overlap(local: &[String], cand: &[String]) -> f32 {
    let cand: Vec<Name> = cand.iter().filter_map(|n| parse_name(n)).collect();
    if cand.is_empty() {
        return 0.3;
    }
    let local: Vec<Name> = local.iter().filter_map(|n| parse_name(n)).collect();
    if local.is_empty() {
        return 0.3;
    }
    let total: f32 = local
        .iter()
        .map(|l| cand.iter().map(|c| name_match(l, c)).fold(0.0, f32::max))
        .sum();
    total / local.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a candidate with the given title and authors.
    fn cand(id: i64, title: &str, authors: &[&str]) -> Candidate {
        Candidate { book_id: id, title: title.into(), authors: authors.iter().map(|a| a.to_string()).collect(), ..Default::default() }
    }

    /// Articles, apostrophes and punctuation normalize away.
    #[test]
    fn normalizes_titles() {
        assert_eq!(normalize("The Hitchhiker's Guide to the Galaxy"), "hitchhikers guide to the galaxy");
        assert_eq!(normalize("Hitchhiker's Guide to the Galaxy, The"), "hitchhikers guide to the galaxy");
        assert_eq!(normalize("Pride & Prejudice"), "pride and prejudice");
        assert_eq!(normalize("A"), "a");
    }

    /// Surnames match across "Last, First", initials, and suffixes.
    #[test]
    fn author_names() {
        let n = |s| parse_name(s).unwrap();
        assert_eq!(name_match(&n("Doyle, Arthur Conan"), &n("Arthur Conan Doyle")), 1.0);
        assert_eq!(name_match(&n("A. C. Doyle"), &n("Arthur Conan Doyle")), 1.0);
        assert_eq!(name_match(&n("Ignatius Doyle"), &n("Arthur Conan Doyle")), 0.7);
        assert_eq!(name_match(&n("Frank Herbert"), &n("Brian Herbert Jr.")), 0.7);
        assert_eq!(name_match(&n("Andy Weir"), &n("Brandon Sanderson")), 0.0);
    }

    /// Title + author for the right book clears 0.85; a bare title never does.
    #[test]
    fn calibration() {
        let local = BookMeta { title: Some("Project Hail Mary".into()), authors: vec!["Andy Weir".into()], ..Default::default() };
        let s = rank(&local, vec![cand(1, "Project Hail Mary", &["Andy Weir"])]);
        assert!(s[0].confidence > 0.85, "{s:?}");

        let bare = BookMeta { title: Some("Project Hail Mary".into()), ..Default::default() };
        let s = rank(&bare, vec![cand(1, "Project Hail Mary", &["Andy Weir"])]);
        assert!(s[0].confidence < 0.85);
    }

    /// Candidate without authors is penalized compared with one that matches.
    #[test]
    fn missing_candidate_author_penalized() {
        let local = BookMeta { title: Some("Dune".into()), authors: vec!["Frank Herbert".into()], ..Default::default() };
        let s = rank(&local, vec![cand(1, "Dune", &[]), cand(2, "Dune", &["Frank Herbert"])]);
        assert_eq!(s[0].candidate.book_id, 2);
        assert!(s[1].confidence < 0.85);
    }

    /// to_meta copies fields and tags provenance at the scored confidence.
    #[test]
    fn to_meta_sets_provenance() {
        let mut c = cand(1, "The Way of Kings", &["Brandon Sanderson"]);
        c.series = Some("The Stormlight Archive".into());
        c.series_position = Some(1.0);
        c.release_year = Some(2010);
        let m = to_meta(&Scored { candidate: c, confidence: 0.9, reasons: vec![] });
        assert_eq!(m.series_index, Some(1.0));
        assert_eq!(m.date.as_deref(), Some("2010"));
        let p = m.provenance_of("series").unwrap();
        assert_eq!(p.source, Source::Hardcover);
        assert_eq!(p.confidence, 0.9);
        assert!(m.provenance_of("publisher").is_none());
    }
}
