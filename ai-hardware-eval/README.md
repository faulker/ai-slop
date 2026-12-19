<div align="center">

# ai-hardware-eval

**Find out which Ollama models your computer can run well, and what upgrade would help most.**

![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)

<img src="docs/images/demo.gif" alt="ai-hardware-eval demo" width="720">

</div>

## What it does

ai-hardware-eval checks your CPU, GPU, RAM, and disk, then tells you which local AI models will run great, which will struggle, and which won't fit. It also suggests the upgrades that would unlock better models. It works without a GPU and without Ollama running.

## Install

Needs [Rust](https://rustup.rs/).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/ai-hardware-eval
cargo build --release    # binary at target/release/ai-hardware-eval
```

## Quick start

```bash
./target/release/ai-hardware-eval                       # full scan and model recommendations
./target/release/ai-hardware-eval --model llama3:8b     # check one model
```

Build, test, and full reference: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
