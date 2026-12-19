//! PDF writer: sets Info dict Title/Author/Subject/Keywords and XMP.

use super::epub::xml_escape;
use crate::model::BookMeta;
use anyhow::{anyhow, Context, Result};
use lopdf::{Dictionary, Document, Object, Stream, StringFormat};
use std::path::Path;

/// Encodes text as a PDF string object: literal when ASCII, else UTF-16BE with BOM.
fn pdf_string(s: &str) -> Object {
    if s.is_ascii() {
        Object::String(s.as_bytes().to_vec(), StringFormat::Literal)
    } else {
        let mut b = vec![0xFE, 0xFF];
        for u in s.encode_utf16() {
            b.extend_from_slice(&u.to_be_bytes());
        }
        Object::String(b, StringFormat::Hexadecimal)
    }
}

/// Formats a series index without a trailing ".0".
fn fmt_index(i: f64) -> String {
    if i.fract() == 0.0 {
        format!("{}", i as i64)
    } else {
        format!("{i}")
    }
}

/// Builds the Keywords value: existing keywords minus old `series:`/`isbn:` entries, plus new ones.
fn build_keywords(existing: Option<&str>, meta: &BookMeta) -> Option<String> {
    let mut parts: Vec<String> = existing
        .unwrap_or("")
        .split([',', ';'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut changed = false;
    if let Some(s) = meta.series.as_deref().filter(|s| !s.trim().is_empty()) {
        parts.retain(|p| !p.to_lowercase().starts_with("series:"));
        parts.push(match meta.series_index {
            Some(i) => format!("series: {s} #{}", fmt_index(i)),
            None => format!("series: {s}"),
        });
        changed = true;
    }
    if let Some(i) = meta.isbn13.as_ref().or(meta.isbn10.as_ref()) {
        parts.retain(|p| !p.to_lowercase().starts_with("isbn:"));
        parts.push(format!("isbn: {i}"));
        changed = true;
    }
    changed.then(|| parts.join(", "))
}

/// Generates an XMP packet containing the fields we have values for.
fn build_xmp(meta: &BookMeta) -> String {
    let mut body = String::new();
    if let Some(t) = meta.title.as_deref().filter(|s| !s.is_empty()) {
        body.push_str(&format!(
            "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>",
            xml_escape(t)
        ));
    }
    if !meta.authors.is_empty() {
        body.push_str("<dc:creator><rdf:Seq>");
        for a in &meta.authors {
            body.push_str(&format!("<rdf:li>{}</rdf:li>", xml_escape(a)));
        }
        body.push_str("</rdf:Seq></dc:creator>");
    }
    if let Some(d) = meta.description.as_deref().filter(|s| !s.is_empty()) {
        body.push_str(&format!(
            "<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>",
            xml_escape(d)
        ));
    }
    if let Some(s) = meta.series.as_deref().filter(|s| !s.is_empty()) {
        body.push_str(&format!("<calibre:series rdf:parseType=\"Resource\"><rdf:value>{}</rdf:value>", xml_escape(s)));
        if let Some(i) = meta.series_index {
            body.push_str(&format!("<calibreSI:series_index>{}</calibreSI:series_index>", fmt_index(i)));
        }
        body.push_str("</calibre:series>");
    }
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
xmlns:calibre=\"http://calibre-ebook.com/xmp-namespace\" \
xmlns:calibreSI=\"http://calibre-ebook.com/xmp-namespace-series-index\">{body}</rdf:Description>\
</rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>"
    )
}

/// Returns a mutable Info dictionary, creating one (and the trailer entry) when absent.
fn info_dict_mut(doc: &mut Document) -> Result<&mut Dictionary> {
    enum Slot {
        Ref(lopdf::ObjectId),
        Direct,
        Missing,
    }
    let slot = match doc.trailer.get(b"Info") {
        Ok(Object::Reference(id)) => Slot::Ref(*id),
        Ok(Object::Dictionary(_)) => Slot::Direct,
        _ => Slot::Missing,
    };
    match slot {
        Slot::Ref(id) => doc.get_object_mut(id)?.as_dict_mut().map_err(|e| anyhow!("Info is not a dictionary: {e}")),
        Slot::Direct => doc.trailer.get_mut(b"Info")?.as_dict_mut().map_err(|e| anyhow!("{e}")),
        Slot::Missing => {
            let id = doc.add_object(Dictionary::new());
            doc.trailer.set("Info", Object::Reference(id));
            doc.get_object_mut(id)?.as_dict_mut().map_err(|e| anyhow!("{e}"))
        }
    }
}

/// Writes `meta` into the PDF at `path` (Info dict plus XMP stream), saving to a temp file then renaming.
pub fn write_pdf(path: &Path, meta: &BookMeta) -> Result<()> {
    let mut doc = Document::load(path).with_context(|| format!("reading PDF {}", path.display()))?;

    let existing_kw = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| doc.dereference(o).ok())
        .and_then(|(_, o)| o.as_dict().ok())
        .and_then(|d| d.get(b"Keywords").ok())
        .and_then(|o| o.as_str().ok())
        .map(crate::extract::pdf::decode_pdf_string);
    let keywords = build_keywords(existing_kw.as_deref(), meta);

    let info = info_dict_mut(&mut doc)?;
    if let Some(t) = meta.title.as_deref().filter(|s| !s.trim().is_empty()) {
        info.set("Title", pdf_string(t));
    }
    if !meta.authors.is_empty() {
        info.set("Author", pdf_string(&meta.authors.join(", ")));
    }
    if let Some(d) = meta.description.as_deref().filter(|s| !s.trim().is_empty()) {
        info.set("Subject", pdf_string(d));
    }
    if let Some(k) = keywords {
        info.set("Keywords", pdf_string(&k));
    }

    let xmp = build_xmp(meta).into_bytes();
    let mut sdict = Dictionary::new();
    sdict.set("Type", "Metadata");
    sdict.set("Subtype", "XML");
    let existing_id = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"Metadata").ok())
        .and_then(|o| o.as_reference().ok());
    match existing_id {
        Some(id) => {
            doc.set_object(id, Object::Stream(Stream::new(sdict, xmp)));
        }
        None => {
            let id = doc.add_object(Object::Stream(Stream::new(sdict, xmp)));
            let root = doc.trailer.get(b"Root")?.as_reference()?;
            doc.get_object_mut(root)?.as_dict_mut()?.set("Metadata", Object::Reference(id));
        }
    }

    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let tmp = tempfile::NamedTempFile::new_in(dir).context("creating temp file")?;
    doc.save_to(&mut std::io::BufWriter::new(tmp.as_file())).context("saving PDF")?;
    tmp.persist(path).map_err(|e| anyhow!("replacing {}: {}", path.display(), e.error))?;
    Ok(())
}
