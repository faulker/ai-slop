//! Writer tests: round trips, zip integrity, backups, dry run and out_dir behavior.

use book_meta::extract::extract;
use book_meta::model::BookMeta;
use book_meta::writer::{apply, WriteOptions};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Copies a fixture into a fresh tempdir and returns (dir, copied path).
fn fixture(name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    let dst = dir.path().join(name);
    std::fs::copy(src, &dst).unwrap();
    (dir, dst)
}

/// Metadata used by the Sherlock Holmes round-trip tests.
fn holmes() -> BookMeta {
    BookMeta {
        title: Some("The Hound of the Baskervilles".into()),
        authors: vec!["Arthur Conan Doyle".into()],
        series: Some("Sherlock Holmes".into()),
        series_index: Some(5.0),
        publisher: Some("Penguin Classics".into()),
        date: Some("2009-09-01".into()),
        description: Some("A hound & the moors.".into()),
        isbn13: Some("9780141034324".into()),
        language: Some("en".into()),
        ..Default::default()
    }
}

/// Hashes every entry's uncompressed bytes, keyed by name, and returns the entry order.
fn zip_hashes(path: &Path) -> (Vec<String>, BTreeMap<String, u64>) {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let (mut order, mut map) = (Vec::new(), BTreeMap::new());
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut b = Vec::new();
        f.read_to_end(&mut b).unwrap();
        let mut h = DefaultHasher::new();
        b.hash(&mut h);
        order.push(f.name().to_string());
        map.insert(f.name().to_string(), h.finish());
    }
    (order, map)
}

/// Writing good-fixture style values round-trips through extract for EPUB.
#[test]
fn epub_round_trip() {
    let (_d, p) = fixture("good.epub");
    apply(&p, &holmes(), &WriteOptions::default()).unwrap();
    let m = extract(&p).unwrap().meta;
    assert_eq!(m.title.as_deref(), Some("The Hound of the Baskervilles"));
    assert_eq!(m.authors, vec!["Arthur Conan Doyle"]);
    assert_eq!(m.series.as_deref(), Some("Sherlock Holmes"));
    assert_eq!(m.series_index, Some(5.0));
    assert_eq!(m.isbn13.as_deref(), Some("9780141034324"));
    assert_eq!(m.publisher.as_deref(), Some("Penguin Classics"));
    assert_eq!(m.language.as_deref(), Some("en"));
    assert_eq!(m.description.as_deref(), Some("A hound & the moors."));
}

/// Junk metadata is fixed by writing correct values, with EPUB3 collection markup added.
#[test]
fn junk_epub_fixed() {
    let (_d, p) = fixture("junk.epub");
    apply(&p, &holmes(), &WriteOptions::default()).unwrap();
    let m = extract(&p).unwrap().meta;
    assert_eq!(m.title.as_deref(), Some("The Hound of the Baskervilles"));
    assert_eq!(m.authors, vec!["Arthur Conan Doyle"]);
    let mut z = zip::ZipArchive::new(std::fs::File::open(&p).unwrap()).unwrap();
    let mut opf = String::new();
    z.by_name("OEBPS/content.opf").unwrap().read_to_string(&mut opf).unwrap();
    assert!(opf.contains("belongs-to-collection") && opf.contains("group-position"));
    assert!(opf.contains("urn:uuid:00000000-0000-4000-8000-000000000001"));
    assert!(!opf.contains(">Unknown<"));
}

/// mimetype stays first and stored; all non-OPF entries keep identical bytes.
#[test]
fn epub_zip_integrity() {
    let (_d, p) = fixture("good.epub");
    let (_, before) = zip_hashes(&p);
    apply(&p, &holmes(), &WriteOptions::default()).unwrap();
    let (order, after) = zip_hashes(&p);
    assert_eq!(order[0], "mimetype");
    let mut z = zip::ZipArchive::new(std::fs::File::open(&p).unwrap()).unwrap();
    assert_eq!(z.by_index(0).unwrap().compression(), zip::CompressionMethod::Stored);
    assert_eq!(before.len(), after.len());
    for (name, h) in &before {
        if name != "OEBPS/content.opf" {
            assert_eq!(after.get(name), Some(h), "entry {name} changed");
        }
    }
}

/// An in-place write leaves a byte-identical backup of the original.
#[test]
fn backup_is_identical() {
    let (d, p) = fixture("good.epub");
    let orig = std::fs::read(&p).unwrap();
    let out = apply(&p, &holmes(), &WriteOptions::default()).unwrap();
    let backup = out.backup.unwrap();
    assert!(backup.starts_with(d.path().join(".book-meta-backup")));
    assert_eq!(std::fs::read(&backup).unwrap(), orig);
    assert_ne!(std::fs::read(&p).unwrap(), orig);
    // A second write must not clobber the first backup.
    let out2 = apply(&p, &holmes(), &WriteOptions::default()).unwrap();
    assert_ne!(out2.backup.unwrap(), backup);
}

/// Dry run leaves bytes unchanged, makes no backup, and reports diffs.
#[test]
fn dry_run_changes_nothing() {
    for name in ["junk.epub", "good.pdf"] {
        let (d, p) = fixture(name);
        let orig = std::fs::read(&p).unwrap();
        let opts = WriteOptions { dry_run: true, ..Default::default() };
        let out = apply(&p, &holmes(), &opts).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), orig);
        assert!(!d.path().join(".book-meta-backup").exists());
        assert!(out.backup.is_none() && out.written.is_none());
        assert!(out.changes.iter().any(|c| c.field == "series"));
    }
}

/// out_dir writes a copy and leaves the source untouched; existing targets are refused.
#[test]
fn out_dir_leaves_source() {
    let (d, p) = fixture("junk.epub");
    let orig = std::fs::read(&p).unwrap();
    let out_dir = d.path().join("out");
    let opts = WriteOptions { out_dir: Some(out_dir.clone()), ..Default::default() };
    let out = apply(&p, &holmes(), &opts).unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), orig);
    assert_eq!(out.written.as_deref(), Some(out_dir.join("junk.epub").as_path()));
    assert_eq!(extract(&out_dir.join("junk.epub")).unwrap().meta.series.as_deref(), Some("Sherlock Holmes"));
    assert!(apply(&p, &holmes(), &opts).is_err());
}

/// PDF title and author round-trip, text stays intact, and the file still loads in lopdf.
#[test]
fn pdf_round_trip() {
    let (_d, p) = fixture("good.pdf");
    let text_before = extract(&p).unwrap().text;
    apply(&p, &holmes(), &WriteOptions::default()).unwrap();
    let ex = extract(&p).unwrap();
    assert_eq!(ex.meta.title.as_deref(), Some("The Hound of the Baskervilles"));
    assert_eq!(ex.meta.authors, vec!["Arthur Conan Doyle"]);
    assert_eq!(ex.text, text_before);
    assert!(ex.keywords.unwrap().contains("series: Sherlock Holmes #5"));
    lopdf::Document::load(&p).unwrap();
}

/// Scanned PDFs without an Info dict also get metadata.
#[test]
fn pdf_without_info() {
    let (_d, p) = fixture("scanned.pdf");
    apply(&p, &holmes(), &WriteOptions::default()).unwrap();
    assert_eq!(extract(&p).unwrap().meta.title.as_deref(), Some("The Hound of the Baskervilles"));
}

/// Non-ASCII title round-trips in both formats.
#[test]
fn non_ascii_round_trip() {
    let meta = BookMeta {
        title: Some("Les Misérables".into()),
        authors: vec!["Victor Hugo".into()],
        ..Default::default()
    };
    for name in ["good.epub", "good.pdf"] {
        let (_d, p) = fixture(name);
        apply(&p, &meta, &WriteOptions::default()).unwrap();
        let m = extract(&p).unwrap().meta;
        assert_eq!(m.title.as_deref(), Some("Les Misérables"), "{name}");
        assert_eq!(m.authors, vec!["Victor Hugo"], "{name}");
    }
}
