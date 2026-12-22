//! One item of a folder and what kind of file it is.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Whether an entry can be entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A folder, or a link to one.
    Folder,
    /// Anything else.
    File,
}

/// One item of a folder, as listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The name shown, which may have lost characters that are not valid Unicode. Operations use
    /// [`Entry::path`], never this.
    pub name: String,
    pub path: PathBuf,
    pub kind: EntryKind,
    /// The size in bytes, `None` for a folder.
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    /// A dot file on Linux, or the hidden attribute on Windows.
    pub hidden: bool,
    /// A symbolic link; `kind` is the one of what it points to.
    pub symlink: bool,
}

impl Entry {
    /// Whether the entry can be entered.
    pub fn is_folder(&self) -> bool {
        self.kind == EntryKind::Folder
    }

    /// The extension in lowercase, empty for a folder or a name without one.
    pub fn extension(&self) -> String {
        match self.kind {
            EntryKind::Folder => String::new(),
            EntryKind::File => extension(&self.path),
        }
    }

    /// The kind of file, which picks its icon and its type column.
    pub fn file_kind(&self) -> FileKind {
        match self.kind {
            EntryKind::Folder => FileKind::Folder,
            EntryKind::File => FileKind::from_extension(&extension(&self.path)),
        }
    }
}

/// The extension of `path` in lowercase. A dot file (`.bashrc`) has none.
pub fn extension(path: &Path) -> String {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// The families of files Hórreo tells apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FileKind {
    Folder,
    Image,
    Video,
    Audio,
    Pdf,
    Document,
    Spreadsheet,
    Presentation,
    Archive,
    DiskImage,
    Code,
    Text,
    Program,
    Other,
}

impl FileKind {
    /// The kind of a lowercase extension.
    pub fn from_extension(extension: &str) -> Self {
        match extension {
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg" | "ico"
            | "heic" | "avif" | "raw" | "psd" | "xcf" => FileKind::Image,
            "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "m4v" | "mpg" | "mpeg" => {
                FileKind::Video
            }
            "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" | "wma" | "mid" => {
                FileKind::Audio
            }
            "pdf" => FileKind::Pdf,
            "odt" | "doc" | "docx" | "rtf" | "epub" => FileKind::Document,
            "ods" | "xls" | "xlsx" | "csv" | "tsv" => FileKind::Spreadsheet,
            "odp" | "ppt" | "pptx" => FileKind::Presentation,
            "zip" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "7z" | "rar" | "tar" | "deb" | "rpm"
            | "jar" | "cab" => FileKind::Archive,
            "iso" | "img" | "dmg" | "vhd" | "vhdx" | "qcow2" | "vmdk" => FileKind::DiskImage,
            "rs" | "toml" | "js" | "ts" | "tsx" | "jsx" | "py" | "java" | "kt" | "c" | "h"
            | "cpp" | "hpp" | "cs" | "go" | "rb" | "php" | "sh" | "bash" | "zsh" | "ps1"
            | "bat" | "cmd" | "html" | "css" | "scss" | "json" | "yaml" | "yml" | "xml" | "sql"
            | "lua" | "swift" => FileKind::Code,
            "txt" | "md" | "log" | "ini" | "conf" | "cfg" => FileKind::Text,
            "exe" | "msi" | "appimage" | "desktop" | "lnk" => FileKind::Program,
            _ => FileKind::Other,
        }
    }

    /// Whether gpui can draw a file with this lowercase extension as a picture.
    pub fn has_thumbnail(extension: &str) -> bool {
        matches!(
            extension,
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "ico" | "tif" | "tiff"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dot_file_has_no_extension() {
        assert_eq!(extension(Path::new("/home/me/.bashrc")), "");
        assert_eq!(extension(Path::new("/a/Photo.JPG")), "jpg");
        assert_eq!(extension(Path::new("/a/backup.tar.gz")), "gz");
    }

    #[test]
    fn a_folder_with_a_dot_is_still_a_folder() {
        let entry = Entry {
            name: "site.png".into(),
            path: "/a/site.png".into(),
            kind: EntryKind::Folder,
            size: None,
            modified: None,
            hidden: false,
            symlink: false,
        };
        assert_eq!(entry.file_kind(), FileKind::Folder);
        assert_eq!(entry.extension(), "");
    }

    #[test]
    fn every_picture_with_a_thumbnail_is_an_image() {
        for extension in ["jpg", "png", "svg", "webp"] {
            assert!(FileKind::has_thumbnail(extension));
            assert_eq!(FileKind::from_extension(extension), FileKind::Image);
        }
        assert!(!FileKind::has_thumbnail("psd"));
    }
}
