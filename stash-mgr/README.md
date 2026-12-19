<div align="center">

# stash-mgr

**Browse, preview, and manage your git stashes from a simple terminal UI.**

![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)

<img src="docs/images/demo.gif" alt="stash-mgr demo" width="720">

</div>

## What it does

stash-mgr gives you two tabs. One lets you pick exactly which files to stash. The other lets you browse your stashes with a live, colored diff, then apply, pop, or drop them. It uses Vim-style keys (`j`/`k`, `h`/`l`).

## Install

Needs [Rust](https://rustup.rs/).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/stash-mgr
./_install.sh    # builds, then symlinks into ~/.local/bin
```

## Quick start

Run it from anywhere inside a git repository.

```bash
stash-mgr
```

`Tab` switches tabs, `Space` selects files, `s` stashes them, `q` quits.

Build, test, and full keybindings: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
