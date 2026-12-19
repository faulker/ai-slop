<div align="center">

# claude-usage

**See how much of your Claude usage limits you have left, right from the terminal.**

![Platform](https://img.shields.io/badge/platform-macOS-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)

<img src="docs/images/demo.gif" alt="claude-usage demo" width="720">

</div>

## What it does

claude-usage prints how much of your 5-hour and 7-day Claude limits you've used and when they reset. By default it reads the file Claude Desktop already keeps, so it never asks for your password or touches the network. That makes it safe to run from a status bar, shell prompt, or script.

## Install

Needs macOS, Rust, and Claude Desktop (run at least once).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/claude-usage
./install.sh    # builds, copies to ~/.local/bin, and signs it
```

## Quick start

```bash
claude-usage                                # local file if fresh, else the live API
claude-usage --source local --format json   # for scripts: no Keychain, no network
```

Build, test, and full reference: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
