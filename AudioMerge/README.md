<div align="center">

# AudioMerge

**Merge a folder full of MP3s into one file per folder.**

![Platform](https://img.shields.io/badge/platform-CLI-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)

<img src="docs/images/demo.gif" alt="AudioMerge demo" width="720">

</div>

## What it does

AudioMerge walks a directory, groups the MP3s by folder, sorts them in natural order (`2.mp3` before `10.mp3`), and joins each group into a single file. Handy for audiobooks, podcasts, and chopped-up recordings. Use `--dry-run` to preview first.

## Install

Needs [Rust](https://rustup.rs/).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/AudioMerge
cargo install --path .
```

## Quick start

```bash
AudioMerge --source ./my_audiobooks --dry-run              # preview only
AudioMerge --source ./my_audiobooks --output ./merged      # do it
```

Options, build, and test: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
