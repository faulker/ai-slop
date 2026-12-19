# book-meta guide

Prerequisites, every command, the BookHeaven workflow, safety, and limits.

[Back to README](../README.md)

Fills in metadata for EPUB and PDF files so they look right in [BookHeaven](https://github.com/BookHeaven/BookHeaven.Server). It looks up books on [Hardcover](https://hardcover.app/) and writes title, authors, series, publisher, date, description, ISBN and language into each file.

Originals are always backed up first.


## How it works

1. Reads embedded metadata, then looks for an ISBN in the text and the filename.
2. Runs local OCR (tesseract) on scanned PDFs.
3. Calls Claude only if it is still unsure. Skip this with `--no-ai`.
4. Searches Hardcover (and Google Books as a fallback) and scores the candidates. The scan table tags each match with its provider: `[hc]` for Hardcover, `[gb]` for Google Books.
5. Books above the threshold (default 0.85) are applied automatically.
6. Everything else goes into a review queue for you to check in a TUI.

## Prerequisites

- Rust (stable)
- Poppler and tesseract:

  ```sh
  brew install poppler tesseract
  ```

- A Hardcover API token (optional, but recommended: it is the only source of series data). Sign in and get one at https://hardcover.app/account/api

  ```sh
  export HARDCOVER_API_TOKEN=...
  ```

  Without it, `scan` prints one warning and runs on Google Books only, so no series or series index is filled in.

- A Google Books API key (optional). Google Books works without a key at low volume. For heavier use, create a key in the [Google Cloud console](https://console.cloud.google.com/): create or pick a project, enable the "Books API", then create an API key under Credentials.

  ```sh
  export GOOGLE_BOOKS_API_KEY=...
  ```

- An Anthropic API key from https://console.anthropic.com/

  ```sh
  export ANTHROPIC_API_KEY=sk-ant-...
  ```

You do not need `ANTHROPIC_API_KEY` if you run with `--no-ai`.

Optional overrides: `BOOK_META_PDFTOPPM` and `BOOK_META_TESSERACT` point to the binaries if they are not on your PATH.

## Usage

### scan

Always do a dry run first. It writes nothing.

```sh
book-meta scan ~/Books --dry-run
```

Then write the fixed copies to a folder:

```sh
book-meta scan ~/Books --out ./fixed
```

Useful flags:

- `--threshold <0-1>` sets the auto-apply cutoff (default 0.85).
- `--model <id>` picks the Claude model for the AI fallback (default `claude-haiku-5-5`).
- `--backup-dir <dir>` sets where originals go.
- `--json` prints machine-readable output.

Without `--out`, files are edited in place.

### review

Opens the queue (`./book-meta-review.json` by default) in a TUI.

| Key | Action |
| --- | --- |
| `j` / `k` or arrows | Next / previous item |
| `h` / `l` or `[` / `]` | Previous / next candidate |
| `e` | Edit a field |
| `/` | Search Hardcover (or Google Books when no token is set) |
| `a` | Accept the current candidate |
| `s` | Skip |
| `w` | Write accepted items and quit |
| `q` or Esc | Quit (press twice if items are accepted but not written) |

While editing: type, `Tab` for the next field, `Enter` to save the field, `Esc` to cancel.

Run `book-meta review --out ./fixed` to write the fixed copies to a folder instead of editing in place. Add `--dry-run` to keep accepted items queued without writing.

### sync

Updates an existing BookHeaven database from already-fixed files. See the workflow below.

```sh
book-meta sync --db <data>/BookHeaven.db --from ./fixed --dry-run
book-meta sync --db <data>/BookHeaven.db --from ./fixed
```

## BookHeaven workflow

For new books:

1. Dry run: `book-meta scan ~/Books --dry-run`
2. Fix the files: `book-meta scan ~/Books --out ./fixed`
3. Check the queue: `book-meta review --out ./fixed`
4. Copy the files from `./fixed` into BookHeaven's import folder (mapped to `/app/import` in the container). Keep `./fixed`: BookHeaven moves imported files out of the import folder, and `sync` needs the same files to match books by hash.

For books that are already imported, especially PDF series:

1. Stop the BookHeaven container first. `sync` refuses to run if the server looks active.
2. Dry run: `book-meta sync --db <data>/BookHeaven.db --from ./fixed --dry-run` (or point `--from` at BookHeaven's own books folder after running `scan` on a copy of it)
3. Run it for real: `book-meta sync --db <data>/BookHeaven.db --from ./fixed`
4. Restart the container.

Why sync exists: BookHeaven reads `calibre:series` from EPUBs, but PDFs have no series field. The Server API cannot edit books, so the only way to fix already-imported PDF series is to update the database directly.

## Safety

- **Backups:** originals go to `.book-meta-backup/` next to each file (or `--backup-dir`). Before a sync write, the database is copied to `<db>.book-meta-<unix-time>.bak`.
- **Dry runs:** `scan --dry-run` and `sync --dry-run` change nothing. `sync --dry-run` also skips the database backup.
- **Server running:** `sync` refuses to write while the Server looks active (WAL/SHM files present, or the database is locked). Stop the container first.
- **Sync scope:** sync only changes metadata columns. It never touches book IDs, formats or file hashes, so files and covers stay linked.

## Limits

- No cover fetching or replacement.
- EPUB and PDF only.
- PDF authors are written as one string when a book has several.
- Google Books is queried only when Hardcover is missing, finds nothing, or is below the confidence threshold, plus once per book to fill gaps (description, publisher, date, ISBNs, language) in a confident Hardcover match. Hardcover values are never overwritten and series always comes from Hardcover. A Google failure (for example a quota error) is a per-book warning. Responses are cached in `~/Library/Caches/book-meta/google-books/` on macOS; the API key is never cached or printed.
- Hardcover allows about 60 requests per minute. The tool waits 1 second between requests. Responses are cached on disk, in `~/Library/Caches/book-meta/hardcover/` on macOS.
