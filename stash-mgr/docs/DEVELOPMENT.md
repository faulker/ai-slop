# stash-mgr development reference

Build notes, keybindings, and license.

[Back to README](../README.md)

## Overview

A TUI tool for managing git stashes. Browse, preview, apply, and delete stashes in one tab, selectively create new stashes from specific files in the other.

Built with Rust using [ratatui](https://github.com/ratatui/ratatui) and [git2](https://github.com/rust-lang/git2-rs).

## Building

Requires [Rust](https://rustup.rs/) (edition 2024).

```sh
cargo build --release
```

The binary will be at `target/release/stash-mgr`.

## Usage

Run from any directory inside a git repository:

```sh
stash-mgr
```

### Keybindings

#### Global

| Key | Action |
|-----|--------|
| `Tab` | Switch to next tab |
| `Shift+Tab` | Switch to previous tab |
| `q` | Quit |

#### Create Stash tab

| Key | Action |
|-----|--------|
| `Up` / `k` | Move selection up |
| `Down` / `j` | Move selection down |
| `Space` | Toggle file selection |
| `s` | Create stash from selected files |

When the message prompt appears:

| Key | Action |
|-----|--------|
| Type | Enter stash message |
| `Enter` | Confirm and create stash |
| `Esc` | Cancel |

#### Manage Stashes tab

| Key | Action |
|-----|--------|
| `Up` / `k` | Move selection up |
| `Down` / `j` | Move selection down |
| `Left` / `h` | Scroll diff up |
| `Right` / `l` | Scroll diff down |
| `Ctrl+u` | Scroll diff up half page |
| `Ctrl+d` | Scroll diff down half page |
| `a` | Apply selected stash (keep in list) |
| `p` | Pop selected stash (apply and remove) |
| `d` | Drop selected stash (with confirmation) |

## License

MIT
