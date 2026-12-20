# The CLI in Rust

`crates/gryt-cli` is a port of `packages/cli`, the Go `gryt` binary that sets up and runs
self-hosted servers. It ends up as a binary called `gryt` that does what the Go one does,
so a script written against one runs against the other.

## What has to stay the same

- **Commands, flags and exit codes.** Every subcommand in `gryt help`, with the same
  arguments, the same usage lines on stderr and the same exit code for each outcome.
- **Output.** What each command prints, byte for byte, column widths included.
- **The files on disk.** `profile.json`, `preferences.json`, `.env`, `admin.env`,
  `compose.yaml` and `shared/` come out the same, so either binary can manage a server the
  other one created. JSON keeps Go's key order and Go's `<`-style escaping.
- **What it runs.** The `docker` and `docker compose` calls, in the same order with the
  same arguments, and the same HTTP calls to the releases API and the management API.

## What it reuses

Not much from `gryt-core`. The CLI doesn't sign in, hold an identity or speak Socket.IO.
It reads and writes files, runs `docker`, and makes a few HTTP calls. Those HTTP calls go
through `gryt_core::http` (the release checks in `update` and `pull`, and the management
API behind the settings screen) instead of a new client. Everything else uses std and crates
already in `Cargo.lock`.

## How it's checked

`scripts/cli-parity/run.sh` builds the Go binary from a `packages/cli` checkout and runs it
and the Rust one with the same arguments, each against its own copy of the same config
folder. It diffs stdout, stderr and the exit code, then the config folder afterwards, with
generated secrets and timestamps masked. A fake `docker` on `PATH` logs every call and
answers from a script, so those calls get diffed too, and no real containers start. A slice
is done when the diff is empty for every case it adds.

Where a command talks to a real server (`pull`, the settings screen), the cases run against
a local Rust or TS server.

## Slices

In order of what people run most. Each one is its own PR.

1. The crate, the config store (load, save, list and migrate profiles, preferences, port
   search), and `version`, `help`, `list`, `channel` and an unknown command.
2. `env`: the settings each server's environment resolves to, with the shared secrets file.
3. `create`: building a profile from flags, the preview, and writing `.env`, `admin.env`
   and `compose.yaml`, with `--lan` reading this machine's interfaces.
4. `start`: the shared compose project and `docker compose up` for the shared stack and the
   server.
5. `doctor`: the Docker, config folder and port checks, and its exit code.
6. `remove`: the typed-id confirmation, compose down, the folder delete through a root
   container, and the last-server cleanup.
7. `pull`, `pull --shared` and `pull --auto`: the release check, the image pull and
   recreate, the version line, and the systemd timer.
8. `update`: the self-update from GitHub releases, with checksum verification and archive
   extraction.
9. The interactive manager (`gryt` with no arguments): list, wizard, edit, settings, logs
   and remove screens, over `crossterm` (approved on 2026-11-27). `lip.rs` is the part of
   lipgloss the screens use, and `scripts/cli-parity/tui.sh` diffs the rendered screens
   byte for byte, then drives both managers in a pty and diffs their docker calls and files.

All nine are done, and `gryt channel` prints or sets the release channel. `update`, `pull` and
the manager's `u` key follow it. The text input doesn't blink, scroll past 48 cells or move by
word. `--lan` and `update` work on Windows, where `update` swaps the running `gryt.exe` for
the new one.
