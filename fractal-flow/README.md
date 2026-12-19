<div align="center">

# fractal-flow

**Endless, animated fractal visuals, from deep zooms to 3D flythroughs.**

![Platform](https://img.shields.io/badge/platform-macOS%20(Metal)-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)

<img src="docs/images/hero.jpg" alt="fractal-flow screenshot" width="720">

</div>

## What it does

fractal-flow plays random fractal scenes that zoom, morph, and shift color: Mandelbrot dives, Julia swirls, and 3D tunnels. Scenes crossfade into each other. Tweak everything live in a settings panel, or cast it to a Chromecast TV.

## Install

Needs macOS with a Metal GPU and [Rust](https://rustup.rs/). Casting also needs `ffmpeg` (`brew install ffmpeg`).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/fractal-flow
cargo build --release
```

## Quick start

```bash
cargo run --release -- --windowed   # or drop --windowed for fullscreen
```

Press `H` for shortcuts, `Tab` for settings, `Space` for the next scene.

Build, test, controls, settings, and casting: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
