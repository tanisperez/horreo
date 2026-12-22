//! The address of a shared folder as people write it: `smb://nas.local/photos`,
//! `\\nas\photos` or just `nas.local`.

use std::fmt;

/// Why a text is not the address of a shared folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("the address is empty")]
    Empty,
    #[error("only smb:// addresses are supported")]
    Scheme,
    #[error("the server name is not valid")]
    Host,
    #[error("the port is not valid")]
    Port,
}

/// A server, and the share and folder inside it when the address has them. It never holds a
/// password: one written in the address (`smb://me:secret@nas`) is dropped.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SmbAddress {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
    pub share: Option<String>,
    /// The folder inside the share, with `/` and without one at either end. Empty for its top.
    pub path: String,
}

impl SmbAddress {
    /// Reads an address in any of the forms above.
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        let (rest, encoded) = match text.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("smb") => (rest.to_string(), true),
            Some(_) => return Err(AddressError::Scheme),
            None => (text.replace('\\', "/"), false),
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
        Ok(SmbAddress {
            user: user.map(read).filter(|user| !user.is_empty()),
            host: host.to_string(),
            port,
            share: parts.next(),
            path: parts.collect::<Vec<_>>().join("/"),
        })
    }

    /// The same address without the folder inside the share: what is mounted.
    pub fn mount(&self) -> SmbAddress {
        SmbAddress {
            path: String::new(),
            ..self.clone()
        }
    }

    /// `smb://user@nas.local/photos/2026`, with what a URL does not allow escaped.
    pub fn url(&self) -> String {
        let mut url = String::from("smb://");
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

impl fmt::Display for SmbAddress {
    /// As shown to people: nothing escaped and without the user.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "smb://{}", self.server())?;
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

    fn parse(text: &str) -> SmbAddress {
        SmbAddress::parse(text).unwrap_or_else(|error| panic!("{text}: {error}"))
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
        assert_eq!(SmbAddress::parse("nas:x/a"), Err(AddressError::Port));
    }

    #[test]
    fn what_is_not_an_address() {
        assert_eq!(SmbAddress::parse(" "), Err(AddressError::Empty));
        assert_eq!(SmbAddress::parse("ftp://nas"), Err(AddressError::Scheme));
        assert_eq!(SmbAddress::parse("smb:///x y"), Err(AddressError::Host));
        assert_eq!(SmbAddress::parse("-o=x;y/a"), Err(AddressError::Host));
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
