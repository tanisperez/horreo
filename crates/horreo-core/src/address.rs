//! The address of a server as people write it: `smb://nas.local/photos`, `\\nas\photos` or just
//! `nas.local` for shared folders, and `sftp://ana@raspberry.local` for the files of a computer
//! over SSH.

use std::fmt;

/// Why a text is not the address of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("the address is empty")]
    Empty,
    #[error("only smb:// and sftp:// addresses are supported")]
    Scheme,
    #[error("the server name is not valid")]
    Host,
    #[error("the port is not valid")]
    Port,
}

/// How to talk to a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scheme {
    /// Shared folders.
    Smb,
    /// The files of a computer over SSH. It has no shares: the path starts at its root.
    Sftp,
}

impl Scheme {
    /// Reads the part of an address before `://`.
    pub fn parse(text: &str) -> Option<Scheme> {
        match text.to_ascii_lowercase().as_str() {
            "smb" => Some(Scheme::Smb),
            "sftp" | "ssh" => Some(Scheme::Sftp),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Scheme::Smb => "smb",
            Scheme::Sftp => "sftp",
        }
    }
}

/// A server, and the share and folder inside it when the address has them. It never holds a
/// password: one written in the address (`smb://me:secret@nas`) is dropped.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ServerAddress {
    pub scheme: Scheme,
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
    /// Always `None` over SSH.
    pub share: Option<String>,
    /// The folder inside the share, or from the root of the server over SSH, with `/` and without
    /// one at either end. Empty for the top of the share, or the home folder over SSH.
    pub path: String,
}

impl ServerAddress {
    /// Reads an address in any of the forms above.
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        let (scheme, rest, encoded) = match text.split_once("://") {
            Some((scheme, rest)) => {
                let scheme = Scheme::parse(scheme).ok_or(AddressError::Scheme)?;
                (scheme, rest.to_string(), true)
            }
            None => (Scheme::Smb, text.replace('\\', "/"), false),
        };
        let rest = rest.trim_start_matches('/');
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (user, server) = match authority.rsplit_once('@') {
            Some((user, server)) => (user.split(':').next(), server),
            None => (None, authority),
        };
        let (host, port) = split_port(server)?;
        let valid = |c: char| c.is_alphanumeric() || "-._[]:".contains(c);
        if host.is_empty() || !host.chars().all(valid) {
            return Err(AddressError::Host);
        }
        let read = |part: &str| {
            if encoded {
                decode(part)
            } else {
                part.to_string()
            }
        };
        let mut parts = path.split('/').filter(|part| !part.is_empty()).map(read);
        Ok(ServerAddress {
            scheme,
            user: user.map(read).filter(|user| !user.is_empty()),
            host: host.to_string(),
            port,
            share: match scheme {
                Scheme::Smb => parts.next(),
                Scheme::Sftp => None,
            },
            path: parts.collect::<Vec<_>>().join("/"),
        })
    }

    /// Reads the name of the folder where GVfs mounts a share or a computer:
    /// `smb-share:server=nas.local,share=photos,user=ana` or `sftp:host=raspberry.local,user=ana`.
    pub fn from_gvfs(name: &str) -> Option<ServerAddress> {
        let (kind, parameters) = name.split_once(':')?;
        let (scheme, host) = match kind {
            "smb-share" => (Scheme::Smb, "server"),
            "sftp" => (Scheme::Sftp, "host"),
            _ => return None,
        };
        // GVfs escapes a comma or a space inside a name as a URL does.
        let value = |key: &str| {
            parameters
                .split(',')
                .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))
                .map(decode)
        };
        Some(ServerAddress {
            scheme,
            user: value("user"),
            host: value(host)?,
            port: value("port").and_then(|port| port.parse().ok()),
            share: value("share"),
            path: String::new(),
        })
    }

    /// Whether both are the same server, whatever the share, the folder and the letter case. Over
    /// SSH each user is a connection of its own.
    pub fn same_server(&self, other: &ServerAddress) -> bool {
        self.scheme == other.scheme
            && self.host.eq_ignore_ascii_case(&other.host)
            && self.port == other.port
            && (self.scheme == Scheme::Smb || self.user == other.user)
    }

    /// The same address without the folder inside the share: what is mounted.
    pub fn mount(&self) -> ServerAddress {
        ServerAddress {
            path: String::new(),
            ..self.clone()
        }
    }

    /// `smb://user@nas.local/photos/2026`, with what a URL does not allow escaped.
    pub fn url(&self) -> String {
        let mut url = format!("{}://", self.scheme.name());
        if let Some(user) = &self.user {
            url.push_str(&encode(user));
            url.push('@');
        }
        url.push_str(&self.server());
        for part in self
            .share
            .iter()
            .map(String::as_str)
            .chain(self.path.split('/'))
        {
            if !part.is_empty() {
                url.push('/');
                url.push_str(&encode(part));
            }
        }
        url
    }

    /// `\\nas\photos\2026`, what Windows opens by itself. It has no place for a port.
    pub fn unc(&self) -> String {
        let mut unc = format!("\\\\{}", self.host);
        for part in self
            .share
            .iter()
            .map(String::as_str)
            .chain(self.path.split('/'))
        {
            if !part.is_empty() {
                unc.push('\\');
                unc.push_str(part);
            }
        }
        unc
    }

    /// The host, with its port when it has one.
    pub fn server(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }
}

impl fmt::Display for ServerAddress {
    /// As shown to people: nothing escaped and without the user.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}://{}", self.scheme.name(), self.server())?;
        if let Some(share) = &self.share {
            write!(f, "/{share}")?;
        }
        if !self.path.is_empty() {
            write!(f, "/{}", self.path)?;
        }
        Ok(())
    }
}

/// Splits `nas:1445`. The colons inside the brackets of an IPv6 address are not a port.
fn split_port(server: &str) -> Result<(&str, Option<u16>), AddressError> {
    let after_brackets = server.rfind(']').map_or(0, |end| end + 1);
    match server[after_brackets..].rfind(':') {
        Some(colon) => {
            let (host, port) = server.split_at(after_brackets + colon);
            let port = port[1..].parse().map_err(|_| AddressError::Port)?;
            Ok((host, Some(port)))
        }
        None => Ok((server, None)),
    }
}

/// Percent-encodes everything but the characters a URL never gives a meaning to.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Reads the `%XX` of a URL. What is not one stays as written.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = (bytes[index] == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .filter(|pair| pair.chars().all(|c| c.is_ascii_hexdigit()))
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        out.push(hex.unwrap_or(bytes[index]));
        index += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn parse(text: &str) -> ServerAddress {
        ServerAddress::parse(text).unwrap_or_else(|error| panic!("{text}: {error}"))
    }

    #[test]
    fn the_three_ways_to_write_an_address() {
        let url = parse("smb://nas.local/photos/2026");
        assert_eq!(url, parse(r"\\nas.local\photos\2026"));
        assert_eq!(url, parse("nas.local/photos/2026/"));
        assert_eq!(url.share.as_deref(), Some("photos"));
        assert_eq!(url.path, "2026");
        assert_eq!(parse("nas").share, None);
    }

    #[test]
    fn a_password_in_the_address_is_dropped() {
        let address = parse("smb://ana:secret@nas/photos");
        assert_eq!(address.user.as_deref(), Some("ana"));
        assert!(!format!("{address:?}{address}{}", address.url()).contains("secret"));
    }

    #[test]
    fn names_with_spaces_go_and_come_back() {
        let address = parse("smb://nas/My%20music/A%2FB");
        assert_eq!(address.share.as_deref(), Some("My music"));
        assert_eq!(parse("nas/My music").url(), "smb://nas/My%20music");
        assert_eq!(parse("nas/100%").share.as_deref(), Some("100%"));
        assert_eq!(
            parse("smb://nas/m%C3%BAsica").to_string(),
            "smb://nas/música"
        );
    }

    #[test]
    fn ports_and_ipv6() {
        assert_eq!(parse("smb://localhost:1445/a").port, Some(1445));
        assert_eq!(parse("smb://[fe80::1]/a").host, "[fe80::1]");
        assert_eq!(parse("smb://[fe80::1]:445/a").port, Some(445));
        assert_eq!(ServerAddress::parse("nas:x/a"), Err(AddressError::Port));
    }

    #[test]
    fn what_is_not_an_address() {
        assert_eq!(ServerAddress::parse(" "), Err(AddressError::Empty));
        assert_eq!(ServerAddress::parse("ftp://nas"), Err(AddressError::Scheme));
        assert_eq!(ServerAddress::parse("smb:///x y"), Err(AddressError::Host));
        assert_eq!(ServerAddress::parse("-o=x;y/a"), Err(AddressError::Host));
    }

    #[test]
    fn a_computer_over_ssh_has_no_shares() {
        let address = parse("sftp://ana@raspberry.local:2222/srv/My%20files");
        assert_eq!(address.scheme, Scheme::Sftp);
        assert_eq!(address.share, None);
        assert_eq!(address.path, "srv/My files");
        assert_eq!(address.port, Some(2222));
        assert_eq!(
            address.url(),
            "sftp://ana@raspberry.local:2222/srv/My%20files"
        );
        assert_eq!(address.mount().url(), "sftp://ana@raspberry.local:2222");
        assert_eq!(parse("ssh://nas"), parse("SFTP://nas"));
    }

    #[test]
    fn a_mount_folder_of_gvfs_gives_its_address() {
        let read = |name: &str| ServerAddress::from_gvfs(name).map(|address| address.url());
        assert_eq!(
            read("smb-share:server=nas.local,share=my%20photos,user=ana").as_deref(),
            Some("smb://ana@nas.local/my%20photos")
        );
        assert_eq!(
            read("sftp:host=nas,port=2222,user=ana").as_deref(),
            Some("sftp://ana@nas:2222")
        );
        assert_eq!(read("dav:host=nas"), None);
        assert_eq!(read("photos"), None);
    }

    #[test]
    fn servers_are_told_apart() {
        let same = |a: &str, b: &str| parse(a).same_server(&parse(b));
        assert!(same("smb://ana@NAS/photos", "smb://nas"));
        assert!(!same("smb://nas:4450", "smb://nas"));
        assert!(!same("sftp://nas", "smb://nas"));
        assert!(same("sftp://ana@nas/srv", "sftp://ana@nas"));
        assert!(!same("sftp://ana@nas", "sftp://eva@nas"));
    }

    #[test]
    fn windows_opens_the_unc_path() {
        assert_eq!(parse("smb://nas/photos/2026").unc(), r"\\nas\photos\2026");
        assert_eq!(
            parse("smb://nas/photos/2026").mount().url(),
            "smb://nas/photos"
        );
    }
}
