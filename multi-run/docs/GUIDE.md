# multi-run guide

Usage, layout, options, and every key binding.

[Back to README](../README.md)

## Usage

```sh
multi-run "cargo watch -x test" "npm run dev" "cargo fmt --check"
multi-run                       # bare: opens the compose screen
multi-run --list
multi-run -a g1                 # reopen a group you left running
multi-run --kill g1
multi-run --kill all
multi-run --view list "make -j8" "tail -f /var/log/system.log"
```

### Layout

Tiles stack horizontally by default: one job per full-width row, top to bottom, so every job's
output is as wide as the terminal. That holds while each row still has about ten lines to work
with. On a shorter terminal the tiles turn into vertical columns side by side instead, and in
between the two you get a grid. Nothing to configure; it follows the terminal's width and height,
and re-lays-out when you resize.

Whatever the arrangement, the focused job's tmux pane is sized to the tile it is drawn in, so its
output wraps to the space it actually has. In list view that means the whole detail pane, not the
grid tile the job happened to have when you switched.

### Commands that have their own flags

Three forms work:

```sh
# 1. Quote it. The command is one argument, so its flags are just characters.
multi-run "cargo test -- --nocapture" "npm run dev -- --port 3000"

# 2. Separator. Everything after `--` is a command, hyphens and all.
multi-run -- "-x weird-first-char-command" "cargo build --release"

# 3. Explicit flag. Repeatable, good for scripts and aliases.
multi-run -c "cargo watch -x test" -c "npm run dev"
```

Put every `-c` before any bare positional command. Once a positional appears, later `-c` flags are
treated as part of it.

### Options

| Flag | Meaning |
|---|---|
| `-c, --command <CMD>` | Add a command. Repeatable. |
| `-l, --list` | List active groups and exit. |
| `-a, --attach <ID>` | Open the TUI on an existing group. `g1`, or `g1.2` to jump straight into job 2. |
| `--kill <ID>` | Kill a group, a job, or `all`. Exits without opening the TUI. |
| `--view <MODE>` | Initial view, `grid` or `list`. Defaults to whatever fits. |
| `--label <TEXT>` | Human label for the group, shown in `--list`. |
| `--socket <NAME>` | tmux socket name, default `multi-run`. Lets you run isolated groups side by side. |
| `--tmux-conf <PATH>` | Override the generated tmux config path. |
| `--no-user-conf` | Do not source `~/.tmux.conf` into the private server. |
| `--restart-server` | Kill our tmux server first, forcing a config reload. Destroys existing groups. |

Exit codes: `0` success including "nothing running", `1` a real tmux failure, `2` a usage error,
`127` tmux not installed.

## Keys

**Global**

| Key | Action |
|---|---|
| `?` | Toggle help |
| `v` | Switch grid / list view |
| `1` / `2` | Grid view / list view |
| `n` | New command, joins the current group |
| `!` | Error log |
| `q`, `Ctrl-c` | Quit, prompting keep-or-kill if anything is live |
| `Esc` | Close the topmost overlay |

**Navigation**

| Key | Action |
|---|---|
| `j` / `k` | Next / previous job (crosses grid pages) |
| `h` / `l` | Grid: tile left / right. List: session list / detail pane |
| `Tab` / `Shift-Tab` | Grid: next / previous job. List: detail pane / session list |
| `↑` `↓` | Sessions panel: previous / next session. Anywhere else: scroll the focused output |
| `←` `→` | Sessions panel: cross to the detail pane and back. Anywhere else: scroll the focused output |
| `g` `g` / `G` | First / last job. With the detail pane focused and scrolled back, `G` returns to the live bottom |
| `Alt-1`..`Alt-9` | Focus job N |
| `[` / `]` | Previous / next grid page |
| `Ctrl-u` / `Ctrl-d` | Scroll the detail pane half a page |
| `Ctrl-b` / `Ctrl-f` | Scroll a full page |

**Session**

| Key | Action |
|---|---|
| `Enter`, `a` | Attach. Detach with `Ctrl-\` |
| `s` | Stop. Escalates on each press: `C-c`, then SIGTERM, then SIGKILL. Output stays readable at every level |
| `e` | Send EOF |
| `d` | Dismiss a finished job, removing its tile |
| `D` | Dismiss all finished |
| `X` | Force kill, with confirmation. Destroys the output |
| `r` | Re-run the command as a new job |

**Inside an attached session**

These are bound on multi-run's private tmux server only, with no prefix, and they match the
[ccsm](https://github.com/faulker/ccsm) session browser so the same fingers work in both. A status
bar along the bottom of the terminal names them while you are attached, next to the job's session
name and command.

| Key | Action |
|---|---|
| `Ctrl-\` | Detach, back to the grid |
| `Ctrl-n` / `Ctrl-p` | Next / previous session, without detaching |
| `M-d` | Detach. Still bound from before `Ctrl-\` existed |
| Wheel up | Scroll back through the job's history (50,000 lines) |
| `Esc` | Leave scroll mode, back to the live end of the output |

Your own tmux prefix and bindings keep working too, since your config is sourced first, so
splitting the pane or opening another window is still yours to do. The job's tile keeps showing the
job either way: multi-run addresses each job's own pane explicitly rather than following whatever
window you happen to be looking at.

Because these bindings have no prefix, they are taken from whatever is running in the pane.
`Ctrl-n` and `Ctrl-p` are next/previous line in readline and in many TUIs, so those keystrokes will
not reach your job while you are attached. Detach and use the grid if you need them.

**Mouse**

| Action | Effect |
|---|---|
| Left click a tile | Focus it |
| Wheel up / down | Scroll the focused job's output |

The wheel works in both places, but two different things handle it. In the grid and list views the
TUI does, scrolling the tile you have focused. Inside an attached session the TUI is not running at
all, so tmux does: the wheel drops the pane into tmux's scroll (copy) mode and walks back through
the pane's history. `Esc` or `q` returns you to the live end, and the status bar says so while you
are scrolled back.

Mouse mode is on for the private server, which is what makes that wheel scroll work. The tradeoff is
the usual tmux one: your terminal's own click-and-drag text selection needs `Shift` (or `Option` on
iTerm2 and Terminal.app) held down while you are attached.

**Compose prompt**

| Key | Action |
|---|---|
| `Enter` | Commit this line, start another |
| `Enter` on an empty line, `Ctrl-s` | Launch everything queued |
| `Ctrl-u` | Clear the line |
| `Esc` | Cancel |

**Confirm and quit dialogs**

| Key | Action |
|---|---|
| `←` `→` `↑` `↓` | Move the highlighted option |
| `Enter` | Choose the highlighted option |
| `y` / `n` | Yes / no (confirm dialogs) |
| `k` / `x` | Keep / kill all (quit dialog) |
| `Esc` | Cancel |

