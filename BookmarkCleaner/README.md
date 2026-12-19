<div align="center">

# Bookmark Cleaner

**Find dead links in your browser bookmarks and clean them up from the terminal.**

![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)
![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)

<img src="docs/images/demo.gif" alt="Bookmark Cleaner demo" width="720">

</div>

## What it does

Bookmark Cleaner reads an exported bookmarks file, checks every link, and shows you the dead ones in a simple terminal screen. You pick what to keep and what to delete. If an `http://` link is dead but the `https://` version works, it upgrades the link for you. Your original file is never changed.

## Install

Needs [Rust](https://rustup.rs/).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/BookmarkCleaner
cargo build --release    # binary: target/release/bookmark-cleaner
```

## Quick start

Export your bookmarks from your browser as HTML, then:

```bash
target/release/bookmark-cleaner -i bookmarks.html -o cleaned.html
```

Use `Up`/`Down` and `Space` to review, `Enter` to save, `q` to quit.

Build, test, and full reference: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
