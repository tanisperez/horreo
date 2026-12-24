# Linux packaging

| File | Purpose |
| --- | --- |
| `codes.tanis.horreo.desktop` | desktop entry, for folders, and `smb://` and `sftp://` addresses |
| `package.sh` | the tarball, the deb, the rpm and the Arch package |
| `nfpm.yaml` | the deb and the rpm |
| `appimage.sh` | the AppImage |
| `test-install.sh` | tests the install script, `site/install.sh`, against fake releases, without network |
| `repo.sh` | the signed APT and DNF repositories of the website |
| `test-repo.sh` | tests `repo.sh` with podman, in Ubuntu and Fedora containers |

GVfs, `secret-tool` and `xdg-utils` are recommended by the packages, not required: without them
Hórreo works with the local disks.

A package cannot change the shortcuts of a user, so the deb, the rpm and the Arch package leave
Meta+E alone. Settings, System or `horreo --file-manager=on` turn it on.

## Repositories

The `Website` workflow runs `repo.sh` after each stable release and publishes `apt/`, `rpm/` and
`horreo.asc`, the public key of both. They keep the last 3 stable releases. The secrets are
`GPG_PRIVATE_KEY` and `GPG_PASSPHRASE`. Without them the site is published without repositories.

To try a change: `packaging/linux/test-repo.sh <folder with a deb and an rpm>`.
