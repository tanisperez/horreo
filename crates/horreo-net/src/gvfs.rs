//! Shared folders and computers over SSH through GVfs, with its command line tool `gio`: no library of GNOME to link.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use horreo_core::address::{Scheme, ServerAddress};

use crate::{ConnectError, Credentials, Found, HostKey, Support, ssh};

/// How long a server may take to answer. GVfs has its own limits, longer than anyone waits.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(30);
/// How the keyrings name the passwords of servers.
const KEYRING_SCHEMA: &str = "org.gnome.keyring.NetworkPassword";
/// Discovery listens to the network and has nothing to answer to.
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(8);

pub fn support(scheme: Scheme) -> Support {
    let data = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let data: Vec<PathBuf> = std::env::split_paths(&data)
        .chain(["/usr/local/share".into(), "/usr/share".into()])
        .collect();
    let programs = match scheme {
        Scheme::Smb => in_path("gio"),
        Scheme::Sftp => in_path("gio") && in_path("ssh"),
    };
    support_in(&data, scheme, programs)
}

fn support_in(data: &[PathBuf], scheme: Scheme, programs: bool) -> Support {
    let mounts = |name: &str| {
        data.iter()
            .any(|folder| folder.join("gvfs/mounts").join(name).exists())
    };
    if !programs || !mounts("trash.mount") {
        return Support::MissingGvfs;
    }
    match scheme {
        Scheme::Smb if mounts("smb.mount") => Support::Ready,
        Scheme::Smb => Support::MissingSmb,
        Scheme::Sftp if mounts("sftp.mount") => Support::Ready,
        Scheme::Sftp => Support::MissingGvfs,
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

pub fn connected() -> Vec<ServerAddress> {
    let Some(folder) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return Vec::new();
    };
    std::fs::read_dir(PathBuf::from(folder).join("gvfs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|item| ServerAddress::from_gvfs(&item.file_name().to_string_lossy()))
        .collect()
}

pub fn connected_path(address: &ServerAddress) -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("gvfs");
    let mount = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .find(|item| is_mount_of(&item.file_name().to_string_lossy(), address))?;
    Some(mount.path().join(&address.path))
}

/// Whether GVfs named a mount folder after `address`:
/// `smb-share:server=nas.local,share=photos,user=ana`.
fn is_mount_of(name: &str, address: &ServerAddress) -> bool {
    let Some(mount) = ServerAddress::from_gvfs(name) else {
        return false;
    };
    match (&mount.share, &address.share) {
        // GVfs writes the names in lowercase.
        (Some(found), Some(wanted)) => {
            mount.same_server(address)
                && found.eq_ignore_ascii_case(wanted)
                && address.user.as_deref().is_none_or(|user| {
                    mount
                        .user
                        .as_deref()
                        .is_some_and(|found| found.eq_ignore_ascii_case(user))
                })
        }
        (None, None) => address.scheme == Scheme::Sftp && mount.same_server(address),
        _ => false,
    }
}

pub fn connect(
    address: &ServerAddress,
    credentials: Option<&Credentials>,
) -> Result<PathBuf, ConnectError> {
    if support(address.scheme) != Support::Ready {
        return Err(ConnectError::Unsupported);
    }
    match address.scheme {
        Scheme::Smb => connect_mount(address, credentials),
        Scheme::Sftp => connect_ssh(address, credentials),
    }
}

/// Connects a computer over SSH. Its path is the folder of the address, or the home folder there.
fn connect_ssh(
    address: &ServerAddress,
    credentials: Option<&Credentials>,
) -> Result<PathBuf, ConnectError> {
    let address = with_user(address, credentials);
    if connected_path(&address).is_none() {
        ssh::check(&address)?;
    }
    let path = connect_mount(&address, credentials).map_err(|error| {
        let error = match error {
            // The message is in the language of the system: `ssh` tells what happened.
            ConnectError::Failed(_) => ssh::explain(&address).unwrap_or(error),
            error => error,
        };
        match (error, credentials) {
            // It asked for a password, or for the one of a key.
            (ConnectError::Denied, None) => ConnectError::KeyDenied,
            (ConnectError::KeyDenied, Some(_)) => ConnectError::Denied,
            (error, _) => error,
        }
    })?;
    match address.path.is_empty() {
        true => Ok(home(&address).map_or(path.clone(), |home| path.join(home))),
        false => Ok(path),
    }
}

/// The home folder of the user in a connected computer, from its root.
fn home(address: &ServerAddress) -> Option<String> {
    let output = run(&mut gio(&["mount", "--list", "--detail"]), TIMEOUT).ok()?;
    parse_home(&String::from_utf8_lossy(&output.stdout), address)
}

/// Reads the `default_location` of a mount, after the line `Mount(0): ana on nas -> sftp://ana@nas/`.
fn parse_home(text: &str, address: &ServerAddress) -> Option<String> {
    let mut mounts = text.lines().skip_while(|line| {
        !line
            .rsplit_once(" -> ")
            .and_then(|(_, url)| ServerAddress::parse(url).ok())
            .is_some_and(|mount| mount.same_server(address))
    });
    mounts.next()?;
    mounts
        .take_while(|line| !line.contains(" -> "))
        .find_map(|line| line.trim().strip_prefix("default_location="))
        .and_then(|url| ServerAddress::parse(url).ok())
        .map(|home| home.path)
}

/// Mounts what the address says, unless it is already.
fn connect_mount(
    address: &ServerAddress,
    credentials: Option<&Credentials>,
) -> Result<PathBuf, ConnectError> {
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

pub fn trust(address: &ServerAddress, key: &HostKey) -> Result<(), ConnectError> {
    ssh::trust(address, key)
}

/// Keeps a password the user asked to save in the keyring of the desktop, as GVfs does itself.
fn keep(address: &ServerAddress, credentials: Option<&Credentials>) {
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
        .args(["xdg:schema", KEYRING_SCHEMA])
        .args(["protocol", address.scheme.name()])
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
fn saved(address: &ServerAddress) -> Option<Credentials> {
    let mut command = Command::new("secret-tool");
    command.args(["search", "protocol", address.scheme.name()]);
    command.args(["server", &address.host]);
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
fn with_user(address: &ServerAddress, credentials: Option<&Credentials>) -> ServerAddress {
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

fn mount(address: &ServerAddress, credentials: Option<&Credentials>) -> Result<(), ConnectError> {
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
        // `ssh` did not know the server after all. Only the user can trust it.
        if question == Question::Choice {
            return Err(ConnectError::Failed(
                "the identity of the server could not be checked".into(),
            ));
        }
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
            Question::Choice => continue,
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
    /// Whether to go on with a server nobody knows.
    Choice,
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
        ("Choice", Question::Choice),
    ]
    .into_iter()
    .find_map(|(start, question)| line.starts_with(start).then_some(question))
}

pub fn disconnect(address: &ServerAddress) -> Result<(), ConnectError> {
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
    address: &ServerAddress,
    credentials: Option<&Credentials>,
) -> Result<Vec<Found>, ConnectError> {
    if address.scheme != Scheme::Smb || support(Scheme::Smb) != Support::Ready {
        return Err(ConnectError::Unsupported);
    }
    let server = ServerAddress {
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
    if support(Scheme::Smb) != Support::Ready {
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
            let address = ServerAddress::parse(target)
                .ok()
                .filter(|address| address.scheme == Scheme::Smb)?;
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
pub(crate) fn run(command: &mut Command, timeout: Duration) -> Result<Output, ConnectError> {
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

pub(crate) fn failed(error: std::io::Error) -> ConnectError {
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

    fn address(text: &str) -> ServerAddress {
        ServerAddress::parse(text).unwrap()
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
    fn a_computer_over_ssh_is_recognized_by_its_folder() {
        let name = "sftp:host=nas.local,user=ana";
        assert!(is_mount_of(name, &address("sftp://ana@nas.local/srv")));
        assert!(!is_mount_of(name, &address("sftp://nas.local")));
        assert!(!is_mount_of(name, &address("smb://ana@nas.local")));
    }

    #[test]
    fn the_home_folder_of_a_computer() {
        let text = "Mount(0): photos on nas -> smb://nas/photos/\n  Type: GDaemonMount\n\
                    Mount(1): ana on nas -> sftp://ana@nas/\n  Type: GDaemonMount\n  \
                    default_location=sftp://ana@nas/home/ana%20m\n\
                    Mount(2): eva on nas -> sftp://eva@nas/\n";
        let home = |url: &str| parse_home(text, &address(url));
        assert_eq!(home("sftp://ana@nas").as_deref(), Some("home/ana m"));
        assert_eq!(home("sftp://eva@nas"), None);
        assert_eq!(home("smb://nas/photos"), None);
    }

    #[test]
    fn what_is_missing_is_told_apart() {
        let dir = std::env::temp_dir().join(format!("horreo-gvfs-{}", std::process::id()));
        let mounts = dir.join("gvfs/mounts");
        std::fs::create_dir_all(&mounts).unwrap();
        let data = [dir.clone()];
        assert_eq!(support_in(&data, Scheme::Smb, true), Support::MissingGvfs);
        std::fs::write(mounts.join("trash.mount"), "").unwrap();
        assert_eq!(support_in(&data, Scheme::Smb, true), Support::MissingSmb);
        std::fs::write(mounts.join("smb.mount"), "").unwrap();
        assert_eq!(support_in(&data, Scheme::Smb, true), Support::Ready);
        assert_eq!(support_in(&data, Scheme::Smb, false), Support::MissingGvfs);
        assert_eq!(support_in(&data, Scheme::Sftp, true), Support::MissingGvfs);
        std::fs::write(mounts.join("sftp.mount"), "").unwrap();
        assert_eq!(support_in(&data, Scheme::Sftp, true), Support::Ready);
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
        assert_eq!(question("[2] Cancel\nChoice: "), Some(Question::Choice));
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
