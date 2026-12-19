//! Heuristics: ISBN detection with checksum validation, filename parsing, and junk-metadata detection.

/// An ISBN recognised by [`classify_isbn`], digits only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Isbn {
    /// A valid ISBN-10 (may end in X).
    Ten(String),
    /// A valid ISBN-13.
    Thirteen(String),
}

/// Fields guessed from a filename stem.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedName {
    /// Guessed title.
    pub title: Option<String>,
    /// Guessed authors.
    pub authors: Vec<String>,
    /// Guessed series name.
    pub series: Option<String>,
    /// Guessed position in the series.
    pub series_index: Option<f64>,
}

/// Returns true if `digits` (13 ASCII digits) has a valid ISBN-13 checksum.
pub fn isbn13_valid(digits: &str) -> bool {
    let d: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    if d.len() != 13 || digits.len() != 13 {
        return false;
    }
    let sum: u32 = d
        .iter()
        .enumerate()
        .map(|(i, v)| if i % 2 == 0 { *v } else { v * 3 })
        .sum();
    sum.is_multiple_of(10)
}

/// Returns true if `s` (9 digits plus a digit or X) has a valid ISBN-10 checksum.
pub fn isbn10_valid(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() != 10 {
        return false;
    }
    let mut sum = 0u32;
    for (i, c) in chars.iter().enumerate() {
        let v = match c {
            'X' | 'x' if i == 9 => 10,
            c if c.is_ascii_digit() => c.to_digit(10).unwrap_or(0),
            _ => return false,
        };
        sum += v * (10 - i as u32);
    }
    sum.is_multiple_of(11)
}

/// Converts a valid ISBN-10 to its ISBN-13 form (prefix 978, recomputed check digit).
pub fn isbn10_to_13(isbn10: &str) -> Option<String> {
    if !isbn10_valid(isbn10) {
        return None;
    }
    let mut body = format!("978{}", &isbn10[..9]);
    let sum: u32 = body
        .chars()
        .enumerate()
        .map(|(i, c)| c.to_digit(10).unwrap_or(0) * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    body.push_str(&((10 - sum % 10) % 10).to_string());
    Some(body)
}

/// Classifies an identifier string such as `urn:isbn:978-0-14-103432-4` as a valid ISBN, or None.
pub fn classify_isbn(raw: &str) -> Option<Isbn> {
    let lower = raw.trim().to_lowercase();
    let body = lower
        .strip_prefix("urn:isbn:")
        .or_else(|| lower.strip_prefix("isbn:"))
        .or_else(|| lower.strip_prefix("isbn"))
        .unwrap_or(&lower)
        .trim();
    if !body.chars().all(|c| c.is_ascii_digit() || c == '-' || c == ' ' || c == 'x') {
        return None;
    }
    let digits: String = body
        .chars()
        .filter(|c| *c != '-' && *c != ' ')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    match digits.len() {
        13 if isbn13_valid(&digits) => Some(Isbn::Thirteen(digits)),
        10 if isbn10_valid(&digits) => Some(Isbn::Ten(digits)),
        _ => None,
    }
}

/// Finds checksum-valid ISBNs in free text (hyphens/spaces allowed) and returns them
/// as ISBN-13 digit strings in order of appearance, without duplicates.
pub fn find_isbns(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let boundary = i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '-');
        if !(chars[i].is_ascii_digit() && boundary) {
            i += 1;
            continue;
        }
        // Walk forward collecting digits (plus a trailing X), remembering where 10 and 13 digits end.
        let mut digits = String::new();
        let mut end10 = None;
        let mut end13 = None;
        let mut j = i;
        while j < chars.len() && digits.len() < 13 {
            let c = chars[j];
            if c.is_ascii_digit() || (c.eq_ignore_ascii_case(&'x') && digits.len() == 9) {
                digits.push(c.to_ascii_uppercase());
                match digits.len() {
                    10 => end10 = Some((j + 1, digits.clone())),
                    13 => end13 = Some((j + 1, digits.clone())),
                    _ => {}
                }
            } else if !((c == '-' || c == ' ') && j + 1 < chars.len() && chars[j + 1] != c) {
                break;
            }
            j += 1;
        }
        let next_is_alnum = |end: usize| chars.get(end).is_some_and(|c| c.is_ascii_alphanumeric());
        let hit = match (end13, end10) {
            (Some((e, d)), _) if isbn13_valid(&d) && !next_is_alnum(e) => Some((e, d)),
            (_, Some((e, d))) if isbn10_valid(&d) && !next_is_alnum(e) => {
                isbn10_to_13(&d).map(|d13| (e, d13))
            }
            _ => None,
        };
        if let Some((e, d13)) = hit {
            if !found.contains(&d13) {
                found.push(d13);
            }
            i = e;
        } else {
            i += 1;
        }
    }
    found
}

/// Returns true for titles that carry no information: empty, "Unknown", "Untitled",
/// "Microsoft Word - ...", document file names (.doc/.docx/.pdf), all digits, or equal
/// to the file stem when one is supplied.
pub fn is_junk_title(title: &str, stem: Option<&str>) -> bool {
    let t = title.trim();
    let lower = t.to_lowercase();
    if t.is_empty() || t.chars().all(|c| c.is_ascii_digit() || c.is_whitespace()) {
        return true;
    }
    const EXACT: [&str; 8] = [
        "unknown", "(unknown)", "untitled", "untitled document", "no title", "title", "document", "n/a",
    ];
    if EXACT.contains(&lower.as_str()) || lower.starts_with("microsoft word") || lower.starts_with("untitled") {
        return true;
    }
    const SUFFIXES: [&str; 6] = [".doc", ".docx", ".pdf", ".epub", ".indd", ".qxd"];
    if SUFFIXES.iter().any(|s| lower.ends_with(s)) {
        return true;
    }
    // Filename-like: underscores and no spaces, e.g. "hound_final".
    if t.contains('_') && !t.contains(' ') {
        return true;
    }
    stem.is_some_and(|s| normalize_key(s) == normalize_key(t))
}

/// Returns true for authors that carry no information: empty, "Unknown", "admin", etc.
pub fn is_junk_author(author: &str) -> bool {
    const JUNK: [&str; 9] = [
        "unknown", "(unknown)", "unknown author", "n/a", "none", "author", "admin", "administrator", "user",
    ];
    let lower = author.trim().to_lowercase();
    lower.is_empty() || JUNK.contains(&lower.as_str())
}

/// Lowercases and collapses every non-alphanumeric run into one space, for loose comparison.
fn normalize_key(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns the first few short, non-empty lines of the text, as a cheap title/author hint.
/// Low confidence: callers should treat it only as a hint.
pub fn title_page_guess(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.chars().count() >= 2 && l.chars().count() <= 80)
        .take(4)
        .map(String::from)
        .collect()
}

/// Splits "Name 03", "Name #3" or "Name, Book 3" into a series name and optional index.
fn parse_series_seg(seg: &str) -> (Option<String>, Option<f64>) {
    let seg = seg.trim();
    let (head, last) = match seg.rsplit_once(char::is_whitespace) {
        Some((h, l)) => (h, l),
        None => ("", seg),
    };
    let Ok(idx) = last.trim_start_matches('#').parse::<f64>() else {
        return (non_empty(seg), None);
    };
    let mut name = head.trim().trim_end_matches([',', '#']).trim();
    for w in ["book", "vol", "vol.", "volume", "no", "no.", "part"] {
        if name.to_lowercase().ends_with(&format!(" {w}")) {
            name = name[..name.len() - w.len()].trim();
        }
    }
    (non_empty(name.trim_end_matches(',')), Some(idx))
}

/// Returns the trimmed string, or None when empty.
fn non_empty(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// Splits an author string on " & " / " and " and flips "Last, First" to "First Last".
fn parse_authors(s: &str) -> Vec<String> {
    s.replace(" & ", "|")
        .replace(" and ", "|")
        .split('|')
        .filter_map(|a| {
            let a = a.trim();
            match a.split_once(',') {
                Some((last, first)) if !first.contains(',') && !first.trim().is_empty() => {
                    Some(format!("{} {}", first.trim(), last.trim()))
                }
                _ => non_empty(a),
            }
        })
        .collect()
}

/// Parses a filename stem (no extension) into title/author/series guesses. Handles
/// `Author - Title`, `Author - Series 03 - Title`, `Title (Series #3) - Author`,
/// `Author_Title`, and `[Series 03] Title - Author`, plus underscores as spaces.
pub fn parse_filename(stem: &str) -> ParsedName {
    let stem = stem.trim();
    let mut out = ParsedName::default();
    let dashed = stem.contains(" - ") || stem.contains("_-_");
    if !dashed && stem.matches('_').count() == 1 {
        let (a, t) = stem.split_once('_').unwrap_or_default();
        if a.chars().next().is_some_and(char::is_uppercase) && !t.is_empty() {
            out.authors = parse_authors(a);
            out.title = non_empty(t);
            return out;
        }
    }
    let s = stem.replace('_', " ");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");

    // Leading "[Series 03] Title - Author".
    if let Some(rest) = s.strip_prefix('[') {
        if let Some((seg, rest)) = rest.split_once(']') {
            (out.series, out.series_index) = parse_series_seg(seg);
            let parts: Vec<&str> = rest.split(" - ").collect();
            out.title = non_empty(parts[0]);
            if let Some(a) = parts.get(1) {
                out.authors = parse_authors(a);
            }
            return out;
        }
    }

    let parts: Vec<&str> = s.split(" - ").map(str::trim).collect();
    // "Title (Series #3) - Author": a parenthesised series with an index ends the first part.
    if let (Some(open), true) = (parts[0].rfind('('), parts[0].ends_with(')')) {
        let seg = &parts[0][open + 1..parts[0].len() - 1];
        let (series, idx) = parse_series_seg(seg);
        if idx.is_some() {
            out.series = series;
            out.series_index = idx;
            out.title = non_empty(&parts[0][..open]);
            if parts.len() > 1 {
                out.authors = parse_authors(&parts[1..].join(" - "));
            }
            return out;
        }
    }
    match parts.len() {
        1 => out.title = non_empty(parts[0]),
        2 => {
            out.authors = parse_authors(parts[0]);
            out.title = non_empty(parts[1]);
        }
        _ => {
            out.authors = parse_authors(parts[0]);
            let (series, idx) = parse_series_seg(parts[1]);
            if idx.is_some() {
                out.series = series;
                out.series_index = idx;
                out.title = non_empty(&parts[2..].join(" - "));
            } else {
                out.title = non_empty(&parts[1..].join(" - "));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Valid ISBN-13 and ISBN-10 (incl. X) pass; bad checksums fail.
    #[test]
    fn isbn_validation() {
        assert!(isbn13_valid("9780141034324"));
        assert!(!isbn13_valid("9780141034325"));
        assert!(isbn10_valid("0306406152"));
        assert!(isbn10_valid("080442957X"));
        assert!(!isbn10_valid("0306406153"));
        assert!(!isbn10_valid("12345"));
    }

    /// ISBN-10 converts to the matching ISBN-13.
    #[test]
    fn isbn_conversion() {
        assert_eq!(isbn10_to_13("0306406152").as_deref(), Some("9780306406157"));
        assert_eq!(isbn10_to_13("0306406153"), None);
    }

    /// Identifier strings with prefixes and hyphens classify correctly.
    #[test]
    fn classify() {
        assert_eq!(classify_isbn("urn:isbn:9780141034324"), Some(Isbn::Thirteen("9780141034324".into())));
        assert_eq!(classify_isbn("ISBN 0-8044-2957-X"), Some(Isbn::Ten("080442957X".into())));
        assert_eq!(classify_isbn("urn:uuid:123e4567-e89b-12d3-a456-426614174000"), None);
        assert_eq!(classify_isbn("9780141034325"), None);
    }

    /// Text scanning finds hyphenated/spaced ISBNs, rejects bad checksums, dedupes.
    #[test]
    fn find_in_text() {
        let t = "Copyright 1902. ISBN 978-0-14-103432-4. Also ISBN 978 0 14 103432 4 and 9780141034325 and ISBN-10: 0-8044-2957-X.";
        assert_eq!(find_isbns(t), vec!["9780141034324", "9780804429573"]);
        assert!(find_isbns("Call 555-1234 or 1234567890123").is_empty());
    }

    /// The five required filename patterns parse.
    #[test]
    fn filename_patterns() {
        let p = parse_filename("Arthur Conan Doyle - The Hound of the Baskervilles");
        assert_eq!(p.authors, vec!["Arthur Conan Doyle"]);
        assert_eq!(p.title.as_deref(), Some("The Hound of the Baskervilles"));

        let p = parse_filename("Arthur Conan Doyle - Sherlock Holmes 05 - The Hound");
        assert_eq!(p.authors, vec!["Arthur Conan Doyle"]);
        assert_eq!(p.series.as_deref(), Some("Sherlock Holmes"));
        assert_eq!(p.series_index, Some(5.0));
        assert_eq!(p.title.as_deref(), Some("The Hound"));

        let p = parse_filename("The Hound (Sherlock Holmes #5) - Arthur Conan Doyle");
        assert_eq!(p.title.as_deref(), Some("The Hound"));
        assert_eq!(p.series.as_deref(), Some("Sherlock Holmes"));
        assert_eq!(p.series_index, Some(5.0));
        assert_eq!(p.authors, vec!["Arthur Conan Doyle"]);

        let p = parse_filename("Doyle_The Hound");
        assert_eq!(p.authors, vec!["Doyle"]);
        assert_eq!(p.title.as_deref(), Some("The Hound"));
        let p = parse_filename("Arthur_Conan_Doyle_-_The_Hound");
        assert_eq!(p.authors, vec!["Arthur Conan Doyle"]);
        assert_eq!(p.title.as_deref(), Some("The Hound"));

        let p = parse_filename("[Sherlock Holmes 05] The Hound - Arthur Conan Doyle");
        assert_eq!(p.series.as_deref(), Some("Sherlock Holmes"));
        assert_eq!(p.series_index, Some(5.0));
        assert_eq!(p.title.as_deref(), Some("The Hound"));
        assert_eq!(p.authors, vec!["Arthur Conan Doyle"]);
    }

    /// A bare lowercase stem is a title, not an author/title pair.
    #[test]
    fn filename_plain() {
        let p = parse_filename("hound_final");
        assert!(p.authors.is_empty());
        assert_eq!(p.title.as_deref(), Some("hound final"));
    }

    /// Junk titles and authors are flagged; real ones are not.
    #[test]
    fn junk_detection() {
        for t in ["", "Unknown", "Untitled", "Microsoft Word - hound_final.doc", "report.docx", "x.pdf", "12345", "hound_final"] {
            assert!(is_junk_title(t, None), "{t}");
        }
        assert!(is_junk_title("hound_final", Some("hound_final")));
        assert!(is_junk_title("hound final", Some("hound_final")));
        assert!(!is_junk_title("The Hound of the Baskervilles", Some("hound_final")));
        assert!(is_junk_author("Unknown"));
        assert!(is_junk_author("  "));
        assert!(!is_junk_author("Arthur Conan Doyle"));
    }

    /// Title page guess returns the first short lines.
    #[test]
    fn title_guess() {
        let g = title_page_guess("\nThe Hound\n\nby Doyle\nthree\nfour\nfive");
        assert_eq!(g, vec!["The Hound", "by Doyle", "three", "four"]);
    }
}
