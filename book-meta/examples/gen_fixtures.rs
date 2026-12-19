//! Generates the sample EPUB and PDF fixtures in tests/fixtures/.
//! Run from the crate root: `cargo run --example gen_fixtures`.
//! Needs `pdftoppm` (poppler) on PATH only for scanned.pdf.

use lopdf::{dictionary, Document, Object, Stream, StringFormat};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

const OUT: &str = "tests/fixtures";

/// Public-domain text (Doyle, 1902) used as body content.
const CHAPTERS: [(&str, &[&str]); 3] = [
    (
        "Chapter 1. Mr. Sherlock Holmes",
        &[
            "Mr. Sherlock Holmes, who was usually very late in the mornings, save upon those not infrequent occasions when he was up all night, was seated at the breakfast table.",
            "I stood upon the hearth-rug and picked up the stick which our visitor had left behind him the night before.",
        ],
    ),
    (
        "Chapter 2. The Curse of the Baskervilles",
        &[
            "I have in my pocket a manuscript, said Dr. Mortimer, which was entrusted to me by Sir Charles Baskerville.",
            "Of the origin of the Hound of the Baskervilles there have been many statements.",
        ],
    ),
    (
        "Chapter 3. The Problem",
        &[
            "I confess that these words gave me a shudder, for there was a thrill in the doctor's voice which showed that he was himself deeply moved.",
        ],
    ),
];

/// Escapes text for XML content.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Wraps body markup in a minimal XHTML document.
fn xhtml(title: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>{}</title></head><body>{}</body></html>\n",
        esc(title),
        body
    )
}

/// Builds an EPUB: `metadata_xml` is spliced into the OPF <metadata> element,
/// `front` is a list of (file stem, title, body html) pages placed before the chapters.
fn build_epub(path: &str, metadata_xml: &str, front: &[(&str, &str, String)]) {
    let mut pages: Vec<(String, String, String)> = front
        .iter()
        .map(|(f, t, b)| (f.to_string(), t.to_string(), b.clone()))
        .collect();
    for (i, (title, paras)) in CHAPTERS.iter().enumerate() {
        let body = format!(
            "<h1>{}</h1>{}",
            esc(title),
            paras.iter().map(|p| format!("<p>{}</p>", esc(p))).collect::<String>()
        );
        pages.push((format!("ch{}", i + 1), title.to_string(), body));
    }

    let manifest: String = pages
        .iter()
        .map(|(f, _, _)| format!("<item id=\"{f}\" href=\"{f}.xhtml\" media-type=\"application/xhtml+xml\"/>"))
        .collect();
    let spine: String = pages.iter().map(|(f, _, _)| format!("<itemref idref=\"{f}\"/>")).collect();
    let nav_items: String = pages
        .iter()
        .map(|(f, t, _)| format!("<li><a href=\"{f}.xhtml\">{}</a></li>", esc(t)))
        .collect();
    let opf = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"bookid\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:opf=\"http://www.idpf.org/2007/opf\">{metadata_xml}</metadata>\n<manifest><item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>{manifest}</manifest>\n<spine>{spine}</spine>\n</package>\n"
    );
    let nav = xhtml(
        "Contents",
        &format!("<nav xmlns:epub=\"http://www.idpf.org/2007/ops\" epub:type=\"toc\"><ol>{nav_items}</ol></nav>"),
    );
    let container = "<?xml version=\"1.0\"?>\n<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>\n";

    let file = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(file);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    z.start_file("mimetype", stored).unwrap();
    z.write_all(b"application/epub+zip").unwrap();
    z.start_file("META-INF/container.xml", deflated).unwrap();
    z.write_all(container.as_bytes()).unwrap();
    z.start_file("OEBPS/content.opf", deflated).unwrap();
    z.write_all(opf.as_bytes()).unwrap();
    z.start_file("OEBPS/nav.xhtml", deflated).unwrap();
    z.write_all(nav.as_bytes()).unwrap();
    for (f, t, b) in &pages {
        z.start_file(format!("OEBPS/{f}.xhtml"), deflated).unwrap();
        z.write_all(xhtml(t, b).as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

/// Title page body markup.
fn title_page() -> String {
    "<h1>The Hound of the Baskervilles</h1><h2>Arthur Conan Doyle</h2><p>A Sherlock Holmes Novel</p>".into()
}

/// Copyright page body markup including the ISBN.
fn copyright_page() -> String {
    "<p>First published 1902. This edition published by Penguin Classics.</p><p>ISBN 978-0-14-103432-4</p><p>Public domain text.</p>".into()
}

/// Builds all three EPUB fixtures.
fn gen_epubs() {
    let good_meta = "<dc:identifier id=\"bookid\">9780141034324</dc:identifier>\
<dc:title>The Hound of the Baskervilles</dc:title>\
<dc:creator opf:role=\"aut\">Arthur Conan Doyle</dc:creator>\
<dc:language>en</dc:language>\
<dc:publisher>Penguin Classics</dc:publisher>\
<dc:date>2009-09-01</dc:date>\
<dc:description>Sherlock Holmes investigates a spectral hound on the Devon moors.</dc:description>\
<meta name=\"calibre:series\" content=\"Sherlock Holmes\"/>\
<meta name=\"calibre:series_index\" content=\"5\"/>";
    build_epub(
        &format!("{OUT}/good.epub"),
        good_meta,
        &[("titlepage", "Title Page", title_page()), ("copyright", "Copyright", copyright_page())],
    );

    let junk_meta = "<dc:identifier id=\"bookid\">urn:uuid:00000000-0000-4000-8000-000000000001</dc:identifier>\
<dc:title>Unknown</dc:title>\
<dc:creator>Unknown</dc:creator>\
<dc:language>en</dc:language>";
    build_epub(
        &format!("{OUT}/junk.epub"),
        junk_meta,
        &[("titlepage", "Title Page", title_page()), ("copyright", "Copyright", copyright_page())],
    );

    let bare_meta = "<dc:identifier id=\"bookid\">urn:uuid:00000000-0000-4000-8000-000000000002</dc:identifier>\
<dc:title>hound_final</dc:title>\
<dc:language>en</dc:language>";
    build_epub(&format!("{OUT}/bare.epub"), bare_meta, &[("titlepage", "Title Page", title_page())]);
}

/// Builds a text PDF. `pages` holds (font size, lines) per page; `info` is the optional Info dict.
fn build_text_pdf(path: &Path, pages: &[(i64, Vec<String>)], info: Option<lopdf::Dictionary>) {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let resources = dictionary! { "Font" => dictionary! { "F1" => font_id } };
    let mut kids: Vec<Object> = vec![];
    for (size, lines) in pages {
        let mut content = String::from("BT\n");
        content.push_str(&format!("/F1 {size} Tf\n{} TL\n72 700 Td\n", size + 6));
        for l in lines {
            let safe = l.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
            content.push_str(&format!("({safe}) '\n"));
        }
        content.push_str("ET\n");
        let cid = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let pid = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "Contents" => cid,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        });
        kids.push(pid.into());
    }
    let n = kids.len() as i64;
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => n, "Resources" => resources,
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    if let Some(i) = info {
        let iid = doc.add_object(i);
        doc.trailer.set("Info", iid);
    }
    doc.compress();
    doc.save(path).unwrap();
}

/// Makes a PDF text string object.
fn s(v: &str) -> Object {
    Object::String(v.as_bytes().to_vec(), StringFormat::Literal)
}

/// Page content for the Hound sample: title page then two body pages.
fn hound_pages() -> Vec<(i64, Vec<String>)> {
    vec![
        (
            24,
            vec![
                "The Hound of the Baskervilles".into(),
                "".into(),
                "Arthur Conan Doyle".into(),
                "".into(),
                "ISBN 978-0-14-103432-4".into(),
            ],
        ),
        (12, CHAPTERS[0].1.iter().map(|p| p.to_string()).collect()),
        (12, CHAPTERS[1].1.iter().map(|p| p.to_string()).collect()),
    ]
}

/// Reads width and height from a JPEG's SOF marker.
fn jpeg_size(b: &[u8]) -> (i64, i64) {
    let mut i = 2;
    while i + 9 < b.len() {
        let m = b[i + 1];
        let len = ((b[i + 2] as usize) << 8) | b[i + 3] as usize;
        if (0xC0..=0xC3).contains(&m) {
            let h = ((b[i + 5] as i64) << 8) | b[i + 6] as i64;
            let w = ((b[i + 7] as i64) << 8) | b[i + 8] as i64;
            return (w, h);
        }
        i += 2 + len;
    }
    panic!("no SOF marker");
}

/// Builds all three PDF fixtures. scanned.pdf is the title page rasterized by pdftoppm
/// and re-embedded as an image-only page (no text layer).
fn gen_pdfs() {
    let good_info = dictionary! {
        "Title" => s("The Hound of the Baskervilles"),
        "Author" => s("Arthur Conan Doyle"),
        "Subject" => s("Sherlock Holmes investigates a spectral hound on the Devon moors."),
    };
    build_text_pdf(Path::new(&format!("{OUT}/good.pdf")), &hound_pages(), Some(good_info));

    let junk_info = dictionary! {
        "Title" => s("Microsoft Word - hound_final.doc"),
        "Author" => s(""),
    };
    build_text_pdf(Path::new(&format!("{OUT}/junk.pdf")), &hound_pages(), Some(junk_info));

    let tmp = std::env::temp_dir().join("book-meta-gen");
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("title.pdf");
    build_text_pdf(&src, &hound_pages()[..1], None);
    let prefix = tmp.join("title");
    let status = Command::new("pdftoppm")
        .args(["-jpeg", "-r", "150", "-f", "1", "-l", "1", "-singlefile"])
        .arg(&src)
        .arg(&prefix)
        .status()
        .expect("pdftoppm not found (brew install poppler)");
    assert!(status.success());
    let jpg = std::fs::read(tmp.join("title.jpg")).unwrap();
    let (w, h) = jpeg_size(&jpg);

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let img = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode",
        },
        jpg,
    );
    let img_id = doc.add_object(img);
    let content = "q 612 0 0 792 0 0 cm /Im0 Do Q".as_bytes().to_vec();
    let cid = doc.add_object(Stream::new(dictionary! {}, content));
    let pid = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "Contents" => cid,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => img_id } },
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![pid.into()], "Count" => 1 }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    doc.save(format!("{OUT}/scanned.pdf")).unwrap();
}

fn main() {
    std::fs::create_dir_all(OUT).unwrap();
    gen_epubs();
    gen_pdfs();
    println!("fixtures written to {OUT}");
}
