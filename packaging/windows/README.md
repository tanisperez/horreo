# Windows packaging

| File | Purpose |
| --- | --- |
| `horreo.iss` | Inno Setup installer, for the current user, without administrator rights |
| `console.manifest`, `merge-manifest.ps1` | keep a double click from opening a console window |

`horreo.exe` is a console binary, so a terminal waits for `horreo --help` and reads its exit code.
`merge-manifest.ps1` runs after the release build and before packaging.

## Win+E

Explorer opens a new window through the class `{52205fd8-5dfb-447d-801a-d0b52f2e83e1}`. A command
written under `HKCU\Software\Classes\CLSID\` goes before the one of the system, and
`DelegateExecute` must be empty or the system's own handler wins.

1. A first install shows the option unchecked. Checking it writes the key.
2. An upgrade by hand shows the option as Win+E is now, since Settings can change it.
3. A silent upgrade, as the updater runs it, does not touch it.
4. The uninstaller removes the key only when it still opens Hórreo.

## Testing it

On Windows, with Inno Setup 6:

```powershell
cargo build --release
ISCC.exe /DAppVersion=0.1.0 /DSourceExe=%CD%\target\release\horreo.exe packaging\windows\horreo.iss
```
