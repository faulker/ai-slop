//! Server sync: updates a BookHeaven Server SQLite DB (authors, series, books) after a backup and schema check.
//!
//! Source of truth is the folder of already-fixed books (`--from`): each file is re-read with
//! [`crate::extract::extract`] (no OCR, no network), since `scan`/`review` wrote the corrected
//! metadata into the files. See `docs/bookheaven-schema.md` for the schema facts this relies on.
//!
//! Safety: refuses while the Server looks active (WAL/SHM files present, or the DB is locked),
//! checks the schema before reading anything, holds one exclusive transaction for read, backup and
//! write, copies the DB to `<db>.book-meta-<unix-ts>.bak` before the first write, and only touches
//! metadata columns (never `BookId`, `Format`, `FileHash`), so book files and covers stay linked.

use crate::extract::extract;
use crate::extract::heuristics::{classify_isbn, isbn10_to_13, Isbn};
use crate::matcher::{normalize, same_author};
use crate::scan::collect_books;
use anyhow::{anyhow, bail, Context, Result};
use md5::{Digest, Md5};
use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Columns sync needs, per table (from the EF model snapshot in BookHeaven.Core).
pub const REQUIRED_SCHEMA: &[(&str, &[&str])] = &[
    (
        "Books",
        &[
            "BookId", "Title", "AuthorId", "SeriesId", "SeriesIndex", "Publisher", "PublishedDate", "Description",
            "ISBN10", "ISBN13", "Language", "Format", "FileHash", "UpdatedAt",
        ],
    ),
    ("Authors", &["AuthorId", "Name", "UpdatedAt"]),
    ("Series", &["SeriesId", "Name"]),
];

/// Hint appended to every "Server is running" refusal.
const STOP_HINT: &str =
    "Stop the BookHeaven Server container first (e.g. `docker stop bookheaven`), then run sync again.";

/// Options for [`sync`].
#[derive(Debug, Clone)]
pub struct SyncOptions {
    /// Path to the Server's SQLite DB (`BookHeaven.db`).
    pub db: PathBuf,
    /// Folder of fixed EPUB/PDF files to read metadata from (searched recursively).
    pub from: PathBuf,
    /// Report what would change without writing or backing up.
    pub dry_run: bool,
}

/// How a DB book was paired with a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    /// File name is the Server's storage name `<BookId>.<ext>`.
    BookId,
    /// File's partial MD5 equals the book's `FileHash`.
    FileHash,
    /// Same ISBN-13 (ISBN-10 converted).
    Isbn,
    /// Same normalized title and author.
    TitleAuthor,
}

impl MatchKind {
    /// Short label for reports.
    pub fn label(self) -> &'static str {
        match self {
            MatchKind::BookId => "book id",
            MatchKind::FileHash => "file hash",
            MatchKind::Isbn => "isbn",
            MatchKind::TitleAuthor => "title+author",
        }
    }
}

/// One field that changes on a book (display values; author/series by name).
#[derive(Debug, Clone, PartialEq)]
pub struct FieldChange {
    /// Field name as shown, e.g. "Title", "Series".
    pub field: &'static str,
    /// Current DB value.
    pub old: Option<String>,
    /// New value.
    pub new: String,
}

/// A matched book and what changes on it.
#[derive(Debug, Clone)]
pub struct BookSync {
    /// The book's `BookId`.
    pub book_id: String,
    /// The book's current DB title (for display).
    pub db_title: Option<String>,
    /// File the metadata came from.
    pub file: PathBuf,
    /// Matching strategy that paired them.
    pub matched_by: MatchKind,
    /// Field changes (empty when already up to date).
    pub changes: Vec<FieldChange>,
    /// Column assignments applied to `Books` (excluding `UpdatedAt`).
    sets: Vec<(&'static str, String)>,
}

/// A DB book with no matching file.
#[derive(Debug, Clone)]
pub struct UnmatchedBook {
    /// The book's `BookId`.
    pub book_id: String,
    /// The book's DB title.
    pub title: Option<String>,
}

/// Result of a sync (or dry run).
#[derive(Debug, Clone, Default)]
pub struct SyncReport {
    /// True when nothing was written.
    pub dry_run: bool,
    /// Matched books, with or without changes.
    pub books: Vec<BookSync>,
    /// Authors that are (or would be) created: (AuthorId, Name).
    pub new_authors: Vec<(String, String)>,
    /// Series that are (or would be) created: (SeriesId, Name).
    pub new_series: Vec<(String, String)>,
    /// DB books no file matched (left untouched).
    pub unmatched_books: Vec<UnmatchedBook>,
    /// Files that matched no DB book, or matched ambiguously.
    pub unmatched_files: Vec<PathBuf>,
    /// Files that could not be read, with the error.
    pub file_errors: Vec<(PathBuf, String)>,
    /// DB backup written before changes, if any.
    pub backup: Option<PathBuf>,
}

impl SyncReport {
    /// Number of books with at least one change.
    pub fn changed_count(&self) -> usize {
        self.books.iter().filter(|b| !b.changes.is_empty()).count()
    }
}

/// A file from `--from` with its extracted metadata and identity keys.
struct FileEntry {
    path: PathBuf,
    /// Expected `Books.Format` (1 EPUB, 2 PDF).
    format: i64,
    /// File stem uppercased, compared against `BookId`.
    stem_upper: String,
    /// KOReader-style partial MD5, as the Server computes `FileHash`.
    hash: Option<String>,
    meta: crate::model::BookMeta,
    isbn13: Option<String>,
    norm_title: Option<String>,
}

/// One row of `Books` joined with author and series names.
struct DbBook {
    book_id: String,
    title: Option<String>,
    author_name: Option<String>,
    series_name: Option<String>,
    series_index: Option<String>,
    publisher: Option<String>,
    published_date: Option<String>,
    description: Option<String>,
    isbn10: Option<String>,
    isbn13: Option<String>,
    language: Option<String>,
    format: Option<i64>,
    file_hash: Option<String>,
}

impl DbBook {
    /// The book's ISBN as 13 digits (ISBN-10 converted), if any valid one is stored.
    fn isbn13_key(&self) -> Option<String> {
        isbn13_key(self.isbn13.as_deref(), self.isbn10.as_deref())
    }
}

/// Runs a sync: preflight, schema check, extract files, then (in one exclusive transaction) match,
/// diff, back up, and write. Dry run does everything except the backup and the writes.
pub fn sync(opts: &SyncOptions) -> Result<SyncReport> {
    preflight(&opts.db)?;
    if !opts.from.is_dir() {
        bail!("--from {} is not a directory", opts.from.display());
    }
    let mut conn = open_db(&opts.db)?;
    check_schema(&conn)?;

    let mut report = SyncReport { dry_run: opts.dry_run, ..Default::default() };
    let files = load_files(&opts.from, &mut report)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Exclusive).map_err(busy_to_stop)?;
    let books = load_books(&tx)?;
    let pairs = match_books(&files, &books, &mut report);
    plan(&tx, &files, &books, &pairs, &mut report)?;

    if opts.dry_run || report.changed_count() == 0 {
        tx.rollback()?;
        return Ok(report);
    }
    report.backup = Some(backup(&opts.db)?);
    write(&tx, &report)?;
    tx.commit().context("committing sync transaction")?;
    Ok(report)
}

/// Refuses to run when the DB is missing or the Server looks active (non-empty `-wal` or any `-shm`).
pub fn preflight(db: &Path) -> Result<()> {
    if !db.is_file() {
        bail!("database {} not found (it is usually `BookHeaven.db` in the Server's data folder)", db.display());
    }
    let side = |suffix: &str| {
        let mut s = db.as_os_str().to_os_string();
        s.push(suffix);
        PathBuf::from(s)
    };
    let wal = side("-wal");
    if std::fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
        bail!("{} exists and is not empty, so BookHeaven is probably running. {STOP_HINT}", wal.display());
    }
    let shm = side("-shm");
    if shm.exists() {
        bail!("{} exists, so BookHeaven is probably running. {STOP_HINT}", shm.display());
    }
    Ok(())
}

/// Opens an existing DB read-write (never creates one) with no busy wait and foreign keys on.
fn open_db(db: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .with_context(|| format!("opening {}", db.display()))?;
    conn.busy_timeout(std::time::Duration::ZERO)?;
    // EF Core enables foreign keys on its connections; do the same so a bad id fails loudly.
    conn.pragma_update(None, "foreign_keys", "ON").map_err(busy_to_stop)?;
    Ok(conn)
}

/// Turns SQLITE_BUSY/LOCKED into the "stop the container" message; passes other errors through.
fn busy_to_stop(e: rusqlite::Error) -> anyhow::Error {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
            anyhow!("the database is locked by another process, so BookHeaven is probably running. {STOP_HINT}")
        }
        _ => anyhow::Error::new(e).context("starting exclusive transaction"),
    }
}

/// Verifies every table/column in [`REQUIRED_SCHEMA`] exists; the error lists all that are missing.
pub fn check_schema(conn: &Connection) -> Result<()> {
    let mut missing = Vec::new();
    for (table, cols) in REQUIRED_SCHEMA {
        let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1)").map_err(busy_to_stop)?;
        let have: Vec<String> = stmt
            .query_map([table], |r| r.get::<_, String>(0))
            .map_err(busy_to_stop)?
            .collect::<rusqlite::Result<_>>()
            .map_err(busy_to_stop)?;
        if have.is_empty() {
            missing.push(format!("table {table}"));
            continue;
        }
        for c in *cols {
            if !have.iter().any(|h| h.eq_ignore_ascii_case(c)) {
                missing.push(format!("{table}.{c}"));
            }
        }
    }
    if !missing.is_empty() {
        bail!(
            "database schema does not match what book-meta expects (missing: {}). Nothing was changed. \
             The BookHeaven Server version may be newer or older than this tool supports.",
            missing.join(", ")
        );
    }
    Ok(())
}

/// KOReader-style partial MD5 used by BookHeaven for `FileHash`: 1024 bytes at offset 0, then at
/// `1024 << (2*i)` for i = 0..=10 while inside the file; lowercase hex. None for an empty file.
pub fn partial_md5(path: &Path) -> Result<Option<String>> {
    const STEP: u64 = 1024;
    const SIZE: u64 = 1024;
    let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let len = f.metadata()?.len();
    if len == 0 {
        return Ok(None);
    }
    let mut md5 = Md5::new();
    let offsets = std::iter::once(0).chain((0..=10).map(|i| STEP << (2 * i)).take_while(|o| *o < len));
    for off in offsets {
        let n = SIZE.min(len - off) as usize;
        let mut buf = vec![0u8; n];
        f.seek(SeekFrom::Start(off))?;
        f.read_exact(&mut buf)?;
        md5.update(&buf);
    }
    Ok(Some(md5.finalize().iter().map(|b| format!("{b:02x}")).collect()))
}

/// Normalizes an ISBN-13 and/or ISBN-10 pair to a single ISBN-13 key.
fn isbn13_key(isbn13: Option<&str>, isbn10: Option<&str>) -> Option<String> {
    let parsed = isbn13.and_then(classify_isbn).or_else(|| isbn10.and_then(classify_isbn))?;
    match parsed {
        Isbn::Thirteen(d) => Some(d),
        Isbn::Ten(d) => isbn10_to_13(&d),
    }
}

/// Extracts every EPUB/PDF under `from` (skipping hidden dirs such as `.book-meta-backup`);
/// unreadable files go to `report.file_errors`.
fn load_files(from: &Path, report: &mut SyncReport) -> Result<Vec<FileEntry>> {
    let mut paths = Vec::new();
    collect_books(from, None, &mut paths)?;
    paths.sort();
    let mut out = Vec::new();
    for path in paths {
        let loaded = (|| -> Result<FileEntry> {
            let ex = extract(&path)?;
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            let meta = ex.meta;
            Ok(FileEntry {
                format: if ext == "pdf" { 2 } else { 1 },
                stem_upper: path.file_stem().map(|s| s.to_string_lossy().to_uppercase()).unwrap_or_default(),
                hash: partial_md5(&path)?,
                isbn13: isbn13_key(meta.isbn13.as_deref(), meta.isbn10.as_deref()),
                norm_title: meta.title.as_deref().map(normalize).filter(|t| !t.is_empty()),
                meta,
                path: path.clone(),
            })
        })();
        match loaded {
            Ok(f) => out.push(f),
            Err(e) => report.file_errors.push((path, format!("{e:#}"))),
        }
    }
    Ok(out)
}

/// Reads a column as text whatever its storage class (TEXT, INTEGER, REAL); NULL and blobs give None.
fn text_col(row: &rusqlite::Row, idx: usize) -> rusqlite::Result<Option<String>> {
    Ok(match row.get::<_, Value>(idx)? {
        Value::Text(s) => Some(s),
        Value::Integer(i) => Some(i.to_string()),
        Value::Real(f) => Some(f.to_string()),
        Value::Null | Value::Blob(_) => None,
    })
}

/// Loads all books with their author and series names.
fn load_books(tx: &Transaction) -> Result<Vec<DbBook>> {
    let mut stmt = tx.prepare(
        "SELECT b.BookId, b.Title, a.Name, s.Name, b.SeriesIndex, b.Publisher, b.PublishedDate, b.Description,
                b.ISBN10, b.ISBN13, b.Language, b.Format, b.FileHash
         FROM Books b LEFT JOIN Authors a ON a.AuthorId = b.AuthorId LEFT JOIN Series s ON s.SeriesId = b.SeriesId
         ORDER BY b.Title, b.BookId",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(DbBook {
            book_id: text_col(r, 0)?.unwrap_or_default(),
            title: text_col(r, 1)?,
            author_name: text_col(r, 2)?,
            series_name: text_col(r, 3)?,
            series_index: text_col(r, 4)?,
            publisher: text_col(r, 5)?,
            published_date: text_col(r, 6)?,
            description: text_col(r, 7)?,
            isbn10: text_col(r, 8)?,
            isbn13: text_col(r, 9)?,
            language: text_col(r, 10)?,
            format: text_col(r, 11)?.and_then(|f| f.parse().ok()),
            file_hash: text_col(r, 12)?,
        })
    })?;
    rows.collect::<rusqlite::Result<_>>().context("reading Books")
}

/// Pairs files with books in stages (BookId file name, FileHash, ISBN, title+author). A pair is only
/// accepted when it is unique on both sides among the still-unmatched items; formats must agree.
/// Returns (file index, book index, kind); leftovers are recorded in the report.
fn match_books(files: &[FileEntry], books: &[DbBook], report: &mut SyncReport) -> Vec<(usize, usize, MatchKind)> {
    type Pred = fn(&FileEntry, &DbBook) -> bool;
    let stages: [(MatchKind, Pred); 4] = [
        (MatchKind::BookId, |f, b| !b.book_id.is_empty() && f.stem_upper == b.book_id.to_uppercase()),
        (MatchKind::FileHash, |f, b| match (&f.hash, &b.file_hash) {
            (Some(h), Some(bh)) => h.eq_ignore_ascii_case(bh),
            _ => false,
        }),
        (MatchKind::Isbn, |f, b| f.isbn13.is_some() && f.isbn13 == b.isbn13_key()),
        (MatchKind::TitleAuthor, |f, b| {
            let (Some(ft), Some(bt)) = (&f.norm_title, b.title.as_deref()) else { return false };
            let (Some(fa), Some(ba)) = (f.meta.authors.first(), b.author_name.as_deref()) else { return false };
            *ft == normalize(bt) && same_author(fa, ba)
        }),
    ];
    let mut file_done = vec![false; files.len()];
    let mut book_done = vec![false; books.len()];
    let mut pairs = Vec::new();
    for (kind, pred) in stages {
        let ok = |fi: usize, bi: usize| {
            let fmt_ok = books[bi].format.is_none_or(|f| !(1..=2).contains(&f) || f == files[fi].format);
            fmt_ok && pred(&files[fi], &books[bi])
        };
        let mut found = Vec::new();
        for fi in (0..files.len()).filter(|i| !file_done[*i]) {
            let cands: Vec<usize> = (0..books.len()).filter(|bi| !book_done[*bi] && ok(fi, *bi)).collect();
            if let [bi] = cands[..] {
                let rivals = (0..files.len()).filter(|f| !file_done[*f] && ok(*f, bi)).count();
                if rivals == 1 {
                    found.push((fi, bi));
                }
            }
        }
        for (fi, bi) in found {
            file_done[fi] = true;
            book_done[bi] = true;
            pairs.push((fi, bi, kind));
        }
    }
    report.unmatched_files =
        files.iter().zip(&file_done).filter(|(_, d)| !**d).map(|(f, _)| f.path.clone()).collect();
    report.unmatched_books = books
        .iter()
        .zip(&book_done)
        .filter(|(_, d)| !**d)
        .map(|(b, _)| UnmatchedBook { book_id: b.book_id.clone(), title: b.title.clone() })
        .collect();
    pairs
}

/// Formats a series index as EF Core stores decimals (`0.0###...`): 5 -> "5.0", 2.5 -> "2.5".
pub fn format_decimal(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// Converts a metadata date ("2009", "2009-09", "2009-09-01", or a longer ISO string) to the
/// EF DateTime text form "yyyy-MM-dd 00:00:00"; also returns how many leading chars are significant
/// for comparison (4 for a bare year, else 10). None when the date is not recognizable.
pub fn to_db_date(date: &str) -> Option<(String, usize)> {
    let d = date.trim();
    let digits = |s: &str, n: usize| s.len() == n && s.chars().all(|c| c.is_ascii_digit());
    let year = d.get(..4).filter(|y| digits(y, 4))?;
    let month = d.get(5..7).filter(|m| d.as_bytes().get(4) == Some(&b'-') && digits(m, 2));
    let day = d.get(8..10).filter(|x| month.is_some() && d.as_bytes().get(7) == Some(&b'-') && digits(x, 2));
    match (month, day) {
        (Some(m), Some(x)) => Some((format!("{year}-{m}-{x} 00:00:00"), 10)),
        (Some(m), None) => Some((format!("{year}-{m}-01 00:00:00"), 7)),
        _ => Some((format!("{year}-01-01 00:00:00"), 4)),
    }
}

/// Current local time in .NET's DateTimeOffset text form `yyyy-MM-dd HH:mm:ss.FFFFFFFzzz`.
fn now_offset() -> String {
    let now = chrono::Local::now();
    let frac = format!("{:07}", now.timestamp_subsec_nanos() / 100);
    let frac = frac.trim_end_matches('0');
    let dot = if frac.is_empty() { String::new() } else { format!(".{frac}") };
    format!("{}{dot}{}", now.format("%Y-%m-%d %H:%M:%S"), now.format("%:z"))
}

/// Finds an existing row id by case-insensitive name (SQLite `upper()`, as the Server's lookups do).
fn find_by_name(tx: &Transaction, table: &str, id_col: &str, name: &str) -> Result<Option<String>> {
    let sql = format!("SELECT {id_col} FROM {table} WHERE upper(Name) = upper(?1) ORDER BY rowid LIMIT 1");
    let mut stmt = tx.prepare(&sql)?;
    let mut rows = stmt.query([name])?;
    match rows.next()? {
        Some(r) => Ok(text_col(r, 0)?),
        None => Ok(None),
    }
}

/// Resolves a name to an existing row id, or plans a new row (uppercase v4 Guid) shared across books.
fn resolve_id(
    tx: &Transaction,
    table: &str,
    id_col: &str,
    name: &str,
    created: &mut Vec<(String, String)>,
    cache: &mut HashMap<String, String>,
) -> Result<String> {
    let key = name.to_uppercase();
    if let Some(id) = cache.get(&key) {
        return Ok(id.clone());
    }
    let id = match find_by_name(tx, table, id_col, name)? {
        Some(id) => id,
        None => {
            let id = uuid::Uuid::new_v4().to_string().to_uppercase();
            created.push((id.clone(), name.to_string()));
            id
        }
    };
    cache.insert(key, id.clone());
    Ok(id)
}

/// Builds each matched book's field changes and column assignments, and the author/series rows
/// to create. Only fields with a non-empty file value that differs from the DB are changed.
fn plan(
    tx: &Transaction,
    files: &[FileEntry],
    books: &[DbBook],
    pairs: &[(usize, usize, MatchKind)],
    report: &mut SyncReport,
) -> Result<()> {
    let mut author_ids = HashMap::new();
    let mut series_ids = HashMap::new();
    for &(fi, bi, kind) in pairs {
        let (f, b, m) = (&files[fi], &books[bi], &files[fi].meta);
        let mut changes = Vec::new();
        let mut sets: Vec<(&'static str, String)> = Vec::new();
        let val = |o: &Option<String>| o.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);

        let mut text_field = |field: &'static str, col: &'static str, new: Option<String>, old: &Option<String>, ci: bool| {
            if let Some(new) = new {
                let same = old.as_deref().is_some_and(|o| if ci { o.eq_ignore_ascii_case(&new) } else { o == new });
                if !same {
                    changes.push(FieldChange { field, old: old.clone(), new: new.clone() });
                    sets.push((col, new));
                }
            }
        };
        text_field("Title", "Title", val(&m.title), &b.title, false);
        text_field("Publisher", "Publisher", val(&m.publisher), &b.publisher, false);
        text_field("Description", "Description", val(&m.description), &b.description, false);
        text_field("Language", "Language", val(&m.language), &b.language, true);
        let isbn13 = m.isbn13.as_deref().and_then(classify_isbn).and_then(|i| match i {
            Isbn::Thirteen(d) => Some(d),
            Isbn::Ten(_) => None,
        });
        let isbn10 = m.isbn10.as_deref().and_then(classify_isbn).and_then(|i| match i {
            Isbn::Ten(d) => Some(d),
            Isbn::Thirteen(_) => None,
        });
        let digits = |o: &Option<String>| o.as_deref().map(|s| s.replace(['-', ' '], "").to_uppercase());
        text_field("ISBN13", "ISBN13", isbn13.filter(|n| digits(&b.isbn13).as_ref() != Some(n)), &b.isbn13, false);
        text_field("ISBN10", "ISBN10", isbn10.filter(|n| digits(&b.isbn10).as_ref() != Some(n)), &b.isbn10, false);

        if let Some((date, sig)) = m.date.as_deref().and_then(to_db_date) {
            let same = b.published_date.as_deref().is_some_and(|o| o.get(..sig) == date.get(..sig));
            if !same {
                changes.push(FieldChange { field: "PublishedDate", old: b.published_date.clone(), new: date.clone() });
                sets.push(("PublishedDate", date));
            }
        }

        if let Some(author) = m.authors.first().map(|a| a.trim()).filter(|a| !a.is_empty()) {
            let same = b.author_name.as_deref().is_some_and(|o| o.trim().to_uppercase() == author.to_uppercase());
            if !same {
                let id = resolve_id(tx, "Authors", "AuthorId", author, &mut report.new_authors, &mut author_ids)?;
                changes.push(FieldChange { field: "Author", old: b.author_name.clone(), new: author.to_string() });
                sets.push(("AuthorId", id));
            }
        }

        if let Some(series) = val(&m.series) {
            let same = b.series_name.as_deref().is_some_and(|o| o.trim().to_uppercase() == series.to_uppercase());
            if !same {
                let id = resolve_id(tx, "Series", "SeriesId", &series, &mut report.new_series, &mut series_ids)?;
                changes.push(FieldChange { field: "Series", old: b.series_name.clone(), new: series.clone() });
                sets.push(("SeriesId", id));
            }
            if let Some(idx) = m.series_index {
                let old = b.series_index.as_deref().and_then(|s| s.trim().parse::<f64>().ok());
                if old.is_none_or(|o| (o - idx).abs() > 1e-9) {
                    let new = format_decimal(idx);
                    changes.push(FieldChange { field: "SeriesIndex", old: b.series_index.clone(), new: new.clone() });
                    sets.push(("SeriesIndex", new));
                }
            }
        }

        report.books.push(BookSync {
            book_id: b.book_id.clone(),
            db_title: b.title.clone(),
            file: f.path.clone(),
            matched_by: kind,
            changes,
            sets,
        });
    }
    Ok(())
}

/// Copies the DB to `<db>.book-meta-<unix-ts>.bak` (refusing to overwrite) and returns the path.
/// Called inside the exclusive transaction before any write, with no WAL content, so the main file
/// is a complete, consistent snapshot.
fn backup(db: &Path) -> Result<PathBuf> {
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut name = db.as_os_str().to_os_string();
    name.push(format!(".book-meta-{ts}.bak"));
    let path = PathBuf::from(name);
    if path.exists() {
        bail!("backup {} already exists; wait a second and retry", path.display());
    }
    std::fs::copy(db, &path).with_context(|| format!("backing up the database to {}", path.display()))?;
    Ok(path)
}

/// Inserts planned authors/series and updates changed books (setting `UpdatedAt` on every row
/// added or modified that has it, as the Server's `SaveChangesAsync` does).
fn write(tx: &Transaction, report: &SyncReport) -> Result<()> {
    let now = now_offset();
    for (id, name) in &report.new_authors {
        tx.execute(
            "INSERT INTO Authors (AuthorId, Name, Biography, ImageUrl, UpdatedAt) VALUES (?1, ?2, NULL, NULL, ?3)",
            [id, name, &now],
        )
        .with_context(|| format!("creating author {name}"))?;
    }
    for (id, name) in &report.new_series {
        tx.execute("INSERT INTO Series (SeriesId, Name) VALUES (?1, ?2)", [id, name])
            .with_context(|| format!("creating series {name}"))?;
    }
    for b in report.books.iter().filter(|b| !b.sets.is_empty()) {
        let assigns: Vec<String> = b.sets.iter().map(|(c, _)| format!("{c} = ?")).collect();
        let sql = format!("UPDATE Books SET {}, UpdatedAt = ? WHERE BookId = ?", assigns.join(", "));
        let mut params: Vec<&str> = b.sets.iter().map(|(_, v)| v.as_str()).collect();
        params.push(&now);
        params.push(&b.book_id);
        let n = tx
            .execute(&sql, rusqlite::params_from_iter(params))
            .with_context(|| format!("updating book {}", b.book_id))?;
        if n != 1 {
            bail!("expected to update 1 row for book {}, updated {n}; rolled back", b.book_id);
        }
    }
    Ok(())
}

/// Shortens a value for display, keeping it on one line.
fn short(s: &str) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() > 70 {
        format!("{}...", one_line.chars().take(67).collect::<String>())
    } else {
        one_line
    }
}

/// Renders the per-book diff and a summary for the terminal.
pub fn render_report(r: &SyncReport) -> String {
    let mut out = String::new();
    for b in r.books.iter().filter(|b| !b.changes.is_empty()) {
        out.push_str(&format!(
            "{} [{}] <- {} (matched by {})\n",
            b.db_title.as_deref().unwrap_or("(no title)"),
            b.book_id,
            b.file.display(),
            b.matched_by.label()
        ));
        for c in &b.changes {
            let old = c.old.as_deref().map(short).unwrap_or_else(|| "(empty)".into());
            out.push_str(&format!("  {}: {} -> {}\n", c.field, old, short(&c.new)));
        }
    }
    for (_, name) in &r.new_authors {
        out.push_str(&format!("new author: {name}\n"));
    }
    for (_, name) in &r.new_series {
        out.push_str(&format!("new series: {name}\n"));
    }
    for b in &r.unmatched_books {
        out.push_str(&format!("unmatched book: {} [{}]\n", b.title.as_deref().unwrap_or("(no title)"), b.book_id));
    }
    for f in &r.unmatched_files {
        out.push_str(&format!("unmatched file: {}\n", f.display()));
    }
    for (f, e) in &r.file_errors {
        out.push_str(&format!("unreadable file: {}: {e}\n", f.display()));
    }
    let verb = if r.dry_run { "would change" } else { "changed" };
    out.push_str(&format!(
        "{} matched, {} {verb}, {} unmatched books, {} unmatched files{}\n",
        r.books.len(),
        r.changed_count(),
        r.unmatched_books.len(),
        r.unmatched_files.len(),
        if r.dry_run { " (dry run, nothing written)" } else { "" }
    ));
    if let Some(b) = &r.backup {
        out.push_str(&format!("backup: {}\n", b.display()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decimals format like EF Core's SQLite provider.
    #[test]
    fn decimal_format() {
        assert_eq!(format_decimal(5.0), "5.0");
        assert_eq!(format_decimal(2.5), "2.5");
    }

    /// Dates normalize to EF DateTime text with the right significant prefix.
    #[test]
    fn date_format() {
        assert_eq!(to_db_date("2009-09-01"), Some(("2009-09-01 00:00:00".into(), 10)));
        assert_eq!(to_db_date("2009-09-01T00:00:00Z"), Some(("2009-09-01 00:00:00".into(), 10)));
        assert_eq!(to_db_date("1902"), Some(("1902-01-01 00:00:00".into(), 4)));
        assert_eq!(to_db_date("1902-03"), Some(("1902-03-01 00:00:00".into(), 7)));
        assert_eq!(to_db_date("unknown"), None);
    }

    /// UpdatedAt uses .NET DateTimeOffset text form.
    #[test]
    fn offset_format() {
        let s = now_offset();
        assert_eq!(&s[4..5], "-");
        assert_eq!(&s[10..11], " ");
        assert!(s.contains(':'));
        let tz = &s[s.len() - 6..];
        assert!(tz.starts_with('+') || tz.starts_with('-'), "{s}");
    }

    /// Partial MD5 equals the plain MD5 for a file under 1 KiB (only the head sample is taken).
    #[test]
    fn partial_md5_small_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.bin");
        std::fs::write(&p, b"abc").unwrap();
        // Samples: offset 0 (3 bytes); offset 1024 is past the end, so only one sample.
        assert_eq!(partial_md5(&p).unwrap().as_deref(), Some("900150983cd24fb0d6963f7d28e17f72"));
        std::fs::write(&p, b"").unwrap();
        assert_eq!(partial_md5(&p).unwrap(), None);
    }

    /// For a file over 1 KiB, the head and the 1024 offset are both hashed.
    #[test]
    fn partial_md5_samples() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.bin");
        let data: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&p, &data).unwrap();
        let mut h = Md5::new();
        h.update(&data[0..1024]);
        h.update(&data[1024..2048]);
        h.update(&data[4096..5000]);
        let want: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(partial_md5(&p).unwrap(), Some(want));
    }
}
