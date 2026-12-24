# AGENTS.md

Guidance for AI agents working on Hórreo.

The rules shared by every Rust desktop app are imported below. This file only adds what is specific
to Hórreo, and wins where the two differ.

@~/.claude/rust/RULES.md

## Project

Hórreo is a file explorer for **Linux and Windows** (not macOS), written in Rust with `gpui-kit` and
telaio. It has the look and the features of Finder with telaio's themes.

The design is an Artifact: https://claude.ai/artifact/Eqd17y49KDzsraMJuZRj8M. Its owner edits it:
read the live page before changing it or writing UI, never a local copy.

## Decisions taken (2026-12-22)

- Name **Hórreo**, binary and package `horreo`, app id `codes.tanis.horreo`, prefix `HORREO_`.
- The window looks like ted's. Tabs show from the second one on. No split panel.
- **Blue Moon** is the default theme. The icon is a white folder with an arrow on a blue tile. No
  drawings of a granary.
- Shared folders on Linux go through **GVfs only**, not KIO. It is optional. Files of a share are
  never copied to a temporary folder. Computers over SSH (SFTP) go through GVfs too, only on Linux.
  On Windows they are native UNC paths.
- Hórreo takes over **Win+E, Meta+E (KDE) and the folders other applications open** only when
  asked: the Windows installer, `install.sh`,
  Settings or `--file-manager=on`. Uninstalling gives them back. Windows 11 no longer lets the
  registry change Win+E: a process without a window takes it (`docs/architecture.md`).
- English, Spanish, Galician and Italian.
- The website is https://horreo.tanis.codes, made from ted's: `site/`, in English. It serves
  `install.sh` and the signed APT and DNF repositories.
- `gpui-kit` stays at the version telaio pins. `cargo tree -d --depth 0 | grep gpui`
  prints nothing.

## Pending decisions (ask before choosing)

- An AUR package.
- Code signing on Windows.

## Architecture

See `docs/architecture.md`. In short: `horreo-core` (no IO), `horreo-fs`, `horreo-net` and
`horreo-desktop` (no gpui), `horreo-cli`, and `horreo-app` with `state/` and `views/`.

## Rules

- **No data is lost.** Nothing overwrites without asking. A copy is written under another name and
  renamed at the end. Tests in `horreo-fs` hold this.
- `render` does no work in proportion to the files of a folder, and never touches the disk.
- Nothing blocks the window: a network folder can take seconds to answer. The disk, `gio`, D-Bus and
  the clipboard are used from a background thread.
- An idle window does no work: folders are watched, not polled.
- Passwords are never logged, nor written in the settings, nor passed as arguments of a command.
- A change the user sees updates `site/docs-src/pages/` in the same commit, and `make docs` passes.
- A dialog as tall as its content uses `ModalPlacement::DEFAULT`, never `Centered`.

## Testing

- `HORREO_LOG=debug` raises the level of the log, which is in `~/.local/state/horreo/`.
- Tests never touch the real trash, shortcuts, `mimeapps.list` or keyring. The Meta+E code is tried
  in a KWin of its own: `dbus-run-session` with `kwin_wayland --virtual` and its own XDG folders.
- Tests run with `--workspace`. `cargo test -p <crate>` alone changes the features of gpui and builds
  it again.
- Windows code is compiled and tested by the `Build` workflow. A change to the integration with
  Windows is also tried by hand on a real one, signing out and in again.

## Commands

`make` lists them. Before a task is done: `make format`, `make lint` and `make test`,
and `make docs` when the user docs change.
