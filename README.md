# Hórreo

[![Latest release](https://img.shields.io/github/v/release/tanisperez/horreo)](https://github.com/tanisperez/horreo/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/tanisperez/horreo/build.yml?branch=main&label=build)](https://github.com/tanisperez/horreo/actions/workflows/build.yml)
[![License](https://img.shields.io/github/license/tanisperez/horreo)](LICENSE)
[![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20Windows-blue)](https://github.com/tanisperez/horreo/releases/latest)

A fast, native file explorer for Linux and Windows. Tabs, icon, list, column and gallery views,
Quick look with the space bar, shared SMB folders, computers over SSH on Linux, and copies that can
be paused, undone and continued after a name conflict. No accounts, no telemetry. A *hórreo* is the
raised granary of Galicia, where things are kept safe.

[Website](https://horreo.tanis.codes) · [Download](https://horreo.tanis.codes/install.html) ·
[Documentation](https://horreo.tanis.codes/docs/)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/img/hero-dark.webp">
  <img src="site/img/hero-light.webp" alt="The Hórreo window: three tabs, the side bar and a folder of landscapes in the icon view.">
</picture>

Look through pictures in the gallery:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/img/gallery-dark.webp">
  <img src="site/img/gallery-light.webp" alt="The gallery view: a large picture, its details beside it and a strip with the others.">
</picture>

## Install

Every release on [GitHub](https://github.com/tanisperez/horreo/releases/latest) has packages for
Linux x86_64 and Windows x86_64.

### Linux

```
curl -fsSL https://horreo.tanis.codes/install.sh | bash
```

The script installs the latest release under `~/.local`, updates it when it runs again and removes
it with `--uninstall`. There are also signed APT and DNF
repositories, an Arch package and an AppImage: see the
[download page](https://horreo.tanis.codes/install.html).

Shared folders and computers over SSH need GVfs, the first with its SMB part. GNOME installs it by
default and KDE does not:

| Distribution | Command |
| --- | --- |
| Arch, CachyOS | `sudo pacman -S gvfs gvfs-smb` |
| Debian, Ubuntu | `sudo apt install gvfs-backends gvfs-fuse` |
| Fedora | `sudo dnf install gvfs-smb gvfs-fuse` |

### Windows

The installer needs no administrator rights. The packages are not signed yet, so SmartScreen shows
a warning the first time. The portable zip has nothing to install.

### As the file manager of the system

Hórreo can open with the shortcut of the system's file manager, Win+E on Windows and Meta+E on KDE.
It only takes it over when asked, in any of these places:

- the Windows installer, with the option "Use Hórreo as the file manager";
- the Linux install script, which asks on KDE, or takes it with `--file-manager`;
- Settings, System;
- a terminal, with `horreo --file-manager=on` (`off` gives it back, `status` shows how it is).

It also opens the folders of other applications, "Show in folder" included. Uninstalling
with the Windows installer or the install script gives everything back. Before removing a `.deb`,
`.rpm` or Arch package, or the portable executable, run `horreo --file-manager=off`.

On Windows the change of Win+E applies after signing out and in again. While it is on, a small process of
Hórreo without a window starts with the session to receive the key.

## Keys

`F1` shows all of them. The ones used most:

| Keys | Action |
| --- | --- |
| `Ctrl+1` to `Ctrl+4` | Icons, list, columns, gallery |
| `Space` | Quick look |
| `Ctrl+T`, `Ctrl+W` | New tab, close tab |
| `Alt+Left`, `Alt+Right`, `Alt+Up` | Back, forward, parent folder |
| `Ctrl+K` | Search files, folders and actions |
| `Ctrl+F` | Find files under the folder |
| `F2`, `Delete`, `Ctrl+Z` | Rename, move to the trash, undo |
| `Ctrl+H` | Hidden files |

## Building from source

Rust stable and, on Linux, the development packages listed in
[`build.yml`](.github/workflows/build.yml).

```
make run       # debug build
make install   # release build under ~/.local
```

`make` alone lists every target.

## Documentation

- [User documentation](https://horreo.tanis.codes/docs/)
- [Architecture](docs/architecture.md)
- [Design system](docs/design-system.md)
- [Translations](docs/i18n.md)
- [Releasing](docs/releasing.md)

## Built with

[Rust](https://www.rust-lang.org), [gpui-kit](https://crates.io/crates/gpui-kit) and
[telaio](https://github.com/tanisperez/telaio), the design system shared with
[ted](https://github.com/tanisperez/ted) and [Postino](https://github.com/tanisperez/postino).

## License

[Apache-2.0](LICENSE)
