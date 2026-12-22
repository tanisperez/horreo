//! Hórreo's look, on top of telaio: the theme family built from the settings, the layout metrics
//! and the colors of the folders and files.

pub mod folder;
pub mod metrics;

pub use telaio_ui::{Palette, PaletteExt};

use gpui_kit::App;

use crate::state::settings::Settings;

/// Loads the theme family. Call once, before opening any window.
pub fn install(cx: &mut App, settings: &Settings) {
    telaio_ui::install(cx, &theme_family(settings));
}

/// Rebuilds the themes from `settings` and makes them the active ones, live.
pub fn apply_settings(cx: &mut App, settings: &Settings) {
    telaio_ui::apply(cx, &theme_family(settings));
}

fn theme_family(settings: &Settings) -> telaio_ui::ThemeFamily {
    telaio_ui::ThemeFamily::new("Hórreo")
        .color_theme(settings.color_theme)
        .square_corners(!settings.rounded_corners)
        .fonts(telaio_ui::Fonts {
            ui_family: settings.ui_font.clone().into(),
            ui_size: settings.ui_font_size,
            ..telaio_ui::Fonts::default()
        })
}
