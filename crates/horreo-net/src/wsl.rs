//! The Linux distributions of WSL. Windows shares the files of each one at
//! `\\wsl.localhost\<name>`, a path as any other, and starts the distribution to answer.

#[cfg(windows)]
use std::path::PathBuf;

/// A distribution installed on this Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Distribution {
    pub name: String,
    pub running: bool,
}

/// The installed distributions, by name, all as stopped: [`find_running`] tells the ones that run.
/// Empty outside Windows.
pub fn installed() -> Vec<Distribution> {
    #[cfg(windows)]
    return windows::installed();
    #[cfg(not(windows))]
    Vec::new()
}

/// Marks the ones that run. It starts none of them, but WSL can take seconds to answer the first
/// time in a session.
pub fn find_running(distributions: &mut [Distribution]) {
    #[cfg(windows)]
    windows::find_running(distributions);
    #[cfg(not(windows))]
    let _ = distributions;
}

/// Where the files of a distribution are.
#[cfg(windows)]
pub fn path(name: &str) -> PathBuf {
    PathBuf::from(format!(r"\\wsl.localhost\{name}\"))
}

/// The ones other programs keep for themselves, with nothing of the user inside.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_internal(name: &str) -> bool {
    ["docker-desktop", "rancher-desktop"]
        .iter()
        .any(|internal| name.starts_with(internal))
}

/// The names `wsl.exe --list --quiet` prints, one per line, in UTF-16.
#[cfg_attr(not(windows), allow(dead_code))]
fn names(output: &[u8]) -> Vec<String> {
    let units: Vec<u16> = output
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|line| line.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

#[cfg(windows)]
mod windows {
    use std::os::windows::process::CommandExt as _;
    use std::process::{Command, Stdio};

    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use super::*;

    const LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    /// The `State` of a distribution that is ready, and not being installed or removed.
    const INSTALLED: u32 = 1;
    /// `CREATE_NO_WINDOW`: no console flashes behind the window.
    const NO_WINDOW: u32 = 0x0800_0000;

    pub fn installed() -> Vec<Distribution> {
        let Ok(list) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(LIST) else {
            return Vec::new();
        };
        let mut found: Vec<String> = list
            .enum_keys()
            .flatten()
            .filter_map(|key| list.open_subkey(key).ok())
            .filter(|key| {
                key.get_value::<u32, _>("State")
                    .is_ok_and(|state| state == INSTALLED)
            })
            .filter_map(|key| key.get_value("DistributionName").ok())
            .filter(|name: &String| !is_internal(name))
            .collect();
        found.sort_by_key(|name| name.to_lowercase());
        found
            .into_iter()
            .map(|name| Distribution {
                name,
                running: false,
            })
            .collect()
    }

    pub fn find_running(distributions: &mut [Distribution]) {
        if distributions.is_empty() {
            return;
        }
        let running = running();
        for distribution in distributions {
            distribution.running = running.contains(&distribution.name);
        }
    }

    fn running() -> Vec<String> {
        // It fails, with a message instead of names, when none runs.
        Command::new("wsl.exe")
            .args(["--list", "--running", "--quiet"])
            .creation_flags(NO_WINDOW)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| log::debug!("WSL does not say what runs: {error}"))
            .ok()
            .filter(|output| output.status.success())
            .map(|output| names(&output.stdout))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_names_come_in_utf_16() {
        let output: Vec<u8> = "Ubuntu-24.04\r\nDebian\r\n\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(names(&output), ["Ubuntu-24.04", "Debian"]);
        assert!(names(&[]).is_empty());
    }

    #[test]
    fn the_ones_of_docker_are_not_places() {
        assert!(is_internal("docker-desktop"));
        assert!(is_internal("docker-desktop-data"));
        assert!(!is_internal("Ubuntu"));
    }
}
