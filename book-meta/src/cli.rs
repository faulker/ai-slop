//! Command-line interface: clap definitions for `scan`, `review` and `sync`.

use crate::review_queue::{ReviewQueue, QUEUE_FILE};
use crate::scan::{render_summary, scan, Deps, ScanOptions};
use crate::sync::{render_report, sync, SyncOptions};
use crate::tui::state::ReviewState;
use crate::writer::WriteOptions;
use anyhow::{bail, Result};
use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

/// Top-level CLI parser.
#[derive(Debug, Parser)]
#[command(name = "book-meta", version, about = "Auto-discover EPUB/PDF metadata for BookHeaven")]
pub struct Cli {
    /// Subcommand to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Available subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Scan a folder of EPUB/PDF files, fix metadata, queue low-confidence books for review.
    Scan(ScanArgs),
    /// Review queued books in an interactive TUI.
    Review(ReviewArgs),
    /// Update a BookHeaven Server SQLite DB from processed results.
    Sync(SyncArgs),
}

/// Arguments for `scan`.
#[derive(Debug, Args)]
pub struct ScanArgs {
    /// Folder to scan recursively.
    pub dir: PathBuf,
    /// Minimum match confidence (0-1) to auto-apply.
    #[arg(long, default_value_t = 0.85)]
    pub threshold: f32,
    /// Do not write any files.
    #[arg(long)]
    pub dry_run: bool,
    /// Never call the Claude API.
    #[arg(long)]
    pub no_ai: bool,
    /// Copy fixed files here instead of editing in place.
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Emit machine-readable JSON.
    #[arg(long)]
    pub json: bool,
    /// Where originals are backed up before modification.
    #[arg(long)]
    pub backup_dir: Option<PathBuf>,
    /// Claude model id used for the AI fallback.
    #[arg(long)]
    pub model: Option<String>,
}

/// Arguments for `review`.
#[derive(Debug, Args)]
pub struct ReviewArgs {
    /// Review queue file (defaults to book-meta-review.json).
    pub queue: Option<PathBuf>,
    /// Do not write any files (accepted items stay queued).
    #[arg(long)]
    pub dry_run: bool,
    /// Copy fixed files here instead of editing in place.
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Where originals are backed up before modification.
    #[arg(long)]
    pub backup_dir: Option<PathBuf>,
}

/// Arguments for `sync`.
#[derive(Debug, Args)]
pub struct SyncArgs {
    /// Path to the BookHeaven Server SQLite database (`BookHeaven.db`). Stop the Server first.
    #[arg(long)]
    pub db: PathBuf,
    /// Folder of already-fixed EPUB/PDF files to read metadata from (e.g. the `scan --out` folder,
    /// or a copy of the Server's `books` folder after `scan`).
    #[arg(long)]
    pub from: PathBuf,
    /// Show the diff without changing anything (no backup either).
    #[arg(long)]
    pub dry_run: bool,
}

/// Dispatches a parsed CLI to its handler.
pub fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Scan(args) => run_scan(args),
        Command::Review(args) => run_review(args),
        Command::Sync(args) => run_sync(args),
    }
}

/// Runs `review`: loads the queue (default `./book-meta-review.json`) and opens the TUI.
fn run_review(args: ReviewArgs) -> Result<()> {
    let path = args.queue.unwrap_or_else(|| PathBuf::from(QUEUE_FILE));
    if !path.exists() {
        bail!("review queue {} not found; run `book-meta scan <dir>` first or pass a queue path", path.display());
    }
    let queue = ReviewQueue::load(&path)?;
    if queue.items.is_empty() {
        println!("Review queue {} is empty; nothing to review.", path.display());
        return Ok(());
    }
    let opts = WriteOptions { dry_run: args.dry_run, backup_dir: args.backup_dir, out_dir: args.out };
    crate::tui::run(ReviewState::new(queue, path), opts)
}

/// Runs `sync`: updates the BookHeaven DB from the files in `--from` and prints the per-book diff.
fn run_sync(args: SyncArgs) -> Result<()> {
    let opts = SyncOptions { db: args.db, from: args.from, dry_run: args.dry_run };
    let report = sync(&opts)?;
    print!("{}", render_report(&report));
    Ok(())
}

/// Runs `scan`: builds real dependencies (Hardcover optional, with a warning), scans, prints.
fn run_scan(args: ScanArgs) -> Result<()> {
    let deps = Deps::from_env(args.model)?;
    let opts = ScanOptions {
        threshold: args.threshold,
        dry_run: args.dry_run,
        no_ai: args.no_ai,
        out_dir: args.out,
        backup_dir: args.backup_dir,
    };
    let report = scan(&args.dir, &opts, &deps)?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print!("{}", render_summary(&report));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies the clap definitions are internally consistent.
    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    /// Verifies scan defaults and flags parse.
    #[test]
    fn scan_parses() {
        let cli = Cli::parse_from(["book-meta", "scan", "books", "--dry-run", "--no-ai"]);
        match cli.command {
            Command::Scan(a) => {
                assert!(a.dry_run && a.no_ai);
                assert!((a.threshold - 0.85).abs() < f32::EPSILON);
            }
            _ => panic!("expected scan"),
        }
    }

    /// Verifies sync requires --db and --from and parses --dry-run.
    #[test]
    fn sync_parses() {
        let cli = Cli::parse_from(["book-meta", "sync", "--db", "x.db", "--from", "books", "--dry-run"]);
        match cli.command {
            Command::Sync(a) => assert!(a.dry_run && a.from.as_os_str() == "books"),
            _ => panic!("expected sync"),
        }
        assert!(Cli::try_parse_from(["book-meta", "sync", "--db", "x.db"]).is_err());
    }
}
