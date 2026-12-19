# lora-tracker development

Project status, code layout, toolchain setup, building and testing.

[Back to README](../README.md)

## Overview

A GPS tracker for a Heltec WiFi LoRa 32 V2 (ESP32 + SX1276) or V3 (ESP32-S3 + SX1262), US 915 MHz, that reports through every path it can reach, plus a second board acting as a home gateway. Every path is optional: if one isn't configured or its hardware is missing, the rest keep working.

Planned paths: custom encrypted LoRa to the gateway, WiFi (known networks, optionally open ones), Apple Find My beacons, a BLE status service for your phone, Meshtastic fallback packets, and LTE-M through a SIM7080G.

## Status

Milestone 1 of 8 is done (the shared `proto` crate and the `lora-tracker` setup CLI), the server half of milestone 3 is built, and the first firmware is written: OLED status pages, optional GPS with an IP-location fallback, LoRa tracker to gateway, and WiFi upload to the server. It builds for both boards. On a V2 it has been seen booting, sending on LoRa, joining WiFi, setting its clock and uploading to the server. Gateway receive and range haven't been tested yet. See `docs/roadmap.md`.

## Layout

- `proto/`: `no_std` library shared by everything. Sealed reports (`packet.rs`), the device config, path rules and flash layout (`config.rs`).
- `cli/`: the `lora-tracker` command for setup, pairing, editing and flashing.
- `fwlogic/`: `no_std` firmware logic that doesn't touch hardware (NMEA parsing, IP location, SNTP, HTTP, the OLED page text, the event log), so it's tested on the host.
- `server/`: `lora-tracker-server`, which receives reports over HTTP, stores them in SQLite and serves a map.
- `firmware/`: the ESP32-S3 firmware (a separate Cargo project for the Xtensa target), plus `partitions.csv` with the `ltcfg` config partition.
- `docs/protocol.md`: byte layouts and which config enables which path.
- `docs/roadmap.md`: milestones.

## Setup

You need a Rust toolchain ([rustup](https://rustup.rs)) and, for flashing, [espflash](https://github.com/esp-rs/espflash):

```sh
cargo install espflash
cargo install --path cli        # puts `lora-tracker` on your PATH
```

To build the firmware you also need the Xtensa Rust toolchain from [espup](https://github.com/esp-rs/espup):

```sh
cargo install espup --locked
espup install                   # writes ~/export-esp.sh
```

## Build and test

```sh
cargo build
cargo test                      # proto, fwlogic, cli, server
```

The firmware is a separate project:

```sh
cd firmware
. ~/export-esp.sh               # once per terminal
cargo build-v2                  # Heltec V2 (ESP32 + SX1276)
cargo build-v3                  # Heltec V3 (ESP32-S3 + SX1262)
```

Each lands in `firmware/target/<chip target>/release/`. `lora-tracker flash <toml>` asks the plugged-in board which chip it has (`espflash board-info`) and flashes the matching build. Not sure which board you have? `espflash board-info` says `esp32` for a V2 and `esp32s3` for a V3. V2 boards often have revision 1.0 chips; the firmware allows that (see `firmware/.cargo/esp-config.toml`).

