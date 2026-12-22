//! The colors of the folders, which follow the color theme, and of the files, the same in all of
//! them.

use horreo_core::FileKind;
use telaio_ui::ColorTheme;

/// The three tones of a folder, as CSS colors for its drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FolderColors {
    /// The tab and the back.
    pub back: &'static str,
    pub front: &'static str,
    /// The symbol of a known folder (Documents, Music).
    pub glyph: u32,
}

/// The colors of the folders of a theme.
pub fn folder_colors(theme: ColorTheme, dark: bool) -> FolderColors {
    let (back, front, glyph) = match (theme, dark) {
        (ColorTheme::Indigo, false) => ("#676ed6", "#969cee", 0x4249b0),
        (ColorTheme::Indigo, true) => ("#484fae", "#7780e0", 0x333a8c),
        (ColorTheme::Graphite, false) => ("#8a8a8a", "#b3b3b3", 0x666666),
        (ColorTheme::Graphite, true) => ("#5c5c5c", "#8b8b8b", 0x454545),
        (_, false) => ("#3b83c4", "#69a9e0", 0x1d5c96),
        (_, true) => ("#23669f", "#4593d3", 0x154a78),
    };
    FolderColors { back, front, glyph }
}

/// The color of the extension written on a document, always over its white page.
pub fn label_color(kind: FileKind) -> u32 {
    match kind {
        FileKind::Pdf => 0xb3261e,
        FileKind::Document => 0x1c5fa8,
        FileKind::Spreadsheet => 0x1d7a4f,
        FileKind::Presentation => 0xa14a00,
        FileKind::Archive => 0x7a5b00,
        FileKind::Code => 0x5a4dc4,
        FileKind::Image | FileKind::Audio => 0xa3326f,
        FileKind::Video => 0x0a6f86,
        FileKind::Folder
        | FileKind::DiskImage
        | FileKind::Text
        | FileKind::Program
        | FileKind::Other => 0x5c606e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The relative luminance of WCAG.
    fn luminance(color: u32) -> f64 {
        let channel = |shift: u32| {
            let value = f64::from((color >> shift) & 0xff) / 255.0;
            match value <= 0.04045 {
                true => value / 12.92,
                false => ((value + 0.055) / 1.055).powf(2.4),
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    #[test]
    fn every_label_reads_on_the_page() {
        let page = luminance(0xf6f7f9);
        for kind in [
            FileKind::Pdf,
            FileKind::Document,
            FileKind::Spreadsheet,
            FileKind::Presentation,
            FileKind::Archive,
            FileKind::Code,
            FileKind::Image,
            FileKind::Video,
            FileKind::Text,
        ] {
            let contrast = (page + 0.05) / (luminance(label_color(kind)) + 0.05);
            assert!(contrast >= 4.5, "{kind:?}: {contrast:.2}");
        }
    }
}
