<div align="center">

# aetr

**Encrypted text and voice over the audio of ordinary FM radios.**

![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Android-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust%20%2B%20Swift%20%2B%20Kotlin-orange?style=flat-square)

<!-- SCREENSHOT NEEDED: the macOS chat window with a short conversation, a message badged CLEAR, and the input level meter -->

</div>

## What it does

Type a message or record a clip, and aetr turns it into an encrypted audio burst that any cheap FM radio (FRS, GMRS, ham) can carry. Receivers with the same passphrase and mode decode it. Everyone else hears modem noise.

> **Legal warning.** Sending encrypted content over public radio services is illegal in many places, including the amateur and FRS/GMRS services in the US. Only transmit where encryption is allowed, or send messages in the clear. See [the full warning](docs/DEVELOPMENT.md#legal-warning).

## Install

Needs Rust, Xcode, and `xcodegen` (`brew install xcodegen`). Android also needs the SDK, NDK, and JDK 17 (setup is in the docs).

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/aetr
./build.sh --macos    # builds macos/build/Debug/Aetr.app
```

## Quick start

1. Open `Aetr.app`, pick your radio in the input and output pickers, and set a passphrase.
2. Use the same passphrase and mode on both ends (start with the 85-byte mode).
3. Type a message or hold to record a voice clip.

Build, test, and full reference: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
