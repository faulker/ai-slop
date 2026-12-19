<div align="center">

# multi-run

**Run several shell commands in parallel and watch them all in one terminal UI.**

![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)
![Needs](https://img.shields.io/badge/needs-tmux%203.3%2B-green?style=flat-square)

<img src="docs/images/demo.gif" alt="multi-run demo" width="720">

</div>

## What it does

multi-run starts each command in its own tmux session and shows every one as a live tile. Jump into any tile for real interactive access, then jump back out. Sessions outlive the tool, so you can quit, come back later, and pick up where you left off.

## Install

Needs Rust and tmux 3.3 or newer (2.9 to 3.2a work with a small cosmetic glitch). If tmux is missing, multi-run tells you how to install it.

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/multi-run
cargo build --release    # binary: target/release/multi-run
```

## Quick start

```bash
./target/release/multi-run "cargo watch -x test" "npm run dev"
./target/release/multi-run --list        # see groups still running
./target/release/multi-run -a g1         # reopen a group you left
```

Press `?` inside for help. All options and keys: [docs/GUIDE.md](docs/GUIDE.md)

Build, test, and internals: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
