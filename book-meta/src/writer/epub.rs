//! EPUB writer: rewrites the OPF inside the zip, preserving all other entries and keeping mimetype first and stored.

use crate::extract::heuristics::classify_isbn;
use crate::model::BookMeta;
use anyhow::{anyhow, bail, Context, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// One child element of `<metadata>`: its byte span and what it is.
struct Child {
    start: usize,
    end: usize,
    local: String,
    attrs: Vec<(String, String)>,
    text: String,
}

impl Child {
    /// Returns an attribute value by qualified or local name.
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name || k.rsplit(':').next() == Some(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Byte layout of an OPF `<metadata>` block.
struct MetadataLayout {
    children: Vec<Child>,
    /// Byte offset of the `</metadata>` closing tag.
    close_start: usize,
    /// `unique-identifier` attribute of `<package>`.
    unique_id: Option<String>,
    /// `version` attribute of `<package>`.
    version: String,
}

/// Escapes text for use in XML character data and attribute values.
pub fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Formats a series index without a trailing ".0" (5.0 becomes "5", 2.5 stays "2.5").
fn fmt_index(i: f64) -> String {
    if i.fract() == 0.0 {
        format!("{}", i as i64)
    } else {
        format!("{i}")
    }
}

/// Scans the OPF and records the span of every direct child of `<metadata>`.
fn scan_metadata(xml: &str) -> Result<MetadataLayout> {
    let mut reader = Reader::from_str(xml);
    let mut depth = 0usize;
    let mut in_meta = false;
    let mut children = Vec::new();
    let mut cur: Option<Child> = None;
    let (mut unique_id, mut version) = (None, String::new());
    let mut close_start = None;
    loop {
        let before = reader.buffer_position() as usize;
        let ev = reader.read_event().context("invalid OPF XML")?;
        let after = reader.buffer_position() as usize;
        match ev {
            Event::Start(e) => {
                let local = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if local == "package" && depth == 0 {
                    for a in e.attributes().flatten() {
                        let v = a.unescape_value().map(|v| v.to_string()).unwrap_or_default();
                        match a.key.as_ref() {
                            b"unique-identifier" => unique_id = Some(v),
                            b"version" => version = v,
                            _ => {}
                        }
                    }
                }
                if in_meta && depth == 2 {
                    cur = Some(Child { start: before, end: after, local, attrs: attrs(&e), text: String::new() });
                } else if local == "metadata" && depth == 1 {
                    in_meta = true;
                }
                depth += 1;
            }
            Event::Empty(e) => {
                if in_meta && depth == 2 {
                    let local = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                    children.push(Child { start: before, end: after, local, attrs: attrs(&e), text: String::new() });
                } else if e.local_name().as_ref() == b"metadata" && depth == 1 {
                    bail!("OPF <metadata> element is empty and self-closed; cannot add fields");
                }
            }
            Event::Text(t) => {
                if let Some(c) = cur.as_mut() {
                    c.text.push_str(&t.unescape().unwrap_or_default());
                }
            }
            Event::End(_) => {
                depth -= 1;
                if in_meta && depth == 2 {
                    if let Some(mut c) = cur.take() {
                        c.end = after;
                        children.push(c);
                    }
                } else if in_meta && depth == 1 {
                    close_start = Some(before);
                    in_meta = false;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(MetadataLayout {
        children,
        close_start: close_start.ok_or_else(|| anyhow!("OPF has no <metadata> element"))?,
        unique_id,
        version,
    })
}

/// Collects an element's attributes as (qualified name, value) pairs.
fn attrs(e: &quick_xml::events::BytesStart) -> Vec<(String, String)> {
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

/// Rewrites the OPF XML text, replacing the metadata fields that `meta` has values for.
pub fn rewrite_opf(xml: &str, meta: &BookMeta) -> Result<String> {
    if !xml.contains("xmlns:dc=") {
        bail!("OPF does not declare the dc namespace prefix");
    }
    let layout = scan_metadata(xml)?;
    let v3 = layout.version.starts_with('3');
    let has_opf_ns = xml.contains("xmlns:opf=");
    let isbn = meta.isbn13.clone().or_else(|| meta.isbn10.clone());
    let series = meta.series.as_deref().filter(|s| !s.trim().is_empty());
    let nonempty = |o: &Option<String>| o.as_deref().is_some_and(|s| !s.trim().is_empty());

    // Ids of EPUB3 collection metas that get removed, so their refinements go too.
    let removed_collection_ids: Vec<String> = if series.is_some() {
        layout
            .children
            .iter()
            .filter(|c| c.attr("property") == Some("belongs-to-collection"))
            .filter_map(|c| c.attr("id").map(String::from))
            .collect()
    } else {
        Vec::new()
    };

    let remove = |c: &Child| -> bool {
        match c.local.as_str() {
            "title" => nonempty(&meta.title),
            "creator" => !meta.authors.is_empty(),
            "language" => nonempty(&meta.language),
            "publisher" => nonempty(&meta.publisher),
            "date" => nonempty(&meta.date),
            "description" => nonempty(&meta.description),
            "identifier" => {
                isbn.is_some()
                    && classify_isbn(&c.text).is_some()
                    && c.attr("id").is_none_or(|id| Some(id) != layout.unique_id.as_deref())
            }
            "meta" if series.is_some() => {
                matches!(c.attr("name"), Some("calibre:series" | "calibre:series_index"))
                    || c.attr("property") == Some("belongs-to-collection")
                    || c.attr("refines").is_some_and(|r| {
                        removed_collection_ids.iter().any(|id| r.trim_start_matches('#') == id)
                    })
            }
            _ => false,
        }
    };

    let mut add = String::new();
    if let Some(t) = meta.title.as_deref().filter(|s| !s.trim().is_empty()) {
        add.push_str(&format!("<dc:title>{}</dc:title>", xml_escape(t)));
    }
    for (i, a) in meta.authors.iter().enumerate() {
        if has_opf_ns {
            add.push_str(&format!("<dc:creator opf:role=\"aut\">{}</dc:creator>", xml_escape(a)));
        } else if v3 {
            add.push_str(&format!(
                "<dc:creator id=\"bm-creator{i}\">{}</dc:creator><meta refines=\"#bm-creator{i}\" property=\"role\" scheme=\"marc:relators\">aut</meta>",
                xml_escape(a)
            ));
        } else {
            add.push_str(&format!("<dc:creator>{}</dc:creator>", xml_escape(a)));
        }
    }
    for (tag, val) in [
        ("language", &meta.language),
        ("publisher", &meta.publisher),
        ("date", &meta.date),
        ("description", &meta.description),
    ] {
        if let Some(v) = val.as_deref().filter(|s| !s.trim().is_empty()) {
            add.push_str(&format!("<dc:{tag}>{}</dc:{tag}>", xml_escape(v)));
        }
    }
    if let Some(i) = &isbn {
        add.push_str(&format!("<dc:identifier>urn:isbn:{}</dc:identifier>", xml_escape(i)));
    }
    if let Some(s) = series {
        let name = xml_escape(s);
        add.push_str(&format!("<meta name=\"calibre:series\" content=\"{name}\"/>"));
        if let Some(i) = meta.series_index {
            add.push_str(&format!("<meta name=\"calibre:series_index\" content=\"{}\"/>", fmt_index(i)));
        }
        if v3 {
            add.push_str(&format!(
                "<meta property=\"belongs-to-collection\" id=\"bm-series\">{name}</meta><meta refines=\"#bm-series\" property=\"collection-type\">series</meta>"
            ));
            if let Some(i) = meta.series_index {
                add.push_str(&format!(
                    "<meta refines=\"#bm-series\" property=\"group-position\">{}</meta>",
                    fmt_index(i)
                ));
            }
        }
    }

    let mut out = String::with_capacity(xml.len() + add.len());
    let mut pos = 0;
    for c in layout.children.iter().filter(|c| remove(c)) {
        out.push_str(&xml[pos..c.start]);
        pos = c.end;
    }
    out.push_str(&xml[pos..layout.close_start]);
    out.push_str(&add);
    out.push_str(&xml[layout.close_start..]);
    Ok(out)
}

/// Finds the OPF path inside the archive via META-INF/container.xml.
fn find_opf_path(archive: &mut ZipArchive<File>) -> Result<String> {
    let mut xml = String::new();
    archive
        .by_name("META-INF/container.xml")
        .context("EPUB has no META-INF/container.xml")?
        .read_to_string(&mut xml)?;
    let mut reader = Reader::from_str(&xml);
    loop {
        match reader.read_event().context("invalid container.xml")? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"rootfile" => {
                if let Some(p) = attrs(&e).into_iter().find(|(k, _)| k == "full-path") {
                    return Ok(p.1);
                }
            }
            Event::Eof => bail!("container.xml has no rootfile"),
            _ => {}
        }
    }
}

/// Writes `meta` into the EPUB at `path`: only the OPF changes, `mimetype` stays first and stored,
/// every other entry is raw-copied. The new zip is built beside the original and renamed over it.
pub fn write_epub(path: &Path, meta: &BookMeta) -> Result<()> {
    let mut archive = ZipArchive::new(File::open(path).with_context(|| format!("opening {}", path.display()))?)
        .context("not a valid EPUB zip")?;
    let opf_path = find_opf_path(&mut archive)?;
    let mut opf = String::new();
    archive
        .by_name(&opf_path)
        .with_context(|| format!("OPF {opf_path} missing from archive"))?
        .read_to_string(&mut opf)?;
    let new_opf = rewrite_opf(&opf, meta)?;

    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let tmp = tempfile::NamedTempFile::new_in(dir).context("creating temp file")?;
    let mut zw = ZipWriter::new(tmp.as_file());

    if let Ok(mut mt) = archive.by_name("mimetype") {
        let mut data = Vec::new();
        mt.read_to_end(&mut data)?;
        zw.start_file("mimetype", SimpleFileOptions::default().compression_method(CompressionMethod::Stored))?;
        zw.write_all(&data)?;
    }
    for i in 0..archive.len() {
        let name = archive.by_index_raw(i)?.name().to_string();
        if name == "mimetype" {
            continue;
        }
        if name == opf_path {
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file(name, opts)?;
            zw.write_all(new_opf.as_bytes())?;
        } else {
            zw.raw_copy_file(archive.by_index_raw(i)?)?;
        }
    }
    zw.finish()?;
    tmp.persist(path).map_err(|e| anyhow!("replacing {}: {}", path.display(), e.error))?;
    Ok(())
}
