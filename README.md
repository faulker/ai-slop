<div align="center">

# 🧪 AI Slop

**A catch-all workbench of small tools I had AI build for one reason or another.**

![Projects](https://img.shields.io/badge/projects-16-blueviolet?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-Rust%20%7C%20Swift%20%7C%20TypeScript-orange?style=flat-square)

</div>

## What it is

Each folder is its own self-contained project with its own language and build. Some are one-off experiments, some I use every day. When a tool earns its keep, it usually moves to its own repo.

## Install

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/<project>
```

Then follow that project's README.

## Projects

**Command line and terminal**

- **[AudioMerge](AudioMerge/README.md)** merges MP3s from many subfolders into single files, handy for audiobooks.
- **[BookmarkCleaner](BookmarkCleaner/README.md)** finds dead links in exported browser bookmarks and upgrades HTTP to HTTPS.
- **[book-meta](book-meta/README.md)** finds and writes title, author, and series metadata into EPUB and PDF files.
- **[claude-usage](claude-usage/README.md)** shows how much of your Claude usage limits you have left.
- **[humble-game-check](humble-game-check/README.md)** lists unrevealed Humble Bundle Steam keys for games you don't already own.
- **[multi-run](multi-run/README.md)** runs shell commands in parallel tmux sessions and shows them all in one terminal UI.
- **[orcha-ai](orcha-ai/README.md)** runs several Claude Code agents in parallel from a markdown task spec.
- **[stash-mgr](stash-mgr/README.md)** manages git stashes with live diff previews and vim keys.

**Mac apps**

- **[disable-imusic](disable-imusic/README.md)** stops Apple Music from launching when you press a media key.
- **[spell-i](spell-i/README.md)** adds system-wide spelling and grammar checking to every app.

**Graphics and games**

- **[bike-game](bike-game/README.md)** (Neon Run) is a pixel-art bike racer prototype for desktop and Android.
- **[fractal-flow](fractal-flow/README.md)** plays endless deep-zoom fractal visuals, with Chromecast streaming.

**Hardware and radio**

- **[aetr](aetr/README.md)** sends encrypted text and voice through analog FM radios as audio bursts.
- **[lora-tracker](lora-tracker/README.md)** is a GPS tracker for Heltec LoRa boards with a map server.
- **[obd2-writer](obd2-writer/README.md)** reads and writes a 2023 Toyota Tacoma's ECUs over Bluetooth.

**Experiments**

- **[ai-hardware-eval](ai-hardware-eval/README.md)** is a hardware evaluation experiment.
