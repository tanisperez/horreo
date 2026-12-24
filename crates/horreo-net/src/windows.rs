//! Shared folders through Windows, which opens `\\nas\photos` as any other path.

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use horreo_core::address::{Scheme, ServerAddress};

use crate::{ConnectError, Credentials, Found, HostKey, Support};

/// `CREATE_NO_WINDOW`: no console flashes behind the window.
const NO_WINDOW: u32 = 0x0800_0000;
/// `ERROR_ACCESS_DENIED`, `ERROR_LOGON_FAILURE` and the rest Windows gives when it wants a user.
const DENIED: [i32; 5] = [5, 86, 1326, 1327, 1331];

/// The dialog offers no SSH here ([`crate::SSH`]): only an address from outside gets this far.
pub fn support(_: Scheme) -> Support {
    Support::Ready
}

pub fn trust(_: &ServerAddress, _: &HostKey) -> Result<(), ConnectError> {
    Err(ConnectError::Unsupported)
}

pub fn can_save() -> bool {
    true
}

pub fn connected() -> Vec<ServerAddress> {
    Vec::new()
}

pub fn connected_path(address: &ServerAddress) -> Option<PathBuf> {
    // Asking would wait for the network: opening the path tells.
    address.share.as_ref()?;
    Some(PathBuf::from(address.unc()))
}

pub fn connect(
    address: &ServerAddress,
    credentials: Option<&Credentials>,
) -> Result<PathBuf, ConnectError> {
    if address.scheme != Scheme::Smb {
        return Err(ConnectError::Unsupported);
    }
    if address.port.is_some_and(|port| port != 445) {
        return Err(ConnectError::Failed(
            "Windows only connects to port 445".into(),
        ));
    }
    if let Some(Credentials::User {
        name,
        domain,
        password,
        save,
    }) = credentials
    {
        let user = match domain.is_empty() {
            true => name.clone(),
            false => format!("{domain}\\{name}"),
        };
        map(&address.mount().unc(), &user, password, *save)?;
    }
    let path = PathBuf::from(address.unc());
    open(&path)?;
    Ok(path)
}

fn open(path: &Path) -> Result<(), ConnectError> {
    match std::fs::read_dir(path) {
        Ok(_) => Ok(()),
        Err(error)
            if error
                .raw_os_error()
                .is_some_and(|code| DENIED.contains(&code)) =>
        {
            Err(ConnectError::Denied)
        }
        Err(error) => Err(ConnectError::Failed(error.to_string())),
    }
}

/// Connects with a user, and with `save` keeps it in the Credential Manager. The password goes through the
/// standard input: the arguments of a process can be read by others.
fn map(unc: &str, user: &str, password: &str, save: bool) -> Result<(), ConnectError> {
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
        [Console]::InputEncoding = [Text.Encoding]::UTF8; \
        $password = [Console]::In.ReadLine(); \
        $save = $env:HORREO_SAVE -eq '1'; \
        try { New-SmbMapping -RemotePath $env:HORREO_UNC -UserName $env:HORREO_USER \
        -Password $password -SaveCredentials:$save -Persistent $save | Out-Null } \
        catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }";
    let output = powershell(
        SCRIPT,
        &[
            ("HORREO_UNC", unc),
            ("HORREO_USER", user),
            ("HORREO_SAVE", if save { "1" } else { "0" }),
        ],
        password,
    )?;
    match output {
        Ok(_) => Ok(()),
        Err(message) => Err(ConnectError::Failed(message)),
    }
}

pub fn disconnect(address: &ServerAddress) -> Result<(), ConnectError> {
    const SCRIPT: &str = "Remove-SmbMapping -RemotePath $env:HORREO_UNC -Force -UpdateProfile";
    let unc = address.mount().unc();
    powershell(SCRIPT, &[("HORREO_UNC", &unc)], "")?
        .map(|_| ())
        .map_err(ConnectError::Failed)
}

pub fn shares(
    address: &ServerAddress,
    _credentials: Option<&Credentials>,
) -> Result<Vec<Found>, ConnectError> {
    // `net view` has no option for the port nor the user: it uses the saved one.
    let output = Command::new("net")
        .args(["view", &format!("\\\\{}", address.host)])
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|error| ConnectError::Failed(error.to_string()))?;
    if !output.status.success() {
        return Err(ConnectError::Denied);
    }
    Ok(shares_in(&String::from_utf8_lossy(&output.stdout))
        .into_iter()
        .map(|name| Found {
            address: ServerAddress {
                share: Some(name.clone()),
                path: String::new(),
                ..address.clone()
            },
            name,
        })
        .collect())
}

/// The first column of the table `net view` prints after its dashed line. The second one, the
/// type, is translated, so the columns are told apart by two spaces.
fn shares_in(text: &str) -> Vec<String> {
    text.lines()
        .skip_while(|line| !line.starts_with("---"))
        .skip(1)
        .take_while(|line| line.contains("  "))
        .filter_map(|line| line.split("  ").next())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

pub fn servers() -> Vec<Found> {
    // Windows shows its neighbors only through the shell, which has no safe API here.
    Vec::new()
}

/// Runs a script. The outer error is not being able to start it, the inner one its message.
fn powershell(
    script: &str,
    environment: &[(&str, &str)],
    input: &str,
) -> Result<Result<String, String>, ConnectError> {
    let failed = |error: std::io::Error| ConnectError::Failed(error.to_string());
    let mut child = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .envs(environment.iter().copied())
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(format!("{input}\r\n").as_bytes())
            .map_err(failed)?;
    }
    let output = child.wait_with_output().map_err(failed)?;
    Ok(match output.status.success() {
        true => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        false => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shares_of_net_view() {
        let text = "Shared resources at \\\\nas\r\n\r\nShare name   Type  Used as  Comment\r\n\r\n\
                    -----------------\r\nmy photos    Disk\r\nmusic        Disk           Songs\r\n\
                    The command completed successfully.\r\n";
        assert_eq!(shares_in(text), ["my photos", "music"]);
    }
}
