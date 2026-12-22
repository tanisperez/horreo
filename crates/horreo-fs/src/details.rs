//! What the preview and the properties say about one item, beyond its listing.

use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::time::SystemTime;

use crate::transfer::{Control, measure};

/// The longest start of a text that is shown.
const TEXT_LIMIT: u64 = 64 * 1024;

/// The details of an item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Details {
    /// `None` on the disks that do not record it.
    pub created: Option<SystemTime>,
    /// Whether it can be written to, as far as its permissions say.
    pub writable: bool,
    /// `rwxr-xr-x`, on Linux.
    pub mode: Option<String>,
}

pub fn read(path: &Path) -> io::Result<Details> {
    let metadata = fs::metadata(path)?;
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt as _;
        Some(mode_text(metadata.permissions().mode()))
    };
    #[cfg(not(unix))]
    let mode = None;
    Ok(Details {
        created: metadata.created().ok(),
        writable: !metadata.permissions().readonly(),
        mode,
    })
}

/// The nine permission bits as `ls` writes them.
#[cfg_attr(not(unix), allow(dead_code))]
fn mode_text(mode: u32) -> String {
    (0..9)
        .map(|bit| match mode & (0o400 >> bit) {
            0 => '-',
            _ => ['r', 'w', 'x'][bit % 3],
        })
        .collect()
}

/// The bytes and the files under a folder. `control` cancels it.
pub fn total(path: &Path, control: &Control) -> (u64, u64) {
    measure(path, control)
}

/// The start of a text file, `None` when it is not text.
pub fn text_start(path: &Path) -> io::Result<Option<String>> {
    // Opening a pipe would wait for someone to write in it.
    if !fs::metadata(path)?.is_file() {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(TEXT_LIMIT)
        .read_to_end(&mut bytes)?;
    if bytes.contains(&0) {
        return Ok(None);
    }
    Ok(match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        // The limit may cut a letter in two.
        Err(error) if error.as_bytes().len() - error.utf8_error().valid_up_to() < 4 => {
            let end = error.utf8_error().valid_up_to();
            Some(String::from_utf8_lossy(&error.as_bytes()[..end]).into_owned())
        }
        Err(_) => None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_mode_reads_as_in_a_terminal() {
        assert_eq!(mode_text(0o100_755), "rwxr-xr-x");
        assert_eq!(mode_text(0o640), "rw-r-----");
    }

    #[test]
    fn only_text_has_a_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        fs::write(&file, "ñandú").unwrap();
        assert_eq!(text_start(&file).unwrap().as_deref(), Some("ñandú"));
        fs::write(&file, [1, 0, 2]).unwrap();
        assert_eq!(text_start(&file).unwrap(), None);
        // The limit falls in the middle of a two byte letter.
        let long = format!("a{}", "ñ".repeat(TEXT_LIMIT as usize));
        fs::write(&file, long).unwrap();
        let start = text_start(&file).unwrap().unwrap();
        assert_eq!(start.len() as u64, TEXT_LIMIT - 1);
        assert_eq!(text_start(dir.path()).unwrap(), None);
    }
}
