# Plan: book-meta, auto-discovered ebook metadata for BookHeaven


## Background
BookHeaven is a self-hosted ebook ecosystem: [BookHeaven.Server](https://github.com/BookHeaven/BookHeaven.Server) (.NET, SQLite in `/app/data`) manages the library, and [BookHeaven.Reader](https://github.com/BookHeaven/BookHeaven.Reader) (Android, EPUB + PDF only) downloads books from it. Many books arrive with missing or junk metadata (no series, "Unknown" author, filename as title). This tool fixes that automatically.

How BookHeaven reads metadata (verified in source, Dec 2026):
- **Import:** Server watches `/app/import` (`Features/Files/Services/ImportFolderWatcher.cs`) and reads metadata from the file via [BookHeaven.EbookManager](https://github.com/BookHeaven/BookHeaven.EbookManager).
- **EPUB:** OPF `dc:title`, `dc:creator`, `dc:language`, `dc:publisher`, `dc:date`, `dc:identifier` (ISBN etc.), `dc:description`, and series from `<meta name="calibre:series">` / `<meta name="calibre:series_index">` (`Extensions/EbookExtensions.cs:19-20`). EPUB3 `belongs-to-collection` is NOT read.
- **PDF:** only Info dict Title, Author, Subject (as synopsis) (`Formats/Pdf/Services/PdfReader.cs:37-39`). No series, no ISBN.
- **Server API** is read-only for books (`GET /books`; no update/upload endpoint). So PDF series and post-import fixes require writing the Server's SQLite DB directly.
- **Server DB schema** ([BookHeaven.Core](https://github.com/BookHeaven/BookHeaven.Core) `Entities/`): `Book` (BookId, Title, AuthorId, SeriesId, SeriesIndex, Publisher, PublishedDate, Description, ISBN10, ISBN13, ASIN, UUID, Language, Format, FileHash), `Author` (AuthorId, Name, ...), `Series` (SeriesId, Name). Guid keys. EF Core migrations live in BookHeaven.Core `Migrations/` (see `docs/bookheaven-schema.md`).

Metadata source: [Hardcover](https://hardcover.app/) GraphQL API (`https://api.hardcover.app/v1/graphql`, bearer token). User has API access.

Stack: new Rust subproject in the ai-slop monorepo (`~/Dev/ai-slop/book-meta/`), CLI plus a ratatui review TUI, following sibling Rust projects (e.g. `humble-game-check/`, `BookmarkCleaner/`) for crate choices and layout. `cargo test` for tests.

## Goal
A `book-meta` binary that, given a folder of EPUB/PDF files:
1. Extracts what it can locally (embedded metadata, ISBNs in text/copyright page, filename), runs local OCR (tesseract) on scanned PDFs, and only calls Claude when confidence is still low.
2. Looks up candidates on Hardcover and scores them (title, author, ISBN, series).
3. Auto-applies matches above a configurable confidence threshold; queues the rest for review in a TUI (current vs proposed, pick candidate, edit, skip).
4. Writes title, author(s), series + index, publisher, date, description, ISBN, language into the file (EPUB OPF with `calibre:series`; PDF Info dict), always backing up the original first.
5. Optionally (`book-meta sync`) updates an existing BookHeaven Server SQLite DB, including PDF series, with the container stopped and a DB backup taken first.

Done = running `book-meta scan <dir>` on a sample library produces correct metadata that BookHeaven Server shows after import, and `book-meta sync --db <path>` updates already-imported books.

**Out of scope:** cover fetching/replacement, formats other than EPUB/PDF, upstream PRs to BookHeaven, a Hardcover provider inside the Server, running as a daemon/watcher, GUI beyond the TUI.

## References
- https://github.com/BookHeaven/BookHeaven.Reader
- https://github.com/BookHeaven/BookHeaven.Server (`Features/Files/Services/ImportFolderWatcher.cs`, `Features/Api/Endpoints/`, `Migrations/DatabaseContextModelSnapshot.cs`, `Features/Metadata/` for how they score Google Books/OpenLibrary)
- https://github.com/BookHeaven/BookHeaven.EbookManager (`Extensions/EbookExtensions.cs`, `Formats/Epub/XML/Package.cs`, `Formats/Pdf/Services/PdfReader.cs`, `PdfWriter.cs`)
- https://github.com/BookHeaven/BookHeaven.Core (`Entities/Book.cs`, `Author.cs`, `Series.cs`, `DatabaseContext.cs`)
- Hardcover API docs: https://docs.hardcover.app/api/getting-started/
- Claude Messages API (use `claude-api` skill for current model ids; default `claude-haiku-5-5` for extraction, configurable)
- Sibling conventions: `~/Dev/ai-slop/humble-game-check/`, `~/Dev/ai-slop/BookmarkCleaner/`

## Role
You are a task manager agent. You do not implement tasks yourself -- you delegate each step to a subagent, verify its output against the acceptance criteria below, and decide whether to proceed, retry, or escalate.

## Plan
The following steps must be completed in order:
1. **Scaffold** (`implementer` / sonnet)
   Create `book-meta/` with Cargo.toml (clap, tokio, reqwest+rustls, serde, anyhow/thiserror, zip, quick-xml, lopdf, rusqlite, ratatui+crossterm, strsim, tempfile for tests), module layout `src/{main.rs, cli.rs, model.rs, extract/, ocr.rs, ai.rs, hardcover.rs, matcher.rs, writer/, sync.rs, tui/}`, a shared `BookMeta` struct (title, authors, series, series_index, publisher, date, description, isbn10/13, language, plus per-field source + confidence). Add `tests/fixtures/` with small generated EPUB and PDF samples (good metadata, junk metadata, no metadata, scanned/image-only PDF). Copy this plan to `book-meta/PLAN-book-meta.md`. Add one line for book-meta to the root `CLAUDE.md` subproject list.
2. **Local extraction** (`implementer` / sonnet)
   `extract/epub.rs`: parse container.xml then OPF, read all fields incl. `calibre:series` and EPUB3 `belongs-to-collection`, pull text of first ~10 spine docs. `extract/pdf.rs`: Info dict + XMP, text of first ~10 pages. `extract/heuristics.rs`: ISBN-10/13 detection with checksum validation, filename parsing (`Author - Series 03 - Title.epub` style), junk detection ("Unknown", "Microsoft Word - x.doc", title == filename, etc.).
3. **OCR fallback** (`implementer` / sonnet)
   `ocr.rs`: when a PDF yields little/no text, render first pages to images (`pdftoppm` from poppler) and run `tesseract` CLI, feed result back into heuristics. Detect missing binaries and return a clear error with install hint (`brew install poppler tesseract`), never a silent skip.
4. **Claude fallback** (`implementer` / sonnet)
   `ai.rs`: only called when local confidence < threshold. Send extracted front-matter text (or page images if OCR was poor) to the Messages API with a structured-output/tool schema returning title, authors, series, index, ISBN, confidence. API key from `ANTHROPIC_API_KEY`; model via `--model`/config. `--no-ai` flag disables it. Mockable HTTP for tests.
5. **Hardcover client + matcher** (`deep-reasoner` / opus)
   `hardcover.rs`: GraphQL search by ISBN first, then title+author; fetch editions, contributors, series positions, publisher, release date, description. Token from `HARDCOVER_API_TOKEN` (no default; fail with instructions if missing). Respect rate limits, cache responses on disk (`~/.cache/book-meta/`). `matcher.rs`: score candidates (exact ISBN > normalized title similarity + author overlap + series hints), output ranked candidates with a 0-1 confidence. Design the scoring carefully and test it with recorded Hardcover responses.
6. **Writers** (`implementer` / sonnet)
   `writer/epub.rs`: rewrite OPF in place inside the zip (preserve every other entry byte-for-byte, keep `mimetype` first and stored), set dc fields, `calibre:series`/`calibre:series_index`, and EPUB3 `belongs-to-collection` too. `writer/pdf.rs`: Info dict Title/Author/Subject/Keywords + XMP. Before any write, copy original to a backup dir (`--backup-dir`, default `<dir>/.book-meta-backup/`). `--dry-run` writes nothing.
7. **CLI flow** (`implementer` / sonnet)
   `book-meta scan <dir> [--threshold 0.85] [--dry-run] [--no-ai] [--out <dir>] [--json]`: recurse, run pipeline per book, auto-apply above threshold, write a review queue (`book-meta-review.json`) for the rest, print a summary table. `--out` copies fixed files to a target (e.g. BookHeaven import folder) instead of editing in place.
8. **Review TUI** (`implementer` / sonnet)
   `book-meta review [<queue>]`: ratatui list of pending books; detail pane showing current vs proposed per field with source/confidence; keys to pick another candidate, edit a field, re-search with a custom query, accept, skip. Accepted items go through the same writers.
9. **Server SQLite sync** (`deep-reasoner` / opus)
   `book-meta sync --db <path/to/bookheaven.db> [--dry-run]`: refuse to run if the DB is locked / `-wal` shows activity (tell user to stop the container); check the schema has the expected tables/columns (Books, Authors, Series with the columns in Background) and abort with a clear message if not; copy the DB to `<db>.book-meta-<timestamp>.bak`; match Server books to processed results by ISBN, then by title+author; in one transaction, upsert Author/Series rows (Guid keys, match existing by case-insensitive name) and update Book fields incl. SeriesId/SeriesIndex. Print a per-book diff. Inspect the Server's EF migrations to get exact table/column names before writing SQL.
10. **Tests** (`implementer` / sonnet)
    Unit tests per module; integration tests: extract -> match (mocked Hardcover/Claude via recorded JSON) -> write -> re-extract round-trip for EPUB and PDF; sync against a fixture SQLite DB created from the Server's schema.
11. **README** (`quick-search` / haiku)
    `book-meta/README.md`: what it does, prerequisites (Rust, poppler, tesseract), env vars (`HARDCOVER_API_TOKEN`, `ANTHROPIC_API_KEY`), build, test, usage for scan/review/sync, and the BookHeaven workflow (scan with `--out` to the import folder; stop container before `sync`).
12. **End-to-end verification** (task manager, with `implementer` / sonnet for fixes)
    Run the full pipeline against the fixtures and, with the user, against a few real books and a copy of their real BookHeaven DB.
13. **Google Books provider** (`implementer` / sonnet)
   Add Google Books (`https://www.googleapis.com/books/v1/volumes`, optional `GOOGLE_BOOKS_API_KEY`, same var BookHeaven uses) as a fallback when Hardcover has no confident match, and to fill missing fields on a Hardcover match. Series stays Hardcover-only. `HARDCOVER_API_TOKEN` becomes optional: without it, scan warns and runs Google-only.

> If a step's output does not meet the acceptance criteria, retry once with corrective
> guidance. If it fails again, stop and report the failure before proceeding.

## Acceptance Criteria
**Step 1: Scaffold**
- [x] `cd book-meta && cargo build` succeeds; `book-meta --help` lists `scan`, `review`, `sync`
- [x] `tests/fixtures/` contains the four sample types listed
- [x] `book-meta/PLAN-book-meta.md` exists; root `CLAUDE.md` has one book-meta line

**Step 2: Local extraction**
- [x] Tests: EPUB fixture yields correct title/author/series/index/ISBN incl. `calibre:series`
- [x] Tests: PDF Info dict read; ISBN checksum validation rejects bad ISBNs; filename parser handles at least 4 common patterns
- [x] Junk detector flags "Unknown", "Microsoft Word - ..." and filename-as-title

**Step 3: OCR fallback**
- [x] Image-only PDF fixture produces non-empty text via tesseract (test skipped with a printed reason if binaries absent)
- [x] Missing `tesseract`/`pdftoppm` returns an error containing the brew install hint
- Note: verified with tesseract 5.5.5 (real OCR test passes); fixture scanned.pdf fixed to DeviceRGB so it renders legibly.

**Step 4: Claude fallback**
- [x] Not called when local confidence >= threshold (test asserts zero HTTP calls)
- [x] Mocked response parses into `BookMeta`; `--no-ai` prevents any call; missing key gives a clear error only when AI is actually needed

**Step 5: Hardcover client + matcher**
- [x] Recorded-response tests: ISBN lookup returns the right book with series + position
- [x] Matcher ranks correct candidate first in >= 5 fixture cases incl. a series book and an ambiguous title
- [x] Missing `HARDCOVER_API_TOKEN` fails with setup instructions; cache dir is used on second run

**Step 6: Writers**
- [x] Round-trip test: write then re-extract EPUB and PDF gives the written values
- [x] Written EPUB keeps `mimetype` as first, stored entry; all other zip entries unchanged (hash compare)
- [x] Backup file exists before modification; `--dry-run` leaves files byte-identical

**Step 7: CLI flow**
- [x] `book-meta scan tests/fixtures --dry-run --no-ai` runs (with mocked/recorded Hardcover) and prints a summary
- [x] Low-confidence books land in `book-meta-review.json`; `--out` leaves source files untouched

**Step 8: Review TUI**
- [x] `book-meta review` opens on a sample queue; accept/skip/edit/candidate-switch work (state logic unit-tested separately from rendering)
- [x] Accepted items are written via the Step 6 writers with backup
- Note: verified via TestBackend + state tests; interactive run deferred to Step 12.

**Step 9: Server SQLite sync**
- [x] Test against fixture DB: books get correct Author/Series/SeriesIndex; existing authors/series reused, not duplicated
- [x] Backup `.bak` file created before writing; schema mismatch aborts with no changes
- [x] Locked DB is refused with a "stop the container" message; `--dry-run` changes nothing

**Step 10: Tests**
- [x] `cargo test` passes; `cargo clippy -- -D warnings` clean
- [x] No test hits the real Hardcover or Claude APIs

**Step 11: README**
- [x] README covers prerequisites, env vars, build, test, scan/review/sync usage, BookHeaven workflow

**Overall**
- [x] Junk-metadata fixture EPUB ends up with correct title, author, series, index after `scan` (tests/scan.rs, mocked Hardcover)
- [x] A scanned PDF is identified via OCR (and Claude only if OCR was insufficient)
- [ ] (live Hardcover scan verified 2026-12-07; BookHeaven import still to check) Files from `scan --out <import>` show correct metadata after BookHeaven Server import (user-verified)
- [ ] `sync` on a copy of the user's real DB shows correct series for a PDF in the Server UI (user-verified)

**Step 13: Google Books provider**
- [x] Recorded-response tests: ISBN and title+author lookups parse into candidates; no network in tests
- [x] Google used only when Hardcover top confidence < threshold or Hardcover is unavailable; gap-filling never overwrites Hardcover fields
- [x] `scan` without `HARDCOVER_API_TOKEN` warns and still runs; README updated

## Constraints
- **Do not make assumptions.** If something is ambiguous or missing, ask before proceeding.
- **Batch clarifying questions.** If you need to ask, collect all questions and ask at once
  before starting any steps.
- **Do not proceed past a failed step** without explicit instruction.
- No git commits or `git init` unless the user asks. No `git stash` in ai-slop (shared by concurrent sessions).
- Never modify a book file without a backup first; never touch the real BookHeaven DB during development, only fixture DBs or copies the user provides.
- No personal defaults in code: tokens, paths, and DB locations come from env vars or flags, failing with instructions when missing.
- Tests must not call real external APIs; use recorded responses.
- Don't touch other ai-slop subprojects except the one-line root `CLAUDE.md` addition.
- External binaries (tesseract, pdftoppm) are invoked as subprocesses, not linked; their absence is an explicit error.
- Keep it simple: no covers, no daemon, no features beyond this plan.
