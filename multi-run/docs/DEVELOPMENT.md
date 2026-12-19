# multi-run development

Requirements, build, test, how it works, and design docs.

[Back to README](../README.md)

## Requirements

- **tmux 3.3 or newer** for the full experience. 2.9 through 3.2a work in a degraded mode where a
  finished pane shows an extra banner line. Below 2.9 the tool refuses to start.
- **Rust** (2024 edition) to build.

multi-run checks for tmux at startup and prints the right install command for your platform if it
is missing (`brew install tmux`, `sudo apt install tmux`, and so on).

## Setup and build

```sh
cd multi-run
cargo build --release
./target/release/multi-run "cargo watch -x test" "npm run dev"
```

## Test

```sh
cargo test          # unit tests plus integration tests against a real tmux
cargo clippy --all-targets
```

The integration tests create throwaway tmux servers on unique socket names and kill them on drop,
including on panic. They never touch your own tmux sessions. If tmux is not installed they skip
rather than fail.

## How it works

Each command runs in its own detached tmux session on a **private socket** (`multi-run` by default),
so multi-run's sessions can never collide with your own. The TUI polls `capture-pane` and draws the
output itself, batching every visible tile into a single tmux invocation per poll. Attaching hands
the real terminal to `tmux attach-session`, which is why interaction inside a tile is genuinely
identical to using tmux directly.

Sessions are kept alive after their command exits (`remain-on-exit`), which is what lets you read
the output of something that already finished. That is also why "close" and "dismiss" are separate:
`s` stops the process but keeps its output, `d` throws the output away once you are done with it.

`s` escalates because `send-keys C-c` only reaches a process that reads its terminal. A job that
traps SIGINT, or never reads stdin at all, shrugs it off. The second press signals the pane's
process group with SIGTERM and the third with SIGKILL, so `s` always eventually works.

State lives entirely in tmux's own `@mr_*` session options. There is no database and no state file
to get out of sync, which is why `--list` and `--attach` keep working across reboots of the tool.

The private server sources your `~/.tmux.conf` first, then applies its own settings on top, so your
prefix and bindings still work while attached. Nothing is ever written to your tmux config.

Each job pane runs through your `$SHELL` with that shell's profile loaded (login and interactive
flags, so zsh picks up `.zshrc`, bash picks up `.bashrc`, and so on). That matches what a normal
terminal emulator does, including PATH and other env from your rc files. multi-run writes a small
`user-shell` wrapper next to its generated tmux.conf for this; it is regenerated when needed.

Those settings on top include the attached-session status bar, the no-prefix keys, and
`base-index 0` / `pane-base-index 0`. The bases matter: multi-run addresses each job as
`<session>:0.0` rather than "whatever pane that session is currently on", so a window or split you
open yourself while attached is never mistaken for the job by the tile, the exit status, or `s`/`e`.
Pinning the bases makes that address true even if your own config numbers windows from 1.

The private tmux server starts in the directory you ran multi-run in, and keeps it for its whole
life: it is a daemon that outlives the invocation that started it, and `exit-empty off` means ours
never exits even with nothing left to hold. Delete or rename that directory afterwards and the
server is left pointing at a path that no longer exists. From then on every pane it creates inherits
the broken directory no matter what `new-session -c` said, so each tile opens with `shell-init:
error retrieving current directory` and anything that calls `getcwd` at shell startup breaks (a
version-manager hook such as fnm's, for one).

Nothing can move a running process's working directory from outside, so multi-run checks for this at
startup instead. A stale server holding no sessions is replaced silently, which is the common case
because an idle server sticks around indefinitely. A stale server that still holds jobs is reported
rather than thrown away: replacing it would discard output you may not have read yet, so the message
points at `--restart-server` and leaves the decision to you.

The generated config carries a version header. When a new version of multi-run rewrites it,
multi-run also sources it into a server that is already running, so new keys and the status bar
show up without killing your jobs. Options that only apply when something is created, `base-index`
among them, still only affect sessions started after that point; `--restart-server` is the clean
slate.

### Known rough edges

- Resizing the terminal after a job has finished re-lays-out its historical output rather than
  re-wrapping it, so a finished tile can look slightly off until dismissed. This is a tmux
  limitation on dead panes.
- On tmux older than 3.3 a finished pane shows tmux's "pane is dead" banner, which pushes one line
  of output into scrollback. multi-run compensates by capturing an extra line on those versions.
- Switching sessions with `Ctrl-n` / `Ctrl-p` and then detaching leaves the grid's selection on the
  job you originally attached to. tmux does not tell the tool which session the client was on when
  it went away.
- The stale-server check reads the server process's working directory from `/proc` on Linux and
  through `lsof` elsewhere. Where neither is available the check is skipped rather than guessed at,
  and a stale server stays undiagnosed until you run `--restart-server`. It also cannot see the case
  where the old directory has been replaced by a *new* directory at the same path, since the path
  resolves again even though the server is still holding the old one.

## Documentation

- [`DESIGN.md`](DESIGN.md): the full architecture and implementation plan.
- [`tmux-research.md`](tmux-research.md): verified tmux behaviour this is built on,
  including the ten gotchas that shaped the design.
