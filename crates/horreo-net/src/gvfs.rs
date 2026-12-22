//! Shared folders through GVfs, with its command line tool `gio`: no library of GNOME to link.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use horreo_core::address::SmbAddress;

use crate::{ConnectError, Credentials, Found, Support};

/// How long a server may take to answer. GVfs has its own limits, longer than anyone waits.
const TIMEOUT: Duration = Duration::from_secs(30);
/// How the keyrings name the passwords of servers.
const KEYRING_SCHEMA: &str = "org.gnome.keyring.NetworkPassword";
/// Discovery listens to the network and has nothing to answer to.
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(8);

pub fn support() -> Support {
    let data = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let data: Vec<PathBuf> = std::env::split_paths(&data)
        .chain(["/usr/local/share".into(), "/usr/share".into()])
        .collect();
    support_in(&data, in_path("gio"))
}

fn support_in(data: &[PathBuf], gio: bool) -> Support {
    let mounts = |name: &str| {
        data.iter()
            .any(|folder| folder.join("gvfs/mounts").join(name).exists())
    };
    match (gio && mounts("trash.mount"), mounts("smb.mount")) {
        (true, true) => Support::Ready,
        (true, false) => Support::MissingSmb,
        (false, _) => Support::MissingGvfs,
    }
}

fn in_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|folder| folder.join(program).is_file())
    })
}

pub fn can_save() -> bool {
    in_path("secret-tool")
}

pub fn connected() -> Vec<SmbAddress> {
    let Some(folder) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return Vec::new();
    };
    std::fs::read_dir(PathBuf::from(folder).join("gvfs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|item| mounted_address(&item.file_name().to_string_lossy()))
        .collect()
}

/// The address of a mount folder of GVfs.
fn mounted_address(name: &str) -> Option<SmbAddress> {
    let rest = name.strip_prefix("smb-share:")?;
    let value = |key: &str| {
        rest.split(',')
            .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))
            .map(unescape)
    };
    Some(SmbAddress {
        user: value("user"),
        host: value("server")?,
        port: value("port").and_then(|port| port.parse().ok()),
        share: value("share"),
        path: String::new(),
    })
}

pub fn connected_path(address: &SmbAddress) -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("gvfs");
    let mount = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .find(|item| is_mount_of(&item.file_name().to_string_lossy(), address))?;
    Some(mount.path().join(&address.path))
}

/// Whether GVfs named a mount folder after `address`:
/// `smb-share:server=nas.local,share=photos,user=ana`.
fn is_mount_of(name: &str, address: &SmbAddress) -> bool {
    let Some(rest) = name.strip_prefix("smb-share:") else {
        return false;
    };
    let value = |key: &str| {
        rest.split(',')
            .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))
    };
    // GVfs writes the names in lowercase, and escapes a comma or a space inside one.
    let same = |found: Option<&str>, wanted: &str| {
        found.is_some_and(|found| unescape(found).eq_ignore_ascii_case(wanted))
    };
    same(value("server"), &address.host)
        && address
            .share
            .as_deref()
            .is_some_and(|share| same(value("share"), share))
        && value("port").and_then(|port| port.parse().ok()) == address.port
        && address
            .user
            .as_deref()
            .is_none_or(|user| same(value("user"), user))
}

fn unescape(text: &str) -> String {
    // The same escapes as in an address.
    SmbAddress::parse(&format!("smb://x/{text}"))
        .ok()
        .and_then(|address| address.share)
        .unwrap_or_else(|| text.to_string())
}

pub fn connect(
    address: &SmbAddress,
    credentials: Option<&Credentials>,
) -> Result<PathBuf, ConnectError> {
    if support() != Support::Ready {
        return Err(ConnectError::Unsupported);
    }
    if let Some(path) = connected_path(address) {
        return Ok(path);
    }
    let address = with_user(address, credentials);
    match mount(&address.mount(), credentials) {
        // The password saved the last time, if any.
        Err(ConnectError::Denied) if credentials.is_none() => {
            let saved = saved(&address).ok_or(ConnectError::Denied)?;
            let address = with_user(&address, Some(&saved));
            mount(&address.mount(), Some(&saved))?;
        }
        result => result?,
    }
    keep(&address, credentials);
    // The FUSE folder shows up right after the mount.
    let start = Instant::now();
    loop {
        if let Some(path) = connected_path(&address) {
            return Ok(path);
        }
        if start.elapsed() > Duration::from_secs(3) {
            return Err(ConnectError::Failed(
                "GVfs mounted the folder without a path: is gvfsd-fuse running?".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Keeps a password the user asked to save in the keyring of the desktop, as GVfs does itself.
fn keep(address: &SmbAddress, credentials: Option<&Credentials>) {
    let Some(Credentials::User {
        name,
        domain,
        password,
        save: true,
    }) = credentials
    else {
        return;
    };
    let mut command = Command::new("secret-tool");
    command
        .args(["store", "--label"])
        .arg(format!("{name}@{}", address.host))
        .args(["xdg:schema", KEYRING_SCHEMA, "protocol", "smb"])
        .args(["server", &address.host, "user", name]);
    if !domain.is_empty() {
        command.args(["domain", domain]);
    }
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let kept = child.and_then(|mut child| {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(password.as_bytes())?;
        }
        child.wait()
    });
    // The folder is connected all the same.
    match kept {
        Ok(status) if status.success() => {}
        Ok(status) => log::warn!("the password was not saved: {status}"),
        Err(error) => log::warn!("the password was not saved: {error}"),
    }
}

/// The password kept for a server, if any.
fn saved(address: &SmbAddress) -> Option<Credentials> {
    let mut command = Command::new("secret-tool");
    command.args(["search", "protocol", "smb", "server", &address.host]);
    if let Some(user) = &address.user {
        command.args(["user", user]);
    }
    let output = run(&mut command, TIMEOUT).ok()?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push('\n');
    // The attributes come apart from the password.
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    parse_saved(&text)
}

fn parse_saved(text: &str) -> Option<Credentials> {
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(" = "))
            .map(str::to_string)
    };
    Some(Credentials::User {
        name: value("attribute.user")?,
        domain: value("attribute.domain").unwrap_or_default(),
        password: value("secret")?,
        save: false,
    })
}

/// The user goes in the address, so GVfs keeps one mount per user and only asks for the password.
fn with_user(address: &SmbAddress, credentials: Option<&Credentials>) -> SmbAddress {
    let mut address = address.clone();
    match credentials {
        Some(Credentials::User { name, domain, .. }) => {
            address.user = Some(match domain.is_empty() {
                true => name.clone(),
                false => format!("{domain};{name}"),
            });
        }
        Some(Credentials::Guest) => address.user = None,
        None => {}
    }
    address
}

fn mount(address: &SmbAddress, credentials: Option<&Credentials>) -> Result<(), ConnectError> {
    let mut command = gio(&["mount"]);
    if credentials == Some(&Credentials::Guest) {
        command.arg("--anonymous");
    }
    let mut child = command
        .arg(address.url())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let mut questions = read_in_background(child.stdout.take());
    let errors = read_in_background(child.stderr.take());
    let answer = converse(&mut child, &mut questions, credentials);
    if answer.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(failed)?;
    answer?;
    if status.success() {
        return Ok(());
    }
    let text: Vec<u8> = errors.iter().flatten().collect();
    let text = String::from_utf8_lossy(&text);
    // Already mounted, by the file manager of the desktop for example.
    if connected_path(address).is_some() {
        return Ok(());
    }
    Err(explain(&text))
}

/// Answers what `gio` asks. A second question for the password means the first was not accepted.
fn converse(
    child: &mut Child,
    questions: &mut mpsc::Receiver<Vec<u8>>,
    credentials: Option<&Credentials>,
) -> Result<(), ConnectError> {
    let start = Instant::now();
    let mut stdin = child.stdin.take();
    let mut pending = String::new();
    let mut password_sent = false;
    loop {
        let left = TIMEOUT.checked_sub(start.elapsed()).ok_or_else(timed_out)?;
        let bytes = match questions.recv_timeout(left) {
            Ok(bytes) => bytes,
            // `gio` closed its output: it ended, well or not.
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => return Err(timed_out()),
        };
        pending.push_str(&String::from_utf8_lossy(&bytes));
        let Some(question) = question(&pending) else {
            continue;
        };
        pending.clear();
        let Some(Credentials::User {
            name,
            domain,
            password,
            ..
        }) = credentials
        else {
            return Err(ConnectError::Denied);
        };
        let answer = match question {
            Question::User => name,
            // Empty takes the default `gio` shows.
            Question::Domain => domain,
            Question::Password if password_sent => return Err(ConnectError::Denied),
            Question::Password => {
                password_sent = true;
                password
            }
        };
        // A line break would answer the next question too.
        if answer.contains(['\n', '\r']) {
            return Err(ConnectError::Denied);
        }
        if let Some(stdin) = &mut stdin {
            stdin
                .write_all(format!("{answer}\n").as_bytes())
                .map_err(failed)?;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Question {
    User,
    Domain,
    Password,
}

/// The question at the end of what `gio` wrote, which runs with `LC_ALL=C`. The line before it is
/// the message of the server, in the language of the system.
fn question(text: &str) -> Option<Question> {
    let line = text.rsplit('\n').next()?.trim_start();
    if !line.ends_with(": ") {
        return None;
    }
    [
        ("User", Question::User),
        ("Domain", Question::Domain),
        ("Password", Question::Password),
    ]
    .into_iter()
    .find_map(|(start, question)| line.starts_with(start).then_some(question))
}

pub fn disconnect(address: &SmbAddress) -> Result<(), ConnectError> {
    let output = run(
        gio(&["mount", "--unmount"]).arg(address.mount().url()),
        TIMEOUT,
    )?;
    match output.status.success() {
        true => Ok(()),
        false => Err(explain(&String::from_utf8_lossy(&output.stderr))),
    }
}

pub fn shares(
    address: &SmbAddress,
    credentials: Option<&Credentials>,
) -> Result<Vec<Found>, ConnectError> {
    if support() != Support::Ready {
        return Err(ConnectError::Unsupported);
    }
    let server = SmbAddress {
        share: None,
        path: String::new(),
        ..with_user(address, credentials)
    };
    if let Err(error) = mount(&server, credentials) {
        // A server that was already mounted says so and still lists.
        log::debug!("the server was not mounted: {error}");
        if error == ConnectError::Denied {
            if credentials.is_none()
                && let Some(saved) = saved(address)
            {
                return shares(address, Some(&saved));
            }
            return Err(error);
        }
    }
    keep(&server, credentials);
    let output = run(gio(&["list", "-a", ATTRIBUTES]).arg(server.url()), TIMEOUT)?;
    if !output.status.success() {
        return Err(explain(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(parse_list(&String::from_utf8_lossy(&output.stdout))
        .into_iter()
        .filter(|found| found.address.share.is_some())
        // The administrative shares of Windows (`C$`, `IPC$`) are hidden everywhere.
        .filter(|found| !found.name.ends_with('$'))
        .map(|mut found| {
            found.address.user.clone_from(&server.user);
            found.address.port = server.port;
            found
        })
        .collect())
}

pub fn servers() -> Vec<Found> {
    if support() != Support::Ready {
        return Vec::new();
    }
    let mut command = gio(&["list", "-a", ATTRIBUTES, "network:///"]);
    match run(&mut command, DISCOVERY_TIMEOUT) {
        Ok(output) => parse_list(&String::from_utf8_lossy(&output.stdout)),
        Err(error) => {
            log::debug!("no server was found: {error}");
            Vec::new()
        }
    }
}

const ATTRIBUTES: &str = "standard::display-name,standard::target-uri";

/// Reads `name <tab> size <tab> (type) <tab> attribute=value attribute=value` and keeps what is
/// a shared folder or a server with them.
fn parse_list(text: &str) -> Vec<Found> {
    const NAME: &str = "standard::display-name=";
    const TARGET: &str = "standard::target-uri=";
    text.lines()
        .filter_map(|line| {
            let attributes = line.rsplit('\t').next()?;
            let target = attributes
                .split(' ')
                .find_map(|part| part.strip_prefix(TARGET))?;
            let address = SmbAddress::parse(target).ok()?;
            // The name may have spaces: it goes up to the next attribute.
            let name = attributes
                .split_once(NAME)
                .map(|(_, rest)| rest.split(" standard::").next().unwrap_or(rest))
                .filter(|name| !name.is_empty())
                .map_or_else(
                    || address.share.clone().unwrap_or(address.host.clone()),
                    str::to_string,
                );
            Some(Found { name, address })
        })
        .collect()
}

fn gio(arguments: &[&str]) -> Command {
    let mut command = Command::new("gio");
    // The questions come in English. The errors come from the daemon, in the user's language.
    command.args(arguments).env("LC_ALL", "C.UTF-8");
    command
}

/// Runs a command to its end, and kills it after `timeout`.
fn run(command: &mut Command, timeout: Duration) -> Result<Output, ConnectError> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let stdout = read_in_background(child.stdout.take());
    let stderr = read_in_background(child.stderr.take());
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            break status;
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(timed_out());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Ok(Output {
        status,
        stdout: stdout.iter().flatten().collect(),
        stderr: stderr.iter().flatten().collect(),
    })
}

/// Sends what a pipe gives as it comes, until it closes.
fn read_in_background(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(count @ 1..) = pipe.read(&mut buffer) {
                if send.send(buffer[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    receive
}

fn failed(error: std::io::Error) -> ConnectError {
    ConnectError::Failed(error.to_string())
}

fn timed_out() -> ConnectError {
    failed(std::io::ErrorKind::TimedOut.into())
}

/// `gio: smb://nas/photos: Failed to mount Windows share: Connection refused` without the tool
/// and the address.
fn explain(text: &str) -> ConnectError {
    let line = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("gio failed");
    let line = line.strip_prefix("gio: ").unwrap_or(line);
    let message = match line.split_once(": ") {
        Some((address, message)) if address.contains("://") => message,
        _ => line,
    };
    ConnectError::Failed(message.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn address(text: &str) -> SmbAddress {
        SmbAddress::parse(text).unwrap()
    }

    #[test]
    fn a_saved_password_is_read_with_its_user() {
        let text = "[/org/freedesktop/secrets/collection/login/3]\nlabel = ana@nas\n\
                    secret = a = b\nschema = org.gnome.keyring.NetworkPassword\n\n\
                    attribute.server = nas\nattribute.user = ana\n";
        let expected = Credentials::User {
            name: "ana".into(),
            domain: String::new(),
            password: "a = b".into(),
            save: false,
        };
        assert!(parse_saved(text) == Some(expected));
        assert!(parse_saved("").is_none());
    }

    #[test]
    fn a_mount_folder_gives_its_address() {
        let found = mounted_address("smb-share:server=nas.local,share=my%20photos").unwrap();
        assert_eq!(found.host, "nas.local");
        assert_eq!(found.share.as_deref(), Some("my photos"));
        assert!(mounted_address("sftp:host=nas").is_none());
    }

    #[test]
    fn a_mount_is_recognized_by_its_folder() {
        let name = "smb-share:server=nas.local,share=my%20photos,user=ana";
        assert!(is_mount_of(
            name,
            &address("smb://NAS.local/My%20Photos/2026")
        ));
        assert!(is_mount_of(
            name,
            &address("smb://ana@nas.local/my%20photos")
        ));
        assert!(!is_mount_of(
            name,
            &address("smb://eva@nas.local/my%20photos")
        ));
        assert!(!is_mount_of(
            name,
            &address("smb://nas.local:1445/my%20photos")
        ));
        assert!(!is_mount_of(name, &address("smb://nas.local/my")));
        assert!(!is_mount_of("sftp:host=nas.local", &address("nas.local/x")));
    }

    #[test]
    fn what_is_missing_is_told_apart() {
        let dir = std::env::temp_dir().join(format!("horreo-gvfs-{}", std::process::id()));
        let mounts = dir.join("gvfs/mounts");
        std::fs::create_dir_all(&mounts).unwrap();
        let data = [dir.clone()];
        assert_eq!(support_in(&data, true), Support::MissingGvfs);
        std::fs::write(mounts.join("trash.mount"), "").unwrap();
        assert_eq!(support_in(&data, true), Support::MissingSmb);
        std::fs::write(mounts.join("smb.mount"), "").unwrap();
        assert_eq!(support_in(&data, true), Support::Ready);
        assert_eq!(support_in(&data, false), Support::MissingGvfs);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_questions_of_gio() {
        assert_eq!(
            question("Introduzca la contraseña:\nUser [ana]: "),
            Some(Question::User)
        );
        assert_eq!(question("Domain [WORKGROUP]: "), Some(Question::Domain));
        assert_eq!(question("x\nPassword: "), Some(Question::Password));
        assert_eq!(question("Password required for nas"), None);
    }

    #[test]
    fn a_list_keeps_the_shared_folders() {
        let text = "a\t0\t(mountable)\tstandard::display-name=My photos standard::target-uri=smb://nas/my%20photos\n\
                    b\t0\t(mountable)\tstandard::display-name=Printer standard::target-uri=ipp://nas/p\n";
        let found = parse_list(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "My photos");
        assert_eq!(found[0].address.share.as_deref(), Some("my photos"));
    }

    #[test]
    fn an_error_loses_the_tool_and_the_address() {
        let error = explain("gio: smb://nas/x/: Connection refused\n");
        assert_eq!(error, ConnectError::Failed("Connection refused".into()));
    }
}
