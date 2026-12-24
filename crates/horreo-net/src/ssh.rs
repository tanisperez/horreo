//! The identity of a computer over SSH, checked with `ssh` itself before GVfs connects: GVfs shows
//! no fingerprint with the recent versions of OpenSSH, so nobody could tell whether to trust it.
//! `ssh` reads the configuration of the user, so names, ports and jumps are the ones GVfs gets.

use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

use horreo_core::address::ServerAddress;

use crate::gvfs::{TIMEOUT, failed, run};
use crate::{ConnectError, HostKey};

/// What `ssh` told of a server.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    LetIn,
    /// The server is the one the user knows, and wants another way to sign in.
    Denied,
    Unknown,
    /// It is not the server the user knows by that name.
    Changed,
    Failed(String),
}

/// Checks that the user already trusts the server. It connects only to get the key of one that is
/// not in the files: a server may shut out who comes many times and does not sign in.
pub fn check(address: &ServerAddress) -> Result<(), ConnectError> {
    match Known::read(address)?.has_server() {
        true => Ok(()),
        false => Err(ConnectError::UnknownHost(Box::new(scan(address)?))),
    }
}

/// Why GVfs could not connect: its own message is in the language of the system. It signs in
/// without the keys that are only in the agent, which GVfs may not reach. `None` when it can.
pub fn explain(address: &ServerAddress) -> Option<ConnectError> {
    let options = ["StrictHostKeyChecking=yes", "IdentityAgent=none"];
    let output = run(&mut ssh(address, &options), TIMEOUT).ok()?;
    match answer(&output) {
        Answer::Denied => Some(ConnectError::KeyDenied),
        Answer::Changed => Some(ConnectError::HostChanged),
        Answer::Failed(message) => Some(ConnectError::Failed(message)),
        Answer::LetIn | Answer::Unknown => None,
    }
}

/// Adds the server to the ones the user trusts, with the very key that was shown.
pub fn trust(address: &ServerAddress, key: &HostKey) -> Result<(), ConnectError> {
    let file = Known::read(address)?
        .files
        .into_iter()
        .next()
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".ssh/known_hosts")))
        .ok_or_else(|| failed(std::io::ErrorKind::NotFound.into()))?;
    append(&file, &key.line).map_err(failed)
}

/// Where `ssh` looks for the key of a server.
#[derive(Debug, PartialEq, Eq)]
struct Known {
    /// How the files call it: `nas.local`, or `[nas.local]:2222`.
    name: String,
    /// The ones of the user first.
    files: Vec<PathBuf>,
}

impl Known {
    /// Asks `ssh`, which reads the settings of the user and does not connect.
    fn read(address: &ServerAddress) -> Result<Known, ConnectError> {
        let mut command = Command::new("ssh");
        command.arg("-G");
        destination(&mut command, address);
        let output = run(&mut command, TIMEOUT)?;
        Ok(Known::parse(&String::from_utf8_lossy(&output.stdout)))
    }

    fn parse(settings: &str) -> Known {
        let value = |key: &str| {
            settings
                .lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(' '))
        };
        let host = value("hostname").unwrap_or_default();
        let name = match (value("hostkeyalias"), value("port")) {
            (Some(alias), _) if alias != "none" => alias.to_string(),
            (_, Some(port)) if port != "22" => format!("[{host}]:{port}"),
            _ => host.to_string(),
        };
        let files = ["userknownhostsfile", "globalknownhostsfile"]
            .into_iter()
            .filter_map(value)
            .flat_map(str::split_whitespace)
            .map(PathBuf::from)
            .filter(|file| file.is_absolute())
            .collect();
        Known { name, files }
    }

    fn has_server(&self) -> bool {
        self.files.iter().filter(|file| file.exists()).any(|file| {
            let mut command = Command::new("ssh-keygen");
            command.args(["-F", &self.name, "-f"]).arg(file);
            run(&mut command, TIMEOUT).is_ok_and(|output| output.status.success())
        })
    }
}

fn append(file: &Path, line: &str) -> std::io::Result<()> {
    if let Some(folder) = file.parent().filter(|folder| !folder.exists()) {
        std::fs::DirBuilder::new().mode(0o700).create(folder)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .mode(0o600)
        .open(file)?;
    // The last line may have no end.
    let mut last = *b"\n";
    if file.metadata()?.len() > 0 {
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
    }
    let start = if last == *b"\n" { "" } else { "\n" };
    file.write_all(format!("{start}{}\n", line.trim_end()).as_bytes())
}

/// Asks the server for its key, as `ssh` would on the first connection, into a file of its own.
fn scan(address: &ServerAddress) -> Result<HostKey, ConnectError> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let base = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let folder = base.join(format!(
        "horreo-ssh-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&folder)
        .map_err(failed)?;
    let key = scan_into(address, &folder.join("known_hosts"));
    let _ = std::fs::remove_dir_all(&folder);
    key
}

fn scan_into(address: &ServerAddress, file: &Path) -> Result<HostKey, ConnectError> {
    let user_file = format!("UserKnownHostsFile=\"{}\"", file.display());
    let options = [
        "StrictHostKeyChecking=accept-new",
        "PreferredAuthentications=none",
        "GlobalKnownHostsFile=/dev/null",
        &user_file,
    ];
    let output = run(&mut ssh(address, &options), TIMEOUT)?;
    let line = std::fs::read_to_string(file).unwrap_or_default();
    if line.trim().is_empty() {
        return Err(ConnectError::Failed(last_line(&errors(&output))));
    }
    let listed = run(Command::new("ssh-keygen").arg("-lf").arg(file), TIMEOUT)?;
    let (fingerprint, kind) = fingerprint(&String::from_utf8_lossy(&listed.stdout))
        .ok_or_else(|| ConnectError::Failed(last_line(&errors(&listed))))?;
    Ok(HostKey {
        kind,
        fingerprint,
        line,
    })
}

/// Reads `256 SHA256:N6uI... nas.local (ED25519)`.
fn fingerprint(text: &str) -> Option<(String, String)> {
    let line = text.lines().next()?;
    let fingerprint = line.split_whitespace().nth(1)?;
    let kind = line.rsplit_once('(')?.1.strip_suffix(')')?;
    Some((fingerprint.to_string(), kind.to_string()))
}

/// The files service of a server, which ends at once: it has nothing to read. It never asks.
fn ssh(address: &ServerAddress, options: &[&str]) -> Command {
    let mut command = Command::new("ssh");
    let always = [
        "BatchMode=yes",
        "ConnectTimeout=10",
        // Without the text a server shows to who connects.
        "LogLevel=ERROR",
        // A connection already open would answer for the server.
        "ControlPath=none",
        "UpdateHostKeys=no",
        "RemoteCommand=none",
        "ClearAllForwardings=yes",
    ];
    for option in always.iter().chain(options) {
        command.args(["-o", option]);
    }
    command.arg("-s");
    destination(&mut command, address);
    command.arg("sftp");
    command
}

fn destination(command: &mut Command, address: &ServerAddress) {
    if let Some(user) = &address.user {
        command.args(["-l", user]);
    }
    if let Some(port) = address.port {
        command.args(["-p", &port.to_string()]);
    }
    // The brackets of an IPv6 address are only for a URL.
    let host = address.host.trim_start_matches('[').trim_end_matches(']');
    command.args(["--", host]);
}

fn errors(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `ssh` does not translate its messages.
fn answer(output: &Output) -> Answer {
    let text = errors(output);
    if text.contains("IDENTIFICATION HAS CHANGED") || text.contains("REVOKED HOST KEY") {
        Answer::Changed
    } else if text.contains("Host key verification failed") {
        Answer::Unknown
    } else if output.status.success() {
        Answer::LetIn
    // `ana@nas: Permission denied (publickey).`, and not the one of a file of the user.
    } else if text.contains("Permission denied (") {
        Answer::Denied
    } else {
        Answer::Failed(last_line(&text))
    }
}

fn last_line(text: &str) -> String {
    let line = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("ssh failed");
    line.strip_prefix("ssh: ").unwrap_or(line).to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;

    use pretty_assertions::assert_eq;

    use super::*;

    fn told(stderr: &str) -> Answer {
        answer(&Output {
            status: ExitStatus::from_raw(255 << 8),
            stdout: Vec::new(),
            stderr: stderr.into(),
        })
    }

    #[test]
    fn what_ssh_says_of_a_server() {
        assert_eq!(
            told("ana@nas: Permission denied (publickey).\n"),
            Answer::Denied
        );
        assert_eq!(
            told(
                "No ED25519 host key is known for nas and you have requested strict checking.\n\
                 Host key verification failed.\n"
            ),
            Answer::Unknown
        );
        assert_eq!(
            told(
                "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\n\
                 Host key verification failed.\n"
            ),
            Answer::Changed
        );
        assert_eq!(
            told("ssh: connect to host nas port 22: Connection refused\n"),
            Answer::Failed("connect to host nas port 22: Connection refused".into())
        );
    }

    #[test]
    fn a_fingerprint_comes_with_its_kind() {
        assert_eq!(
            fingerprint("256 SHA256:N6uIgIa9 [nas.local]:2222 (ED25519)\n"),
            Some(("SHA256:N6uIgIa9".into(), "ED25519".into()))
        );
        assert_eq!(fingerprint("nas is not a public key file."), None);
    }

    #[test]
    fn the_name_and_the_files_of_the_known_servers() {
        let known = |port: &str, more: &str| {
            Known::parse(&format!(
                "hostname nas.local\nport {port}\n{more}\
                 globalknownhostsfile /etc/ssh/ssh_known_hosts\n\
                 userknownhostsfile /home/ana/.ssh/known_hosts /home/ana/.ssh/two\n"
            ))
        };
        let usual = known("22", "");
        assert_eq!(usual.name, "nas.local");
        assert_eq!(usual.files[0], Path::new("/home/ana/.ssh/known_hosts"));
        assert_eq!(usual.files.len(), 3);
        assert_eq!(known("2222", "").name, "[nas.local]:2222");
        assert_eq!(known("2222", "hostkeyalias home\n").name, "home");
    }

    #[test]
    fn a_server_is_added_after_the_others() {
        let dir = std::env::temp_dir().join(format!("horreo-known-{}", std::process::id()));
        let file = dir.join("ssh/known_hosts");
        std::fs::create_dir_all(&dir).unwrap();
        append(&file, "nas ssh-ed25519 AAAA\n").unwrap();
        append(&file, "pi ssh-ed25519 BBBB").unwrap();
        // As an editor may leave it.
        std::fs::write(&file, "nas ssh-ed25519 AAAA").unwrap();
        append(&file, "pi ssh-ed25519 BBBB\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "nas ssh-ed25519 AAAA\npi ssh-ed25519 BBBB\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
