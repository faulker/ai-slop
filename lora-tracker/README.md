<div align="center">

# lora-tracker

**A GPS tracker for Heltec LoRa boards that reports over every path it can reach.**

![Built with](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)
![Hardware](https://img.shields.io/badge/hardware-Heltec%20V2%20%7C%20V3-blue?style=flat-square)
![License](https://img.shields.io/badge/license-MIT-green?style=flat-square)

<img src="docs/images/demo.gif" alt="lora-tracker CLI help" width="720">

</div>

## What it does

lora-tracker turns a Heltec WiFi LoRa 32 (V2 or V3, US 915 MHz) into a GPS tracker. A second board acts as a home gateway. Every path (LoRa, WiFi, and more planned) is optional, so if one is missing the rest keep working. A small server stores reports in SQLite and shows them on a live map.

It is early: LoRa to the gateway and WiFi upload work on a V2, but gateway receive and range are untested.

## Install

Needs Rust and [espflash](https://github.com/esp-rs/espflash). Building the firmware also needs the [espup](https://github.com/esp-rs/espup) toolchain (see the development doc).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/lora-tracker
cargo install espflash
cargo install --path cli       # the `lora-tracker` command
cargo install --path server    # the `lora-tracker-server` command
```

## Quick start

```bash
lora-tracker setup -o tracker.toml    # pick "Tracker", answer the questions
lora-tracker setup -o gateway.toml    # pick "Gateway", it offers to pair
lora-tracker flash tracker.toml       # board plugged in over USB
lora-tracker flash gateway.toml
lora-tracker-server                   # run next to the .toml files, serves the map on :8080
```

Using it: [docs/GUIDE.md](docs/GUIDE.md)

Build, test, and full reference: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
