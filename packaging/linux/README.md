# Linux packaging

| File | Purpose |
| --- | --- |
| `codes.tanis.horreo.desktop` | desktop entry, for folders and `smb://` addresses |
| `package.sh` | the tarball, the deb, the rpm and the Arch package |
| `nfpm.yaml` | the deb and the rpm |
| `appimage.sh` | the AppImage |
| `install.sh` | installs, updates and removes a copy of the user, and offers Meta+E on KDE |
| `test-install.sh` | tests `install.sh` against fake releases, without network |

GVfs, `secret-tool` and `xdg-utils` are recommended by the packages, not required: without them
Hórreo works with the local disks.

A package cannot change the shortcuts of a user, so the deb, the rpm and the Arch package leave
Meta+E alone. Settings, System or `horreo --file-manager=on` turn it on.
