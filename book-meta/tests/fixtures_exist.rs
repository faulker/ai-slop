//! Sanity check that the generated fixtures are present and well formed.

use std::io::Read;
use std::path::Path;

/// All six fixtures exist and are non-empty.
#[test]
fn fixtures_present() {
    for f in ["good.epub", "junk.epub", "bare.epub", "good.pdf", "junk.pdf", "scanned.pdf"] {
        let p = Path::new("tests/fixtures").join(f);
        assert!(p.metadata().unwrap().len() > 0, "{f} missing or empty");
    }
}

/// EPUBs have `mimetype` as the first entry, stored uncompressed.
#[test]
fn epub_mimetype_first_and_stored() {
    for f in ["good.epub", "junk.epub", "bare.epub"] {
        let file = std::fs::File::open(Path::new("tests/fixtures").join(f)).unwrap();
        let mut z = zip::ZipArchive::new(file).unwrap();
        let mut e = z.by_index(0).unwrap();
        assert_eq!(e.name(), "mimetype");
        assert_eq!(e.compression(), zip::CompressionMethod::Stored);
        let mut s = String::new();
        e.read_to_string(&mut s).unwrap();
        assert_eq!(s, "application/epub+zip");
    }
}
