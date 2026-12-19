<div align="center">

# Disable iMusic

**Stop the Play key from launching Apple Music.**

![Platform](https://img.shields.io/badge/platform-macOS%2014%2B-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Swift-orange?style=flat-square)

<!-- SCREENSHOT NEEDED: the settings window (Block Apple Music, Show menu bar icon, Launch at login) next to the menu bar icon menu -->

</div>

## What it does

A tiny menu bar app. Normally, pressing Play with no other player open makes macOS start Music. This app quits Music the moment it starts. Every other app is left alone, so media keys still work with Spotify, browsers, VLC, and so on.

## Install

Needs macOS 14 or later and Xcode (or the Swift 6 toolchain).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/disable-imusic
./build.sh --install     # builds and copies it into /Applications
```

## Quick start

```bash
open /Applications/DisableIMusic.app
```

The settings window opens on first launch. Turn on "Launch at login" and you're done.

Build, test, options, and uninstall: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
