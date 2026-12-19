<div align="center">

# obd2-writer

**Read live data from your Toyota Tacoma or BMW R 1250 GSA, and change hidden settings, from the terminal.**

![Platform](https://img.shields.io/badge/platform-macOS-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)

<img src="docs/images/demo.gif" alt="obd2-writer command list" width="720">

</div>

> **Warning:** Writing bad data to an ECU can damage it, disable safety systems, or brick a module. Use at your own risk.

## What it does

obd2-writer talks to your vehicle through an OBDLink MX+ Bluetooth adapter. It has a full-screen TUI with live gauges, a settings editor, trouble code reader, ECU and DID scanner, and backup and restore. It also has one-shot commands and a read-only recon mode for mapping a new vehicle. The 2023 Tacoma is supported for reads and verified writes (like the seatbelt chime). The BMW R 1250 GSA (K51) is read-only for now.

## Install

Needs macOS, Rust, and an OBDLink MX+ paired in System Settings. Turn the ignition on before you connect.

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/obd2-writer
cargo build --release    # binary: target/release/obd2-writer
```

## Quick start

```bash
cargo run --release -- connect    # test the connection
cargo run --release -- tui        # live dashboard, settings, scans, backups
```

Usage guide: [docs/GUIDE.md](docs/GUIDE.md)

Build, test, and full reference: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
