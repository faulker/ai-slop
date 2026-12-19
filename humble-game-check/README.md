<div align="center">

# humble-game-check

**Find the Humble Bundle Steam keys you haven't redeemed and don't already own.**

![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)
![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux-lightgrey?style=flat-square)

<img src="docs/images/demo.gif" alt="humble-game-check demo" width="720">

</div>

## What it does

humble-game-check lists your unrevealed Humble Bundle Steam keys and checks them against your Steam library. It matches by app id first, then by name, then by fuzzy similarity. That catches sequels and edition variants you may have forgotten you own. Keys are never revealed.

## Install

Needs Rust.

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/humble-game-check
cargo build --release    # binary: target/release/humble-game-check
```

## Quick start

```bash
./target/release/humble-game-check                          # a wizard asks for your Humble cookie and Steam details
./target/release/humble-game-check --from-dump tests/fixtures/dump   # try it offline with sample data
```

Setup, options, how matching works, and limits: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
