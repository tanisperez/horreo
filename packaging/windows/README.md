# Windows packaging

| File | Purpose |
| --- | --- |
| `horreo.iss` | Inno Setup installer, for the current user, without administrator rights |
| `console.manifest`, `merge-manifest.ps1` | keep a double click from opening a console window |

`horreo.exe` is a console binary, so a terminal waits for `horreo --help` and reads its exit code.
`merge-manifest.ps1` runs after the release build and before packaging.

## Win+E

The installer does not write the change itself. It asks the installed program, so there is only one
copy of the rules (`crates/horreo-desktop/src/shortcut.rs`, explained in `docs/architecture.md`).

1. A first install shows the option unchecked. Checking it runs `horreo --file-manager=on`.
2. An upgrade by hand shows the option as Win+E is now, since Settings can change it.
3. A silent upgrade, as the updater runs it, does not change it.
4. The process that listens for the key has the program open. Every upgrade stops it first with
   `--shortcut-listener=stop`, and starts it again at the end.
5. The uninstaller runs `horreo --file-manager=off` before it removes the program.
6. When Win+E changes, the last page says to sign out and in again.

## Testing it

On Windows, with Inno Setup 6:

```powershell
cargo build --release
ISCC.exe /DAppVersion=0.1.0 /DSourceExe=%CD%\target\release\horreo.exe packaging\windows\horreo.iss
```
