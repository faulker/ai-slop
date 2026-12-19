//! Writers: apply metadata to files (with backups) for EPUB and PDF.

pub mod epub;
pub mod pdf;

use crate::extract::extract;
use crate::model::BookMeta;
use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};

/// Options controlling how [`apply`] writes.
#[derive(Debug, Clone, Default)]
pub struct WriteOptions {
    /// Write nothing; only report the field changes.
    pub dry_run: bool,
    /// Where to back up the original (default `<file's dir>/.book-meta-backup/`).
    pub backup_dir: Option<PathBuf>,
    /// Write a modified copy here and leave the source untouched.
    pub out_dir: Option<PathBuf>,
}

/// One field that would change.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDiff {
    /// Field name, e.g. "title".
    pub field: &'static str,
    /// Current value (from `extract`), if any.
    pub old: Option<String>,
    /// New value.
    pub new: String,
}

/// What [`apply`] did (or would do on a dry run).
#[derive(Debug, Clone, Default)]
pub struct WriteOutcome {
    /// Fields whose value differs from the current extract result.
    pub changes: Vec<FieldDiff>,
    /// Backup copy of the original, when written in place.
    pub backup: Option<PathBuf>,
    /// File that was modified (the source, or the copy in `out_dir`); None on dry run.
    pub written: Option<PathBuf>,
}

/// Lists fields in `new` that have a value differing from `old`.
fn diff(old: &BookMeta, new: &BookMeta) -> Vec<FieldDiff> {
    let mut out = Vec::new();
    let mut push = |field: &'static str, o: Option<String>, n: Option<String>| {
        if let Some(n) = n.filter(|s| !s.trim().is_empty()) {
            if o.as_deref() != Some(n.as_str()) {
                out.push(FieldDiff { field, old: o, new: n });
            }
        }
    };
    push("title", old.title.clone(), new.title.clone());
    push(
        "authors",
        (!old.authors.is_empty()).then(|| old.authors.join(", ")),
        (!new.authors.is_empty()).then(|| new.authors.join(", ")),
    );
    push("series", old.series.clone(), new.series.clone());
    push("series_index", old.series_index.map(|v| v.to_string()), new.series_index.map(|v| v.to_string()));
    push("publisher", old.publisher.clone(), new.publisher.clone());
    push("date", old.date.clone(), new.date.clone());
    push("description", old.description.clone(), new.description.clone());
    push("isbn10", old.isbn10.clone(), new.isbn10.clone());
    push("isbn13", old.isbn13.clone(), new.isbn13.clone());
    push("language", old.language.clone(), new.language.clone());
    out
}

/// Picks a backup path in `dir` for `name`, adding a unix-timestamp (and counter) suffix if taken.
fn backup_path(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut n = 0;
    loop {
        let suffix = if n == 0 { format!("{ts}") } else { format!("{ts}-{n}") };
        let mut s = name.to_os_string();
        s.push(format!(".{suffix}"));
        let p = dir.join(s);
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

/// Applies `meta` to the book at `path`, dispatching on extension.
/// Dry run writes nothing. With `out_dir` the source is copied there and only the copy is changed.
/// Otherwise the original is backed up first, then modified in place.
pub fn apply(path: &Path, meta: &BookMeta, opts: &WriteOptions) -> Result<WriteOutcome> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if ext != "epub" && ext != "pdf" {
        bail!("unsupported file type '.{ext}' for {}", path.display());
    }
    let name = path.file_name().ok_or_else(|| anyhow!("no file name in {}", path.display()))?;
    let current = extract(path)?;
    let mut outcome = WriteOutcome { changes: diff(&current.meta, meta), ..Default::default() };
    if opts.dry_run {
        return Ok(outcome);
    }

    let target = if let Some(out) = &opts.out_dir {
        std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
        let dest = out.join(name);
        if dest.exists() {
            bail!("{} already exists; refusing to overwrite", dest.display());
        }
        std::fs::copy(path, &dest).with_context(|| format!("copying to {}", dest.display()))?;
        dest
    } else {
        let dir = match &opts.backup_dir {
            Some(d) => d.clone(),
            None => path.parent().unwrap_or(Path::new(".")).join(".book-meta-backup"),
        };
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let backup = backup_path(&dir, name);
        std::fs::copy(path, &backup).with_context(|| format!("backing up to {}", backup.display()))?;
        outcome.backup = Some(backup);
        path.to_path_buf()
    };

    match ext.as_str() {
        "epub" => epub::write_epub(&target, meta)?,
        _ => pdf::write_pdf(&target, meta)?,
    }
    outcome.written = Some(target);
    Ok(outcome)
}
