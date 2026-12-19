<div align="center">

# book-meta

**Fix the metadata on your EPUB and PDF books, so they look right in BookHeaven.**

![Platform](https://img.shields.io/badge/platform-macOS-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)

<img src="docs/images/demo.gif" alt="book-meta demo" width="720">

</div>

## What it does

book-meta looks up each book on [Hardcover](https://hardcover.app/) (with Google Books as a fallback) and writes the title, authors, series, publisher, date, description, ISBN, and language into the file. Sure matches are applied for you. Unsure ones go to a review screen. Originals are always backed up first.

## Install

Needs [Rust](https://rustup.rs/), plus `brew install poppler tesseract` for scanned PDFs.

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/book-meta
cargo build --release    # binary: target/release/book-meta
```

Set `HARDCOVER_API_TOKEN` (recommended, it is the only source of series data) and `ANTHROPIC_API_KEY` (not needed with `--no-ai`). Details in the [guide](docs/GUIDE.md).

## Quick start

```bash
book-meta scan ~/Books --dry-run      # preview, writes nothing
book-meta scan ~/Books --out ./fixed  # write fixed copies
book-meta review --out ./fixed        # check the unsure ones
```

Full usage: [docs/GUIDE.md](docs/GUIDE.md). Build and test: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
