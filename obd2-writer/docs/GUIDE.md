# obd2-writer usage guide

TUI controls, one-shot commands, recon workflow, and BMW K51 support.

[Back to README](../README.md)

## Usage

### TUI Dashboard

```bash
cargo run -- tui
```

The TUI provides a full-screen terminal interface with six tabs:

| Tab | Key | Description |
|-----|-----|-------------|
| **Dashboard** | `1` | Live PID/DID gauges with configurable polling interval |
| **Settings** | `2` | Browse and toggle writable vehicle settings |
| **DTCs** | `3` | View and clear diagnostic trouble codes |
| **Scans** | `4` | ECU discovery and DID range scanning (UDS + KWP2000) |
| **Backup** | `5` | Backup all settings, restore individual values |
| **Raw** | `6` | Send AT commands, raw hex, and special diagnostic commands |

#### TUI Controls

| Key | Action |
|-----|--------|
| `1`–`6` | Switch tabs |
| `Tab` / `Shift+Tab` | Next / previous tab |
| `q` | Quit |
| `Ctrl+C` | Force quit (works in any context) |

**Dashboard tab:**
- `Enter`, Open PID/DID picker (type to filter, supports both standard OBD2 PIDs and Toyota enhanced DIDs)
- `Space`, Pause / resume live polling
- `+` / `-`, Adjust poll interval (default 500ms)
- `d`, Remove selected PID from display
- `Up` / `Down`, Navigate PID list

**Settings tab:**
- `t`, **Toggle** setting (cycles between named values, e.g. ON/OFF)
- `Enter`, Edit selected DID (enter new hex value manually)
- `d`, Dry-run preview (validates without writing)
- `r`, Read current value from ECU
- `R`, Read all writable DIDs
- After any write, auto-reads the value back to confirm

**DTCs tab:**
- `r`, Refresh (fetch stored DTCs)
- `c`, Clear all DTCs (with confirmation)

**Scans tab:**
- `e`, Run ECU scan (discovers responding modules)
- `s`, Start DID range scan
- `m`, **Cycle scan mode**: UDS 0x22, KWP 0x21, KWP 0x1A
- `i`, Edit scan parameters (ECU address, DID range)
- `w`, Toggle writable-DID testing
- `Enter`, Select found ECU as DID scan target
- `Esc`, Cancel running scan
- `Tab`, Switch between ECU and DID scan panes

**Backup tab:**
- `a`, Backup all writable DIDs (grouped by ECU, supports KWP + UDS)
- `r`, Restore selected backup to ECU (with confirmation)

**Raw tab:**
- Type commands and press `Enter` to send
- `Esc`, Exit input mode (allows tab navigation)
- Any key, Re-enter input mode
- `F5`, Clear output
- `F6`, Save output to `raw-output.txt`
- `Up` / `Down`, Command history

Special Raw commands:
| Prefix | Description |
|--------|-------------|
| `sec <ECU> <level>` | Request security access seed with ISO-TP reassembly |
| `unlock <ECU> <level>` | Automated security unlock (tries common algorithms) |
| `key <ECU> <level+key>` | Send security key manually |
| `dbg <cmd>` | Send command and show raw hex dump of response |

### One-shot Commands

```bash
# Test connection
cargo run -- connect

# Read standard OBD2 PIDs
cargo run -- read rpm
cargo run -- read coolant_temp
cargo run -- read speed

# Read Toyota-specific enhanced DID
cargo run -- read-enhanced 0100

# Interactive PID/DID browsers (fuzzy search)
cargo run -- browse            # pick a standard PID
cargo run -- browse-enhanced   # pick a Toyota DID

# Scan for responding ECUs (known Toyota list, or sweep every 11-bit address)
cargo run -- ecus
cargo run -- ecus --sweep            # 700-7FF
cargo run -- ecus --sweep 740-7BF

# List/clear DTCs
cargo run -- dtc list
cargo run -- dtc clear

# Backup all configured DID values
cargo run -- backup-all

# Discover DIDs by brute-force scanning an ECU
cargo run -- scan 7C0 00-FF               # scan Combination Meter
cargo run -- scan 750 B000-B1FF           # scan BCM range
cargo run -- scan 750 --test-writable     # also check if DIDs are writable

# Change UDS session
cargo run -- session extended

# Write to a DID (requires --confirm flag)
cargo run -- write A7 00 --ecu 7C0 --confirm   # disable seatbelt chime
```

### Interactive Shell

```bash
cargo run -- shell
```

## Recon on another vehicle (read-only)

The `snapshot`, `monitor`, and `diff` commands are vehicle-agnostic and never write to an ECU. They exist to answer one question: when you press a button in the car, does any module expose a value that changes? Two layers are captured, because a state may show up in one and not the other:

- **DID snapshot**: Mode 22 reads of every DID a module answers. The only layer that could reveal a writable configuration value.
- **Broadcast capture**: passive `ATMA` listen, no requests sent. Button state almost always appears in some periodic frame even when no DID reflects it.

`diff` on two captures reports only bytes that were constant within each capture but differ between them, which filters out counters, checksums, and live sensors.

Do not use `scan --test-writable` or `write` on a vehicle these modules were not verified on. The writability test sends a real WriteDataByIdentifier.

### Procedure (example: 2019 Subaru Forester, Auto Start/Stop and DriverFocus buttons)

Park, in P, parking brake on, engine running (the buttons only have state with the engine on). Warning lamps may flicker while modules sit in an extended session; they clear on restart. The Forester uses the same bus settings as the Tacoma (ISO 15765-4, 11-bit, 500 kbps).

```bash
# 1. Find which modules answer. Expect ECM 7E0, TCM 7E1, VDC 7B0, EPS 746,
#    EyeSight 787, plus unknowns (the BIU and DriverFocus module are the interesting ones).
cargo run -- ecus --sweep

# 2. Baseline every interesting module. A full 0000-FFFF pass takes 30-60 min per module;
#    narrow to 0000-1FFF and F000-FFFF if short on time.
cargo run -- snapshot --ecu 787 --scan 0000-FFFF -l before -o before-787.json

# 3. Baseline broadcast traffic (8 windows x 3 s).
cargo run -- monitor 3 -l before -o mon-before.json

# 4. Press Auto Start/Stop OFF and DriverFocus OFF. Confirm both cluster indicators.

# 5. Re-read only the DIDs found in step 2, then capture traffic again.
cargo run -- snapshot --from before-787.json -l after -o after-787.json
cargo run -- monitor 3 -l after -o mon-after.json

# 6. Compare.
cargo run -- diff before-787.json after-787.json
cargo run -- diff mon-before.json mon-after.json

# 7. Optional: cycle the ignition, re-snapshot and re-monitor, and diff again to see
#    exactly which values revert. That reversion is the "default" being hunted.
```

Each `monitor` window covers one 0x100-wide block of CAN IDs, because a busy 500 kbps bus can overrun the adapter's 115200 baud serial link. Windows that overflowed are recorded as `truncated_windows` in the JSON and noted by `diff`.

## BMW R 1250 GS Adventure (K51), read-only for now

Support for a 2023 R 1250 GSA (BMW model code K51), using the same OBDLink MX+ that
MotoScan uses with the bike's 10-pin to OBD2 adapter. The goal is to show which settings
this bike really has, what each one does in plain language, and how risky it is
before anything gets written.

**The bike is read-only in this version.** While a BMW target is selected, the
transport refuses write-type services (0x2E, 0x3B, 0x31, 0x27, 0x14, 0x11, programming
session, downloads), including from the raw shell. Writes come later, and only for
settings that are verified on this bike and rated `cosmetic` or `comfort`.

Modules are addressed as `6F1:<module>` (tester header plus the module's extended
address). Any command that takes `--ecu` accepts that form.

```bash
# 1. Find modules (extended addressing), or use plain 11-bit as a fallback
cargo run -- bmw sweep
cargo run -- --vehicle bmw-k51 ecus      # same as bmw sweep
cargo run -- ecus --sweep                 # 11-bit fallback

# 2. Identify a module (VIN, part number, software version)
cargo run -- bmw identify 60

# 3. See every known setting, what it does, its risk, and whether it's verified
cargo run -- bmw explain
cargo run -- bmw explain --read           # also show current values for mapped settings
```

### Mapping a setting with the diff workflow

1. `cargo run -- snapshot --ecu 6F1:60 --scan 0000-FFFF -l before -o before.json`
2. Close obd2-writer. In MotoScan (or the bike's own TFT menu) change **one** setting.
3. Close MotoScan so the MX+ is free, then
   `cargo run -- snapshot --from before.json -l after -o after.json`
4. `cargo run -- diff before.json after.json` shows exactly which bytes changed.
5. Record it in `bmw_k51.toml` (module, did, byte, mask, values, `verified = true`)
   and in `docs/bmw-k51/findings.md`.

Settings live in `bmw_k51.toml`. Each one has a description, an effect, a risk level
(`cosmetic`, `comfort`, `safety`, `never`) and a source. Phase 0 test results go in
`docs/bmw-k51/findings.md`.
