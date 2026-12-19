//! PDF extraction: Info dict and XMP metadata plus text of the first pages.

use super::heuristics::{classify_isbn, is_junk_author, is_junk_title, Isbn};
use super::Extracted;
use crate::model::{BookMeta, Source};
use anyhow::{Context, Result};
use lopdf::{Document, Object};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::path::Path;

/// Number of pages whose text is extracted.
const TEXT_PAGES: usize = 10;
/// Confidence assigned to embedded PDF fields.
const EMBEDDED_CONF: f32 = 0.8;

/// PDFDocEncoding for bytes 0x80..=0x9E (the rest of Latin-1 maps directly).
const PDFDOC_80: [char; 31] = [
    '\u{2022}', '\u{2020}', '\u{2021}', '\u{2026}', '\u{2014}', '\u{2013}', '\u{192}', '\u{2044}', '\u{2039}',
    '\u{203A}', '\u{2212}', '\u{2030}', '\u{201E}', '\u{201C}', '\u{201D}', '\u{2018}', '\u{2019}', '\u{201A}',
    '\u{2122}', '\u{FB01}', '\u{FB02}', '\u{141}', '\u{152}', '\u{160}', '\u{178}', '\u{17D}', '\u{131}',
    '\u{142}', '\u{153}', '\u{161}', '\u{17E}',
];

/// Decodes a PDF text string: UTF-16BE/LE with BOM, UTF-8 with BOM, else PDFDocEncoding.
pub fn decode_pdf_string(bytes: &[u8]) -> String {
    let utf16 = |data: &[u8], be: bool| {
        let units: Vec<u16> = data
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    let s = match bytes {
        [0xFE, 0xFF, rest @ ..] => utf16(rest, true),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).to_string(),
        _ => bytes
            .iter()
            .map(|&b| match b {
                0x80..=0x9E => PDFDOC_80[(b - 0x80) as usize],
                0xA0 => '\u{20AC}',
                _ => b as char,
            })
            .collect(),
    };
    s.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string()
}

/// Reads a string value from an Info dict entry, following references.
fn info_string(doc: &Document, dict: &lopdf::Dictionary, key: &[u8]) -> Option<String> {
    let obj = dict.get(key).ok()?;
    let (_, obj) = doc.dereference(obj).ok()?;
    let s = decode_pdf_string(obj.as_str().ok()?);
    (!s.is_empty()).then_some(s)
}

/// Pulls dc:title and dc:creator values out of an XMP packet.
fn parse_xmp(xml: &str) -> (Option<String>, Vec<String>) {
    let mut reader = Reader::from_str(xml);
    let (mut title, mut creators) = (None, Vec::new());
    let mut in_field: Option<String> = None;
    let mut in_li = false;
    let mut buf = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match name.as_str() {
                    "dc:title" | "dc:creator" => in_field = Some(name),
                    "rdf:li" if in_field.is_some() => {
                        in_li = true;
                        buf.clear();
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) if in_li => buf.push_str(&t.unescape().unwrap_or_default()),
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "rdf:li" && in_li {
                    in_li = false;
                    let v = buf.trim().to_string();
                    if !v.is_empty() {
                        match in_field.as_deref() {
                            Some("dc:title") if title.is_none() => title = Some(v),
                            Some("dc:creator") => creators.push(v),
                            _ => {}
                        }
                    }
                } else if name == "dc:title" || name == "dc:creator" {
                    in_field = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    (title, creators)
}

/// Pulls the calibre series name (`calibre:series/rdf:value`) and index (`calibreSI:series_index`)
/// out of an XMP packet, as written by `writer::pdf`.
fn parse_xmp_series(xml: &str) -> (Option<String>, Option<f64>) {
    let mut reader = Reader::from_str(xml);
    let (mut series, mut index) = (None, None);
    let mut in_series = false;
    let mut current: Option<&'static str> = None;
    let mut buf = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"calibre:series" => in_series = true,
                b"rdf:value" if in_series => {
                    current = Some("value");
                    buf.clear();
                }
                b"calibreSI:series_index" if in_series => {
                    current = Some("index");
                    buf.clear();
                }
                _ => {}
            },
            Ok(Event::Text(t)) if current.is_some() => buf.push_str(&t.unescape().unwrap_or_default()),
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"calibre:series" => in_series = false,
                b"rdf:value" | b"calibreSI:series_index" if current.is_some() => {
                    let v = buf.trim();
                    match current.take() {
                        Some("value") if !v.is_empty() => series = Some(v.to_string()),
                        Some("index") => index = v.parse::<f64>().ok(),
                        _ => {}
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    (series, index)
}

/// Keyword-encoded metadata written by `writer::pdf`: `series: <name> #<index>` and `isbn: <isbn>`.
#[derive(Debug, Default, PartialEq)]
struct KeywordMeta {
    series: Option<String>,
    series_index: Option<f64>,
    isbn: Option<String>,
}

/// Parses `series:` and `isbn:` entries from a comma/semicolon separated Keywords string.
fn parse_keywords(kw: &str) -> KeywordMeta {
    let mut out = KeywordMeta::default();
    for part in kw.split([',', ';']).map(str::trim) {
        let tagged = |tag: &str| {
            part.get(..tag.len()).filter(|p| p.eq_ignore_ascii_case(tag)).map(|_| part[tag.len()..].trim())
        };
        if let Some(rest) = tagged("series:") {
            let (name, idx) = match rest.rsplit_once(" #").map(|(n, i)| (n.trim(), i.trim().parse::<f64>())) {
                Some((n, Ok(i))) => (n, Some(i)),
                _ => (rest, None),
            };
            if !name.is_empty() {
                out.series = Some(name.to_string());
                out.series_index = idx;
            }
        } else if let Some(rest) = tagged("isbn:") {
            out.isbn = Some(rest.to_string());
        }
    }
    out
}

/// Splits an Author string on ';' and " & " into individual names.
fn split_authors(s: &str) -> Vec<String> {
    s.replace(" & ", ";")
        .split(';')
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect()
}

/// Reads the catalog's XMP Metadata stream, if present, as text.
fn xmp_packet(doc: &Document) -> Option<String> {
    let catalog = doc.catalog().ok()?;
    let (_, obj) = doc.dereference(catalog.get(b"Metadata").ok()?).ok()?;
    let Object::Stream(stream) = obj else { return None };
    let bytes = stream.decompressed_content().unwrap_or_else(|_| stream.content.clone());
    Some(String::from_utf8_lossy(&bytes).to_string())
}

/// Fallback text extraction that reads show-text operators (Tj, TJ, ', ") directly.
/// lopdf's `extract_text` ignores `'` and `"`, so pages using them would otherwise come back empty.
/// Strings are decoded as PDFDocEncoding, which is right for simple Latin fonts only.
fn raw_page_text(doc: &Document, page: lopdf::ObjectId) -> String {
    let Ok(bytes) = doc.get_page_content(page) else { return String::new() };
    let Ok(content) = lopdf::content::Content::decode(&bytes) else { return String::new() };
    let mut out = String::new();
    for op in content.operations {
        match op.operator.as_str() {
            "Tj" | "'" | "\"" | "TJ" => {
                if matches!(op.operator.as_str(), "'" | "\"") && !out.ends_with('\n') {
                    out.push('\n');
                }
                for o in &op.operands {
                    match o {
                        Object::String(b, _) => out.push_str(&decode_pdf_string(b)),
                        Object::Array(items) => {
                            for it in items {
                                if let Object::String(b, _) = it {
                                    out.push_str(&decode_pdf_string(b));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            "T*" | "Td" | "TD" | "ET" if !out.ends_with('\n') => out.push('\n'),
            _ => {}
        }
    }
    out
}

/// Extracts Info dict and XMP metadata plus text of the first pages from a PDF.
/// Pages whose text cannot be extracted are skipped. `text.len()` tells Step 3 whether OCR is needed.
pub fn extract_pdf(path: &Path) -> Result<Extracted> {
    let doc = Document::load(path).with_context(|| format!("reading PDF {}", path.display()))?;
    let mut meta = BookMeta::default();
    let mut keywords = None;

    if let Some(info) = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| doc.dereference(o).ok())
        .and_then(|(_, o)| o.as_dict().ok())
    {
        meta.title = info_string(&doc, info, b"Title");
        if let Some(a) = info_string(&doc, info, b"Author") {
            meta.authors = split_authors(&a);
        }
        meta.description = info_string(&doc, info, b"Subject");
        keywords = info_string(&doc, info, b"Keywords");
    }

    // Series and ISBN: Keywords first (`series: Name #5`, `isbn: ...`), XMP calibre series as fallback.
    if let Some(k) = keywords.as_deref().map(parse_keywords) {
        meta.series = k.series;
        meta.series_index = k.series_index;
        match k.isbn.as_deref().and_then(classify_isbn) {
            Some(Isbn::Thirteen(d)) => meta.isbn13 = Some(d),
            Some(Isbn::Ten(d)) => meta.isbn10 = Some(d),
            None => {}
        }
    }

    if let Some(xmp) = xmp_packet(&doc) {
        let (xt, xa) = parse_xmp(&xmp);
        if meta.title.as_deref().is_none_or(|t| is_junk_title(t, None)) && xt.is_some() {
            meta.title = xt;
        }
        if meta.authors.iter().all(|a| is_junk_author(a)) && !xa.is_empty() {
            meta.authors = xa;
        }
        if meta.series.is_none() {
            (meta.series, meta.series_index) = parse_xmp_series(&xmp);
        }
    }
    if meta.series.is_none() {
        meta.series_index = None;
    }

    for (field, present) in [
        ("title", meta.title.is_some()),
        ("authors", !meta.authors.is_empty()),
        ("description", meta.description.is_some()),
        ("series", meta.series.is_some()),
        ("series_index", meta.series_index.is_some()),
        ("isbn13", meta.isbn13.is_some()),
        ("isbn10", meta.isbn10.is_some()),
    ] {
        if present {
            meta.set_provenance(field, Source::Embedded, EMBEDDED_CONF);
        }
    }

    let pages = doc.get_pages();
    let mut text = String::new();
    for (num, id) in pages.iter().take(TEXT_PAGES) {
        let t = match doc.extract_text(&[*num]) {
            Ok(t) if !t.trim().is_empty() => t,
            _ => raw_page_text(&doc, *id),
        };
        text.push_str(&t);
        text.push('\n');
    }
    Ok(Extracted { meta, text, page_count_hint: Some(pages.len()), keywords })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UTF-16BE with BOM, PDFDocEncoding specials and plain ASCII decode correctly.
    #[test]
    fn string_decoding() {
        let mut be = vec![0xFE, 0xFF];
        for u in "Caf\u{e9} \u{4e2d}".encode_utf16() {
            be.extend(u.to_be_bytes());
        }
        assert_eq!(decode_pdf_string(&be), "Caf\u{e9} \u{4e2d}");
        assert_eq!(decode_pdf_string(b"Plain"), "Plain");
        assert_eq!(decode_pdf_string(&[b'A', 0x84, b'B']), "A\u{2014}B");
    }

    /// XMP title and creators parse from rdf:Alt / rdf:Seq lists.
    #[test]
    fn xmp_parsing() {
        let x = r#"<x><dc:title><rdf:Alt><rdf:li xml:lang="x-default">The &amp; Book</rdf:li></rdf:Alt></dc:title>
<dc:creator><rdf:Seq><rdf:li>A One</rdf:li><rdf:li>B Two</rdf:li></rdf:Seq></dc:creator></x>"#;
        let (t, c) = parse_xmp(x);
        assert_eq!(t.as_deref(), Some("The & Book"));
        assert_eq!(c, vec!["A One", "B Two"]);
    }

    /// calibre series name and index parse from the XMP layout the PDF writer emits.
    #[test]
    fn xmp_series_parsing() {
        let x = r#"<rdf:Description><calibre:series rdf:parseType="Resource"><rdf:value>Sherlock &amp; Co</rdf:value>
<calibreSI:series_index>2.5</calibreSI:series_index></calibre:series></rdf:Description>"#;
        assert_eq!(parse_xmp_series(x), (Some("Sherlock & Co".into()), Some(2.5)));
        assert_eq!(parse_xmp_series("<x><rdf:value>Not series</rdf:value></x>"), (None, None));
    }

    /// `series:` and `isbn:` keyword entries parse, with and without an index.
    #[test]
    fn keyword_parsing() {
        let k = parse_keywords("mystery, series: Sherlock Holmes #5, isbn: 9780141034324");
        assert_eq!(k.series.as_deref(), Some("Sherlock Holmes"));
        assert_eq!(k.series_index, Some(5.0));
        assert_eq!(k.isbn.as_deref(), Some("9780141034324"));
        let k = parse_keywords("Series: Discworld");
        assert_eq!((k.series.as_deref(), k.series_index), (Some("Discworld"), None));
        assert_eq!(parse_keywords("fiction"), KeywordMeta::default());
    }
}
