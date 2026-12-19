<div align="center">

# Spell-i

**A spell checker and grammar corrector that works in every Mac app.**

![Platform](https://img.shields.io/badge/platform-macOS%2013%2B-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Swift%20%2B%20Rust-orange?style=flat-square)

<!-- SCREENSHOT NEEDED: a text field in another app (e.g. Notes or a browser) with a red squiggly under a misspelled word and the suggestions popup open. Save as docs/images/hero.png -->

</div>

## What it does

Spell-i sits in your menu bar and underlines spelling mistakes (red) and grammar issues (blue) in any app: editors, browsers, Slack, terminals. Click an underline, pick a suggestion, and the word is fixed in place. Everything runs on your Mac using the [Harper](https://github.com/Automattic/harper) engine. No cloud, no accounts.

## Install

Needs macOS 13+, an Apple Silicon Mac, Xcode 15+, Rust (with the `aarch64-apple-darwin` target), and [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/spell-i
./build.sh    # builds the Rust engine and the app; prints the .app path
```

## Quick start

1. Open the built `Spell-i.app`. An "Aa" icon appears in the menu bar.
2. Grant Accessibility permission when asked (System Settings > Privacy & Security > Accessibility).
3. Type in any app, then click an underline to fix it.

Usage guide: [docs/GUIDE.md](docs/GUIDE.md)

Build, test, and full reference: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
