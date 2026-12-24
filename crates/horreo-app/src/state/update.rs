//! The in-app updater, as Postino's: Hórreo's [`SETUP`] for telaio-app's `Updater`, which runs
//! the checks, the downloads and the installs (`views/update.rs` holds the glue).
//!
//! The feature exists only in builds made with `HORREO_UPDATER=github` (the release CI sets it for
//! Windows and Linux) on a platform `telaio-update` knows. On Linux, a copy the install
//! script installed in a prefix the user can write (`~/.local` by default) downloads and installs
//! updates like Windows; the other manual installs (the tarball, the AppImage, a script
//! install under `/usr/local`) only announce new versions, and a package managed copy (deb, rpm,
//! Arch) shows nothing.

use horreo_cli::IDENTITY;
use telaio_app::update::UpdaterSetup;
use telaio_update::UpdaterConfig;

/// Hórreo's updater: releases of `tanisperez/horreo`, `HORREO_UPDATE_URL` to test an update between
/// pre-releases (`docs/releasing.md`).
pub const UPDATER: UpdaterConfig = UpdaterConfig {
    owner: "tanisperez",
    repo: "horreo",
    app_name: IDENTITY.name,
    dir_name: IDENTITY.slug,
    url_env: "HORREO_UPDATE_URL",
    version: env!("CARGO_PKG_VERSION"),
};

/// The command that installs Hórreo on Linux and, run again, updates it. The same as in the
/// README.
pub const INSTALL_COMMAND: &str = "curl -fsSL https://horreo.tanis.codes/install.sh | bash";

/// What Hórreo tells telaio-app's `Updater`.
pub static SETUP: UpdaterSetup = UpdaterSetup {
    config: UPDATER,
    build_flag: option_env!("HORREO_UPDATER"),
    install_command: INSTALL_COMMAND,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// The updater looks for `share/<dir_name>/installed-files`, which the install script writes.
    #[test]
    fn the_install_script_uses_the_folder_the_updater_looks_in() {
        let script = include_str!("../../../../site/install.sh");
        let name = script.lines().find_map(|line| line.strip_prefix("name="));
        assert_eq!(name, Some(UPDATER.dir_name));
        assert!(script.contains("$prefix/share/$name/installed-files"));
    }
}
