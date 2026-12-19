//! Sync tests against a fixture SQLite DB built with BookHeaven's real table definitions
//! (EF Core model snapshot in BookHeaven.Core; see docs/bookheaven-schema.md).

use book_meta::extract::extract;
use book_meta::model::BookMeta;
use book_meta::sync::{partial_md5, sync, MatchKind, SyncOptions};
use book_meta::writer::{apply, WriteOptions};
use rusqlite::types::Value;
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// BookHeaven tables as EF Core's SQLite provider creates them (final migrated state).
const SCHEMA: &str = r#"
CREATE TABLE "Authors" (
    "AuthorId" TEXT NOT NULL CONSTRAINT "PK_Authors" PRIMARY KEY,
    "Name" TEXT NULL,
    "Biography" TEXT NULL,
    "ImageUrl" TEXT NULL,
    "UpdatedAt" TEXT NOT NULL DEFAULT '0001-01-01 00:00:00+00:00'
);
CREATE TABLE "Series" (
    "SeriesId" TEXT NOT NULL CONSTRAINT "PK_Series" PRIMARY KEY,
    "Name" TEXT NULL
);
CREATE TABLE "Books" (
    "BookId" TEXT NOT NULL CONSTRAINT "PK_Books" PRIMARY KEY,
    "Title" TEXT NULL,
    "AuthorId" TEXT NULL,
    "SeriesId" TEXT NULL,
    "SeriesIndex" TEXT NULL,
    "Publisher" TEXT NULL,
    "PublishedDate" TEXT NULL,
    "Description" TEXT NULL,
    "ISBN10" TEXT NULL,
    "ISBN13" TEXT NULL,
    "ASIN" TEXT NULL,
    "UUID" TEXT NULL,
    "Language" TEXT NULL,
    "Format" INTEGER NOT NULL DEFAULT 1,
    "FileHash" TEXT NOT NULL DEFAULT '',
    "UpdatedAt" TEXT NOT NULL DEFAULT '0001-01-01 00:00:00+00:00',
    CONSTRAINT "FK_Books_Authors_AuthorId" FOREIGN KEY ("AuthorId") REFERENCES "Authors" ("AuthorId") ON DELETE RESTRICT,
    CONSTRAINT "FK_Books_Series_SeriesId" FOREIGN KEY ("SeriesId") REFERENCES "Series" ("SeriesId") ON DELETE SET NULL
);
CREATE INDEX "IX_Books_AuthorId" ON "Books" ("AuthorId");
CREATE INDEX "IX_Books_FileHash" ON "Books" ("FileHash");
CREATE INDEX "IX_Books_SeriesId" ON "Books" ("SeriesId");
"#;

const DOYLE_ID: &str = "0D1E2F30-4152-4637-8899-AABBCCDDEEFF";
const UNKNOWN_ID: &str = "11111111-2222-4333-8444-555555555555";
const OTHER_AUTHOR_ID: &str = "99999999-8888-4777-8666-555555555555";
const EPUB_BOOK: &str = "A1B2C3D4-0000-4000-8000-000000000001";
const PDF_BOOK: &str = "A1B2C3D4-0000-4000-8000-000000000002";
const OTHER_BOOK: &str = "A1B2C3D4-0000-4000-8000-000000000003";
const OLD_STAMP: &str = "2026-01-01 10:00:00+00:00";

/// Test environment: DB path and a `--from` folder, both inside one tempdir.
struct Env {
    _dir: tempfile::TempDir,
    db: PathBuf,
    from: PathBuf,
}

impl Env {
    /// Options for a sync against this environment.
    fn opts(&self, dry_run: bool) -> SyncOptions {
        SyncOptions { db: self.db.clone(), from: self.from.clone(), dry_run }
    }
}

/// Metadata the fixed fixture files carry.
fn holmes() -> BookMeta {
    BookMeta {
        title: Some("The Hound of the Baskervilles".into()),
        authors: vec!["Arthur Conan Doyle".into()],
        series: Some("Sherlock Holmes".into()),
        series_index: Some(5.0),
        publisher: Some("Penguin Classics".into()),
        date: Some("2009-09-01".into()),
        description: Some("A hound on the moors.".into()),
        isbn13: Some("9780141034324".into()),
        language: Some("en".into()),
        ..Default::default()
    }
}

/// Copies a fixture to `dest` and writes `meta` into it in place (backup goes to a hidden dir).
fn fixed_copy(fixture: &str, dest: &Path, meta: &BookMeta) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(fixture);
    std::fs::copy(src, dest).unwrap();
    apply(dest, meta, &WriteOptions::default()).unwrap();
}

/// Creates a WAL-mode DB (as EF Core does) with the schema and the given seed SQL.
fn create_db(path: &Path, seed: &str) {
    let c = Connection::open(path).unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    c.execute_batch(SCHEMA).unwrap();
    c.execute_batch(seed).unwrap();
}

/// Standard environment: junk EPUB and PDF books, existing "Arthur Conan Doyle" author, an
/// unrelated book; the EPUB file is named by BookId, the PDF matches by ISBN.
fn setup() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("BookHeaven.db");
    let from = dir.path().join("books");
    std::fs::create_dir(&from).unwrap();
    create_db(
        &db,
        &format!(
            "INSERT INTO Authors VALUES ('{DOYLE_ID}', 'Arthur Conan Doyle', NULL, NULL, '{OLD_STAMP}');
             INSERT INTO Authors VALUES ('{UNKNOWN_ID}', 'Unknown', NULL, NULL, '{OLD_STAMP}');
             INSERT INTO Authors VALUES ('{OTHER_AUTHOR_ID}', 'Jane Austen', NULL, NULL, '{OLD_STAMP}');
             INSERT INTO Books (BookId, Title, AuthorId, Format, FileHash, UpdatedAt)
                VALUES ('{EPUB_BOOK}', 'Unknown', '{UNKNOWN_ID}', 1, 'deadbeef', '{OLD_STAMP}');
             INSERT INTO Books (BookId, Title, AuthorId, ISBN13, Format, FileHash, UpdatedAt)
                VALUES ('{PDF_BOOK}', 'Microsoft Word - hound_final.doc', '{UNKNOWN_ID}', '978-0-14-103432-4', 2, 'cafebabe', '{OLD_STAMP}');
             INSERT INTO Books (BookId, Title, AuthorId, Language, Format, FileHash, UpdatedAt)
                VALUES ('{OTHER_BOOK}', 'Pride and Prejudice', '{OTHER_AUTHOR_ID}', 'en', 1, 'f00d', '{OLD_STAMP}');"
        ),
    );
    // Server stores files as <bookid lowercase>.<ext>.
    fixed_copy("junk.epub", &from.join(format!("{}.epub", EPUB_BOOK.to_lowercase())), &holmes());
    fixed_copy("junk.pdf", &from.join("hound.pdf"), &holmes());
    Env { _dir: dir, db, from }
}

/// All columns of one Books row, in table order.
fn book_row(db: &Path, id: &str) -> Vec<Value> {
    let c = Connection::open(db).unwrap();
    let mut stmt = c.prepare("SELECT * FROM Books WHERE BookId = ?1").unwrap();
    let n = stmt.column_count();
    stmt.query_row([id], |r| (0..n).map(|i| r.get::<_, Value>(i)).collect()).unwrap()
}

/// One text column of a Books row.
fn book_col(db: &Path, id: &str, col: &str) -> Option<String> {
    let c = Connection::open(db).unwrap();
    c.query_row(&format!("SELECT {col} FROM Books WHERE BookId = ?1"), [id], |r| r.get(0)).unwrap()
}

/// Single integer from a query.
fn count(db: &Path, sql: &str) -> i64 {
    Connection::open(db).unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Files in the DB's folder whose name contains `.book-meta-` (sync backups).
fn backups(db: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(db.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().contains(".book-meta-"))
        .collect()
}

/// Asserts no WAL/SHM side files are left behind (they would block the next run).
fn assert_no_side_files(db: &Path) {
    for s in ["-wal", "-shm"] {
        let mut p = db.as_os_str().to_os_string();
        p.push(s);
        assert!(!Path::new(&p).exists(), "{s} file left behind");
    }
}

/// Full sync: both books fixed, Doyle reused, one shared series, unrelated book untouched, backup
/// equals the original bytes, and a second run is a no-op.
#[test]
fn sync_updates_books_and_reuses_rows() {
    let env = setup();
    let original = std::fs::read(&env.db).unwrap();
    let other_before = book_row(&env.db, OTHER_BOOK);

    let report = sync(&env.opts(false)).unwrap();
    assert_no_side_files(&env.db);
    assert_eq!(report.books.len(), 2, "{report:?}");
    assert_eq!(report.changed_count(), 2);
    let kinds: Vec<MatchKind> = report.books.iter().map(|b| b.matched_by).collect();
    assert!(kinds.contains(&MatchKind::BookId) && kinds.contains(&MatchKind::Isbn), "{kinds:?}");
    assert!(report.new_authors.is_empty(), "Doyle must be reused: {:?}", report.new_authors);
    assert_eq!(report.new_series.len(), 1);
    assert_eq!(report.unmatched_books.len(), 1);
    assert!(report.unmatched_files.is_empty() && report.file_errors.is_empty());

    for id in [EPUB_BOOK, PDF_BOOK] {
        assert_eq!(book_col(&env.db, id, "Title").as_deref(), Some("The Hound of the Baskervilles"));
        assert_eq!(book_col(&env.db, id, "AuthorId").as_deref(), Some(DOYLE_ID));
        assert_eq!(book_col(&env.db, id, "SeriesIndex").as_deref(), Some("5.0"));
        assert_ne!(book_col(&env.db, id, "UpdatedAt").as_deref(), Some(OLD_STAMP));
    }
    let s1 = book_col(&env.db, EPUB_BOOK, "SeriesId").unwrap();
    assert_eq!(book_col(&env.db, PDF_BOOK, "SeriesId").as_deref(), Some(s1.as_str()));
    assert_eq!(s1, s1.to_uppercase(), "Guid must be uppercase like EF");
    assert_eq!(count(&env.db, "SELECT count(*) FROM Series"), 1);
    assert_eq!(count(&env.db, "SELECT count(*) FROM Series WHERE Name = 'Sherlock Holmes'"), 1);
    assert_eq!(count(&env.db, "SELECT count(*) FROM Authors WHERE upper(Name) = 'ARTHUR CONAN DOYLE'"), 1);
    assert_eq!(count(&env.db, "SELECT count(*) FROM Authors"), 3, "no author deleted or added");
    // EPUB carries publisher/date/language too; identity columns are never touched.
    assert_eq!(book_col(&env.db, EPUB_BOOK, "PublishedDate").as_deref(), Some("2009-09-01 00:00:00"));
    assert_eq!(book_col(&env.db, EPUB_BOOK, "ISBN13").as_deref(), Some("9780141034324"));
    assert_eq!(book_col(&env.db, EPUB_BOOK, "FileHash").as_deref(), Some("deadbeef"));
    assert_eq!(book_col(&env.db, PDF_BOOK, "ISBN13").as_deref(), Some("978-0-14-103432-4"), "same ISBN, kept as is");
    assert_eq!(book_row(&env.db, OTHER_BOOK), other_before, "unrelated book untouched");

    let baks = backups(&env.db);
    assert_eq!(baks.len(), 1);
    assert_eq!(report.backup.as_deref(), Some(baks[0].as_path()));
    assert_eq!(std::fs::read(&baks[0]).unwrap(), original, "backup equals the original DB");

    let after_first = std::fs::read(&env.db).unwrap();
    let again = sync(&env.opts(false)).unwrap();
    assert_eq!(again.changed_count(), 0, "{again:?}");
    assert!(again.new_authors.is_empty() && again.new_series.is_empty());
    assert!(again.backup.is_none());
    assert_eq!(backups(&env.db).len(), 1, "no backup for a no-op run");
    assert_eq!(std::fs::read(&env.db).unwrap(), after_first);
    assert_no_side_files(&env.db);
}

/// Dry run reports the changes but writes nothing and makes no backup.
#[test]
fn dry_run_changes_nothing() {
    let env = setup();
    let original = std::fs::read(&env.db).unwrap();
    let report = sync(&env.opts(true)).unwrap();
    assert_eq!(report.changed_count(), 2);
    assert!(report.backup.is_none());
    assert_eq!(std::fs::read(&env.db).unwrap(), original);
    assert!(backups(&env.db).is_empty());
    assert_no_side_files(&env.db);
    let text = book_meta::sync::render_report(&report);
    assert!(text.contains("Title: Unknown -> The Hound of the Baskervilles"), "{text}");
    assert!(text.contains("dry run"), "{text}");
}

/// A missing column aborts with a message naming it, and nothing changes.
#[test]
fn schema_mismatch_aborts() {
    let env = setup();
    Connection::open(&env.db).unwrap().execute_batch("ALTER TABLE Books DROP COLUMN Language;").unwrap();
    let original = std::fs::read(&env.db).unwrap();
    let err = sync(&env.opts(false)).unwrap_err().to_string();
    assert!(err.contains("Books.Language"), "{err}");
    assert!(err.contains("Nothing was changed"), "{err}");
    assert_eq!(std::fs::read(&env.db).unwrap(), original);
    assert!(backups(&env.db).is_empty());
}

/// A non-empty -wal file means the Server is running: refuse with the stop hint.
#[test]
fn wal_present_is_refused() {
    let env = setup();
    let original = std::fs::read(&env.db).unwrap();
    let mut wal = env.db.as_os_str().to_os_string();
    wal.push("-wal");
    std::fs::write(&wal, b"busy").unwrap();
    let err = sync(&env.opts(false)).unwrap_err().to_string();
    assert!(err.contains("docker stop"), "{err}");
    assert_eq!(std::fs::read(&env.db).unwrap(), original);
    assert!(backups(&env.db).is_empty());
}

/// A DB held locked by another connection (rollback-journal mode, so no side files) is refused.
#[test]
fn locked_db_is_refused() {
    let env = setup();
    let holder = Connection::open(&env.db).unwrap();
    holder.pragma_update(None, "journal_mode", "DELETE").unwrap();
    holder.execute_batch("BEGIN EXCLUSIVE;").unwrap();
    let err = sync(&env.opts(false)).unwrap_err().to_string();
    assert!(err.contains("Stop the BookHeaven Server container"), "{err}");
    holder.execute_batch("ROLLBACK;").unwrap();
    drop(holder);
    assert_eq!(book_col(&env.db, EPUB_BOOK, "Title").as_deref(), Some("Unknown"));
    assert!(backups(&env.db).is_empty());
}

/// FileHash (KOReader partial MD5) and title+author matching both work, and an ISBN shared by two
/// DB books is reported as unmatched instead of guessed.
#[test]
fn hash_title_and_ambiguous_matching() {
    let dir = tempfile::tempdir().unwrap();
    let (db, from) = (dir.path().join("BookHeaven.db"), dir.path().join("in"));
    std::fs::create_dir(&from).unwrap();
    let by_hash = from.join("a.epub");
    fixed_copy("junk.epub", &by_hash, &holmes());
    let hash = partial_md5(&by_hash).unwrap().unwrap();
    let study = BookMeta {
        title: Some("A Study in Scarlet".into()),
        authors: vec!["Arthur Conan Doyle".into()],
        series: Some("Sherlock Holmes".into()),
        series_index: Some(1.0),
        isbn13: None,
        ..Default::default()
    };
    fixed_copy("good.pdf", &from.join("b.pdf"), &study);
    let sign = BookMeta { title: Some("The Sign of the Four".into()), isbn13: Some("9780140439076".into()), ..study.clone() };
    fixed_copy("good.pdf", &from.join("c.pdf"), &sign);
    create_db(
        &db,
        &format!(
            "INSERT INTO Authors VALUES ('{DOYLE_ID}', 'ARTHUR CONAN DOYLE', NULL, NULL, '{OLD_STAMP}');
             INSERT INTO Books (BookId, Title, Format, FileHash, UpdatedAt) VALUES ('B1', 'junk', 1, '{hash}', '{OLD_STAMP}');
             INSERT INTO Books (BookId, Title, AuthorId, Format, FileHash, UpdatedAt)
                VALUES ('B2', 'Study in Scarlet, A', '{DOYLE_ID}', 2, 'x', '{OLD_STAMP}');
             INSERT INTO Books (BookId, Title, ISBN13, Format, FileHash, UpdatedAt) VALUES ('B3', 'x', '9780140439076', 2, 'y', '{OLD_STAMP}');
             INSERT INTO Books (BookId, Title, ISBN13, Format, FileHash, UpdatedAt) VALUES ('B4', 'y', '9780140439076', 2, 'z', '{OLD_STAMP}');"
        ),
    );
    let report = sync(&SyncOptions { db: db.clone(), from, dry_run: false }).unwrap();
    let kind_of = |id: &str| report.books.iter().find(|b| b.book_id == id).map(|b| b.matched_by);
    assert_eq!(kind_of("B1"), Some(MatchKind::FileHash));
    assert_eq!(kind_of("B2"), Some(MatchKind::TitleAuthor));
    assert_eq!(kind_of("B3"), None);
    assert_eq!(report.unmatched_files.len(), 1, "c.pdf is ambiguous");
    assert_eq!(report.unmatched_books.len(), 2);
    assert!(report.new_authors.is_empty(), "case-insensitive author reuse");
    assert_eq!(book_col(&db, "B1", "SeriesIndex").as_deref(), Some("5.0"));
    assert_eq!(book_col(&db, "B2", "SeriesIndex").as_deref(), Some("1.0"));
    assert_eq!(book_col(&db, "B2", "SeriesId"), book_col(&db, "B1", "SeriesId"));
    assert_eq!(book_col(&db, "B3", "Title").as_deref(), Some("x"));
}

/// PDF series written by the writer (Keywords and XMP) is read back by extract, also from XMP alone.
#[test]
fn pdf_series_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("hound.pdf");
    fixed_copy("junk.pdf", &p, &holmes());
    let m = extract(&p).unwrap().meta;
    assert_eq!(m.series.as_deref(), Some("Sherlock Holmes"));
    assert_eq!(m.series_index, Some(5.0));
    assert_eq!(m.isbn13.as_deref(), Some("9780141034324"));

    // Drop Keywords so only the XMP calibre series remains.
    let mut doc = lopdf::Document::load(&p).unwrap();
    let info_id = doc.trailer.get(b"Info").unwrap().as_reference().unwrap();
    doc.get_object_mut(info_id).unwrap().as_dict_mut().unwrap().remove(b"Keywords");
    doc.save(&p).unwrap();
    let ex = extract(&p).unwrap();
    assert!(ex.keywords.is_none());
    assert_eq!(ex.meta.series.as_deref(), Some("Sherlock Holmes"));
    assert_eq!(ex.meta.series_index, Some(5.0));
}
