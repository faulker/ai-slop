//! EPUB extraction: container.xml and OPF parsing (incl. calibre series and EPUB3 collections) plus text of the first spine documents.

use super::heuristics::{classify_isbn, isbn10_to_13, Isbn};
use super::Extracted;
use crate::model::{BookMeta, Source};
use anyhow::{anyhow, Context, Result};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

/// Number of spine documents whose text is extracted.
const SPINE_DOCS: usize = 10;
/// Confidence assigned to embedded EPUB fields.
const EMBEDDED_CONF: f32 = 0.8;

/// Accumulates OPF content while the XML is streamed.
#[derive(Default)]
struct OpfState {
    meta: BookMeta,
    manifest: HashMap<String, String>,
    spine: Vec<String>,
    calibre_series: Option<String>,
    calibre_index: Option<f64>,
    collections: Vec<(Option<String>, String)>,
    positions: HashMap<String, f64>,
}

impl OpfState {
    /// Applies one finished element (local name, attributes, text) to the state.
    fn handle(&mut self, name: &str, attrs: &HashMap<String, String>, text: &str) {
        let text = text.trim();
        let attr = |k: &str| {
            attrs
                .iter()
                .find(|(key, _)| key.as_str() == k || key.ends_with(&format!(":{k}")))
                .map(|(_, v)| v.as_str())
        };
        match name {
            "item" => {
                if let (Some(id), Some(href)) = (attr("id"), attr("href")) {
                    self.manifest.insert(id.to_string(), href.to_string());
                }
            }
            "itemref" => {
                if let Some(idref) = attr("idref") {
                    self.spine.push(idref.to_string());
                }
            }
            "title" if self.meta.title.is_none() && !text.is_empty() => self.meta.title = Some(squash(text)),
            "creator" if !text.is_empty() && attr("role").is_none_or(|r| r == "aut") => {
                self.meta.authors.push(squash(text));
            }
            "language" if self.meta.language.is_none() && !text.is_empty() => self.meta.language = Some(text.to_string()),
            "publisher" if self.meta.publisher.is_none() && !text.is_empty() => self.meta.publisher = Some(squash(text)),
            "date" if self.meta.date.is_none() && !text.is_empty() => self.meta.date = Some(text.to_string()),
            "description" if self.meta.description.is_none() && !text.is_empty() => {
                let plain = html_to_text(text);
                if !plain.is_empty() {
                    self.meta.description = Some(plain);
                }
            }
            "identifier" => match classify_isbn(text) {
                Some(Isbn::Thirteen(d)) => self.meta.isbn13 = self.meta.isbn13.take().or(Some(d)),
                Some(Isbn::Ten(d)) => self.meta.isbn10 = self.meta.isbn10.take().or(Some(d)),
                None => {}
            },
            "meta" => self.handle_meta(&attr("name"), &attr("content"), &attr("property"), &attr("id"), &attr("refines"), text),
            _ => {}
        }
    }

    /// Handles `<meta>` elements: calibre series tags and EPUB3 collection properties.
    fn handle_meta(
        &mut self,
        name: &Option<&str>,
        content: &Option<&str>,
        property: &Option<&str>,
        id: &Option<&str>,
        refines: &Option<&str>,
        text: &str,
    ) {
        match (name, content) {
            (Some("calibre:series"), Some(c)) if !c.trim().is_empty() => self.calibre_series = Some(squash(c)),
            (Some("calibre:series_index"), Some(c)) => self.calibre_index = c.trim().parse().ok(),
            _ => {}
        }
        match property {
            Some("belongs-to-collection") if !text.is_empty() => {
                self.collections.push((id.map(String::from), squash(text)));
            }
            Some("group-position") => {
                if let (Some(r), Ok(v)) = (refines, text.parse::<f64>()) {
                    self.positions.insert(r.trim_start_matches('#').to_string(), v);
                }
            }
            _ => {}
        }
    }

    /// Resolves series fields: calibre tags win, else the first EPUB3 collection.
    fn finish(&mut self) {
        if let Some(s) = self.calibre_series.take() {
            self.meta.series = Some(s);
            self.meta.series_index = self.calibre_index;
        } else if let Some((id, name)) = self.collections.first() {
            self.meta.series = Some(name.clone());
            self.meta.series_index = id.as_ref().and_then(|i| self.positions.get(i)).copied();
        }
        if self.meta.isbn13.is_none() {
            self.meta.isbn13 = self.meta.isbn10.as_deref().and_then(isbn10_to_13);
        }
    }
}

/// Collapses runs of whitespace into single spaces.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Collects an element's attributes into a map keyed by qualified name (e.g. "opf:scheme").
fn attrs_of(e: &BytesStart) -> HashMap<String, String> {
    e.attributes()
        .flatten()
        .map(|a| {
            (
                String::from_utf8_lossy(a.key.as_ref()).to_string(),
                a.unescape_value().map(|v| v.to_string()).unwrap_or_default(),
            )
        })
        .collect()
}

/// Streams the OPF XML into an [`OpfState`].
fn parse_opf(xml: &str) -> Result<OpfState> {
    let mut reader = Reader::from_str(xml);
    let mut st = OpfState::default();
    let mut cur: Option<(String, HashMap<String, String>)> = None;
    let mut text = String::new();
    loop {
        match reader.read_event().context("invalid OPF XML")? {
            Event::Start(e) => {
                cur = Some((String::from_utf8_lossy(e.local_name().as_ref()).to_string(), attrs_of(&e)));
                text.clear();
            }
            Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                st.handle(&name, &attrs_of(&e), "");
            }
            Event::Text(t) => text.push_str(&t.unescape().unwrap_or_default()),
            Event::CData(c) => text.push_str(&String::from_utf8_lossy(&c)),
            Event::End(_) => {
                if let Some((name, attrs)) = cur.take() {
                    st.handle(&name, &attrs, &text);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    st.finish();
    Ok(st)
}

/// Decodes an entity name (without & and ;) such as `amp`, `#39` or `#x2019`.
pub fn decode_entity(name: &str) -> Option<String> {
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => {
            let num = name.strip_prefix('#')?;
            let code = match num.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => num.parse().ok()?,
            };
            char::from_u32(code)?
        }
    };
    Some(c.to_string())
}

/// Converts HTML/XHTML to plain text: tags stripped, block tags become newlines,
/// script/style dropped, basic entities decoded, whitespace collapsed per line.
pub fn html_to_text(html: &str) -> String {
    const BLOCKS: [&str; 15] = [
        "p", "div", "br", "h1", "h2", "h3", "h4", "h5", "h6", "li", "tr", "blockquote", "section", "title", "hr",
    ];
    let mut out = String::new();
    let mut rest = html;
    while let Some(pos) = rest.find(['<', '&']) {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        if let Some(tag_body) = rest.strip_prefix('<') {
            if let Some(after) = tag_body.strip_prefix("!--") {
                rest = after.find("-->").map_or("", |e| &after[e + 3..]);
                continue;
            }
            let Some(end) = tag_body.find('>') else { break };
            let tag = &tag_body[..end];
            let name = tag
                .trim_start_matches('/')
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_lowercase();
            rest = &tag_body[end + 1..];
            if (name == "script" || name == "style") && !tag.starts_with('/') && !tag.ends_with('/') {
                let close = format!("</{name}");
                rest = rest.to_lowercase().find(&close).map_or("", |p| &rest[p..]);
            }
            if BLOCKS.contains(&name.as_str()) {
                out.push('\n');
            }
        } else {
            let semi = rest.find(';').filter(|s| *s <= 10);
            match semi.and_then(|s| decode_entity(&rest[1..s]).map(|d| (s, d))) {
                Some((s, d)) => {
                    out.push_str(&d);
                    rest = &rest[s + 1..];
                }
                None => {
                    out.push('&');
                    rest = &rest[1..];
                }
            }
        }
    }
    out.push_str(rest);
    out.lines().map(squash).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Reads a zip entry as a UTF-8 string.
fn read_entry<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Result<String> {
    let mut f = zip.by_name(name).with_context(|| format!("missing entry {name}"))?;
    let mut s = String::new();
    f.read_to_string(&mut s).with_context(|| format!("reading {name}"))?;
    Ok(s)
}

/// Decodes %XX sequences in a manifest href.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Extracts embedded metadata and front-matter text from an EPUB file.
pub fn extract_epub(path: &Path) -> Result<Extracted> {
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut zip = zip::ZipArchive::new(file).context("not a valid zip/EPUB")?;

    let container = read_entry(&mut zip, "META-INF/container.xml")?;
    let opf_path = {
        let mut reader = Reader::from_str(&container);
        let mut found = None;
        loop {
            match reader.read_event().context("invalid container.xml")? {
                Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"rootfile" => {
                    found = attrs_of(&e).get("full-path").cloned();
                    break;
                }
                Event::Eof => break,
                _ => {}
            }
        }
        found.ok_or_else(|| anyhow!("container.xml has no rootfile"))?
    };

    let opf = read_entry(&mut zip, &opf_path)?;
    let st = parse_opf(&opf)?;
    let opf_dir = opf_path.rsplit_once('/').map_or("", |(d, _)| d);

    let mut text = String::new();
    for idref in st.spine.iter().take(SPINE_DOCS) {
        let Some(href) = st.manifest.get(idref) else { continue };
        let href = percent_decode(href.split('#').next().unwrap_or(href));
        let entry = if opf_dir.is_empty() { href } else { format!("{opf_dir}/{href}") };
        if let Ok(html) = read_entry(&mut zip, &entry) {
            text.push_str(&html_to_text(&html));
            text.push('\n');
        }
    }

    let mut meta = st.meta;
    for (field, present) in [
        ("title", meta.title.is_some()),
        ("authors", !meta.authors.is_empty()),
        ("series", meta.series.is_some()),
        ("series_index", meta.series_index.is_some()),
        ("publisher", meta.publisher.is_some()),
        ("date", meta.date.is_some()),
        ("description", meta.description.is_some()),
        ("isbn10", meta.isbn10.is_some()),
        ("isbn13", meta.isbn13.is_some()),
        ("language", meta.language.is_some()),
    ] {
        if present {
            meta.set_provenance(field, Source::Embedded, EMBEDDED_CONF);
        }
    }
    Ok(Extracted { meta, text, page_count_hint: Some(st.spine.len()), keywords: None })
}
