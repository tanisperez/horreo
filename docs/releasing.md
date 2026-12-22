# Releasing

Pushing a tag publishes a version. The `Release` workflow builds the packages, attaches them to the
GitHub release of the tag and publishes it with `latest.json`, which the in-app updater reads.

## Versions

- The version is `version` under `[workspace.package]` in `Cargo.toml`. The tag is `v` plus it.
- Between two releases it is the next one with `-dev`. Those builds show their commit in About.
- A tag with a suffix (`v0.1.0-rc.1`) becomes a pre-release, which the updater never offers.

## Steps

1. Check that every issue of the milestone is closed and that `make format`, `make lint` and
   `make test` pass on `main`.
2. Review the dependencies: `cargo audit`, late versions, and the advisories of the ones that read
   other people's data (`image`, `zip`, `trash`, `zbus`).
3. Optionally, try every package without publishing: `gh workflow run release.yml`.
4. Finish `release-notes/X.Y.Z.md`. The app embeds it for What's new.
5. Set the version without `-dev`, run `cargo check` so `Cargo.lock` follows, and commit.
6. Tag and push. The push needs the owner's permission.

   ```
   git tag v0.1.0
   git push origin main v0.1.0
   ```

7. Create the draft. The workflow uploads the packages to it and publishes it.

   ```
   gh release create v0.1.0 --draft --verify-tag --title v0.1.0 --notes-file release-notes/0.1.0.md
   ```

8. Set the version to the next `X.Y.Z-dev` and commit.

If a platform fails, `gh workflow run release.yml -f tag=v0.1.0 -f allow_missing=true` publishes the
other, and `-f platforms=windows-x86_64` adds the missing one later.

## Website

The `Website` workflow publishes `site/` to https://horreo.tanis.codes on every push to `main` that
changes it. The `Release` workflow also starts it after a stable release: the download buttons point
at the new files and the APT and DNF repositories get the new packages
(`packaging/linux/README.md`).

## Packages

| Asset | Content |
| --- | --- |
| `horreo-X.Y.Z-linux-x86_64.tar.gz` | binary, desktop entry, icons and the install script |
| `horreo_X.Y.Z_amd64.deb`, `horreo-X.Y.Z-1.x86_64.rpm` | built with `nfpm` |
| `horreo-X.Y.Z-1-x86_64.pkg.tar.zst` | Arch package |
| `horreo-X.Y.Z-x86_64.AppImage` | the same files in one |
| `horreo-X.Y.Z-windows-x86_64-setup.exe` | Inno Setup, for the user alone |
| `horreo-X.Y.Z-windows-x86_64-portable.zip` | the executable alone |
| `latest.json`, `SHA256SUMS` | for the updater and the install script |

Nothing is signed yet.

## Updates

The updater exists only in builds made with `HORREO_UPDATER=github`, as the workflow does. On Linux
it updates a copy the install script put under a folder of the user. A copy of a package manager
shows nothing. Starting such a build with
`HORREO_UPDATE_URL` set reads another `latest.json`, to try an update between pre-releases.
