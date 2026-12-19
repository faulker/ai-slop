<div align="center">

# Neon Run

**A pixel bike racer with an OutRun-style chase camera.**

![Platform](https://img.shields.io/badge/platform-desktop%20%7C%20Android-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)

<!-- SCREENSHOT NEEDED: a race in progress (pseudo-3D road, player bike, rivals, HUD), saved as docs/images/hero.png -->

</div>

## What it does

You ride a bike down a pseudo-3D highway while rival gangs chase you. Type any seed on the title screen and you get the same course every time. You can shoot a laser, swing side pipes, and repaint the sprites in the built-in editor.

## Install

Needs [Rust](https://rustup.rs/). Sprites and audio are embedded, so there is nothing else to set up.

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/bike-game
cargo run -p bike-desktop
```

## Quick start

Type a seed, press Enter, and race. Steer with A/D or the arrow keys, accelerate with W, brake with S, fire with Space.

Build, test, and full reference: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
