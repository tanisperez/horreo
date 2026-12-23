//! The settings, persisted to `<OS config dir>/horreo/settings.toml` and applied live: every
//! change made in the Settings view writes the file at once.

use std::collections::BTreeMap;
use std::fs;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use horreo_core::{SmbAddress, SortKey, SortOrder, Sorting};
use rust_i18n::t;
use serde::Serialize;
use telaio_ui::ColorTheme;

use super::config::config_dir;
use super::locale::LanguageChoice;

pub use telaio_app::logging::LogLevel;

/// The settings file, relative to the config directory.
const SETTINGS_FILE: &str = "settings.toml";

/// Valid range of [`Settings::ui_font_size`], in points, and its step.
pub const UI_FONT_SIZE_RANGE: RangeInclusive<f32> = 11.0..=16.0;
pub const UI_FONT_SIZE_STEP: f32 = 1.0;
/// Valid range of [`Settings::icon_size`], in logical pixels.
pub const ICON_SIZE_RANGE: RangeInclusive<f32> = 40.0..=160.0;

/// The categories of the Settings modal, in the order of its left column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsCategory {
    #[default]
    Appearance,
    Views,
    Sidebar,
    Network,
    System,
    About,
}

impl SettingsCategory {
    pub const ALL: [SettingsCategory; 6] = [
        SettingsCategory::Appearance,
        SettingsCategory::Views,
        SettingsCategory::Sidebar,
        SettingsCategory::Network,
        SettingsCategory::System,
        SettingsCategory::About,
    ];

    /// The title in the left column and in the header.
    pub fn label(self) -> String {
        match self {
            SettingsCategory::Appearance => t!("settings.category.appearance"),
            SettingsCategory::Views => t!("settings.category.views"),
            SettingsCategory::Sidebar => t!("settings.category.sidebar"),
            SettingsCategory::Network => t!("settings.category.network"),
            SettingsCategory::System => t!("settings.category.system"),
            SettingsCategory::About => t!("settings.category.about"),
        }
        .into_owned()
    }
}

/// Which theme mode the app follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Follow the light or dark setting of the system.
    #[default]
    System,
    Light,
    Dark,
}

impl From<ThemeChoice> for telaio_ui::ThemeChoice {
    fn from(choice: ThemeChoice) -> Self {
        match choice {
            ThemeChoice::System => telaio_ui::ThemeChoice::System,
            ThemeChoice::Light => telaio_ui::ThemeChoice::Light,
            ThemeChoice::Dark => telaio_ui::ThemeChoice::Dark,
        }
    }
}

impl ThemeChoice {
    fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "system" => Some(ThemeChoice::System),
            "light" => Some(ThemeChoice::Light),
            "dark" => Some(ThemeChoice::Dark),
            _ => None,
        }
    }
}

/// How a folder is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    #[default]
    Icons,
    List,
    Columns,
    Gallery,
}

impl ViewMode {
    /// In the order of the title bar.
    pub const ALL: [ViewMode; 4] = [
        ViewMode::Icons,
        ViewMode::List,
        ViewMode::Columns,
        ViewMode::Gallery,
    ];

    fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "icons" => Some(ViewMode::Icons),
            "list" => Some(ViewMode::List),
            "columns" => Some(ViewMode::Columns),
            "gallery" => Some(ViewMode::Gallery),
            _ => None,
        }
    }

    pub fn label(self) -> String {
        match self {
            ViewMode::Icons => t!("view.icons"),
            ViewMode::List => t!("view.list"),
            ViewMode::Columns => t!("view.columns"),
            ViewMode::Gallery => t!("view.gallery"),
        }
        .into_owned()
    }
}

/// Writes a color theme as its key (`blue_moon`, `indigo`, `graphite`).
fn serialize_color_theme<S: serde::Serializer>(
    theme: &ColorTheme,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(theme.key())
}

/// Writes a sorting as `name`, or `-name` for the descending one.
fn serialize_sorting<S: serde::Serializer>(
    sorting: &Sorting,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let key = match sorting.key {
        SortKey::Name => "name",
        SortKey::Modified => "modified",
        SortKey::Size => "size",
        SortKey::Kind => "kind",
    };
    match sorting.order {
        SortOrder::Ascending => serializer.serialize_str(key),
        SortOrder::Descending => serializer.serialize_str(&format!("-{key}")),
    }
}

fn parse_sorting(text: &str) -> Option<Sorting> {
    let (name, order) = match text.strip_prefix('-') {
        Some(name) => (name, SortOrder::Descending),
        None => (text, SortOrder::Ascending),
    };
    let key = match name {
        "name" => SortKey::Name,
        "modified" => SortKey::Modified,
        "size" => SortKey::Size,
        "kind" => SortKey::Kind,
        _ => return None,
    };
    Some(Sorting { key, order })
}

/// User configurable settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    /// The UI language: the system's or a fixed one.
    pub language: LanguageChoice,
    pub theme: ThemeChoice,
    #[serde(serialize_with = "serialize_color_theme")]
    pub color_theme: ColorTheme,
    /// Linux: whether Hórreo rounds the corners of its window. Windows draws them.
    pub rounded_corners: bool,
    pub ui_font: String,
    /// In points, clamped to [`UI_FONT_SIZE_RANGE`].
    pub ui_font_size: f32,
    /// Whether folders have the color of the theme, or always the one of Blue Moon.
    pub themed_folders: bool,
    /// The view and the order of a new tab: the last ones chosen.
    pub view: ViewMode,
    #[serde(serialize_with = "serialize_sorting")]
    pub sort: Sorting,
    /// The side of the icons of the icon view, clamped to [`ICON_SIZE_RANGE`].
    pub icon_size: f32,
    pub show_hidden: bool,
    pub show_sidebar: bool,
    /// Whether deleting asks before moving to the trash. Deleting for good always asks.
    pub confirm_trash: bool,
    /// The terminal of "Open terminal here", as `horreo_desktop::terminals` names it. Empty for the
    /// one of the system.
    pub terminal: String,
    pub log_level: LogLevel,
    pub check_updates: bool,
    pub show_whats_new: bool,
    /// The folders the user added to the favorites.
    pub favorites: Vec<PathBuf>,
    /// The addresses of the servers of the side bar, without passwords.
    pub servers: Vec<String>,
    /// The names the user gave to some of them, by address.
    pub server_names: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        let fonts = telaio_ui::Fonts::default();
        Settings {
            language: LanguageChoice::default(),
            theme: ThemeChoice::default(),
            color_theme: ColorTheme::BlueMoon,
            rounded_corners: true,
            ui_font: fonts.ui_family.to_string(),
            ui_font_size: fonts.ui_size,
            themed_folders: true,
            view: ViewMode::default(),
            sort: Sorting::default(),
            icon_size: 68.0,
            show_hidden: false,
            show_sidebar: true,
            confirm_trash: false,
            terminal: String::new(),
            log_level: LogLevel::default(),
            check_updates: true,
            show_whats_new: true,
            favorites: Vec::new(),
            servers: Vec::new(),
            server_names: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// The name of a server: the one the user gave it, or its address.
    pub fn server_name(&self, address: &SmbAddress) -> String {
        self.server_names
            .iter()
            .find(|(server, _)| {
                SmbAddress::parse(server).is_ok_and(|named| {
                    named.host.eq_ignore_ascii_case(&address.host) && named.port == address.port
                })
            })
            .map_or_else(|| address.server(), |(_, name)| name.clone())
    }

    /// Gives a server of the side bar a name, only in Hórreo. An empty one, or its address, takes
    /// the name out.
    pub fn name_server(&mut self, server: &str, name: &str) {
        let name = name.trim();
        let address = SmbAddress::parse(server).map(|address| address.server());
        match name.is_empty() || address.is_ok_and(|address| address == name) {
            true => self.server_names.remove(server),
            false => self
                .server_names
                .insert(server.to_string(), name.to_string()),
        };
    }

    pub fn remove_server(&mut self, server: &str) {
        self.servers.retain(|kept| kept != server);
        self.server_names.remove(server);
    }
}

/// Loads the settings, the defaults for what is missing or wrong.
pub fn load_settings() -> Settings {
    config_dir().map_or_else(Settings::default, |base| read_settings(&base))
}

/// Writes the settings. Failures are logged: the change stays applied for this session.
pub fn save_settings(settings: &Settings) {
    if let Some(base) = config_dir() {
        write_settings(&base, settings);
    }
}

fn write_settings(base: &Path, settings: &Settings) {
    let result = toml::to_string_pretty(settings)
        .map_err(|error| error.to_string())
        .and_then(|text| {
            fs::create_dir_all(base).map_err(|error| error.to_string())?;
            fs::write(base.join(SETTINGS_FILE), text).map_err(|error| error.to_string())
        });
    if let Err(error) = result {
        log::warn!("could not save {SETTINGS_FILE}: {error}");
    }
}

/// The path of the settings file, `None` when the config directory is unknown.
pub fn settings_path() -> Option<PathBuf> {
    config_dir().map(|base| base.join(SETTINGS_FILE))
}

fn read_settings(base: &Path) -> Settings {
    fs::read_to_string(base.join(SETTINGS_FILE))
        .map_or_else(|_| Settings::default(), |content| parse_settings(&content))
}

/// Reads each field on its own: a wrong one falls back to its default instead of discarding the
/// whole file, and an unknown key is ignored.
fn parse_settings(content: &str) -> Settings {
    let mut settings = Settings::default();
    let Ok(table) = content.parse::<toml::Table>() else {
        log::warn!("{SETTINGS_FILE} is not valid TOML, using the defaults");
        return settings;
    };
    let text = |key: &str| table.get(key).and_then(toml::Value::as_str);
    let number = |key: &str, range: RangeInclusive<f32>| {
        let value = table.get(key)?;
        let value = value
            .as_float()
            .or_else(|| value.as_integer().map(|value| value as f64))? as f32;
        value
            .is_finite()
            .then(|| value.clamp(*range.start(), *range.end()))
    };
    let texts = |key: &str| {
        table.get(key).and_then(toml::Value::as_array).map(|list| {
            list.iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
    };
    fn set<T>(field: &mut T, value: Option<T>) {
        if let Some(value) = value {
            *field = value;
        }
    }
    let flag = |key: &str| table.get(key).and_then(toml::Value::as_bool);
    set(
        &mut settings.language,
        text("language").and_then(LanguageChoice::parse),
    );
    set(
        &mut settings.theme,
        text("theme").and_then(ThemeChoice::parse),
    );
    set(
        &mut settings.color_theme,
        text("color_theme").and_then(ColorTheme::parse),
    );
    set(&mut settings.rounded_corners, flag("rounded_corners"));
    set(
        &mut settings.ui_font,
        text("ui_font")
            .filter(|name| !name.trim().is_empty())
            .map(str::to_string),
    );
    set(
        &mut settings.ui_font_size,
        number("ui_font_size", UI_FONT_SIZE_RANGE),
    );
    set(&mut settings.themed_folders, flag("themed_folders"));
    set(&mut settings.view, text("view").and_then(ViewMode::parse));
    set(&mut settings.sort, text("sort").and_then(parse_sorting));
    set(
        &mut settings.icon_size,
        number("icon_size", ICON_SIZE_RANGE),
    );
    set(&mut settings.show_hidden, flag("show_hidden"));
    set(&mut settings.show_sidebar, flag("show_sidebar"));
    set(&mut settings.confirm_trash, flag("confirm_trash"));
    set(
        &mut settings.terminal,
        text("terminal").map(|id| id.trim().to_string()),
    );
    set(
        &mut settings.log_level,
        text("log_level").and_then(LogLevel::parse),
    );
    set(&mut settings.check_updates, flag("check_updates"));
    set(&mut settings.show_whats_new, flag("show_whats_new"));
    set(
        &mut settings.favorites,
        texts("favorites").map(|list| list.into_iter().map(PathBuf::from).collect()),
    );
    // As Hórreo writes them, so one typed by hand can be renamed and removed too.
    let written = |server: String| SmbAddress::parse(&server).map_or(server, |found| found.url());
    set(
        &mut settings.servers,
        texts("servers").map(|list| list.into_iter().map(written).collect()),
    );
    if let Some(names) = table.get("server_names").and_then(toml::Value::as_table) {
        for (server, name) in names {
            if let Some(name) = name.as_str() {
                settings.name_server(server, name);
            }
        }
    }
    settings
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn saved_settings_read_back_the_same() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_settings(dir.path()), Settings::default());
        let settings = Settings {
            language: LanguageChoice::parse("gl").unwrap(),
            theme: ThemeChoice::Dark,
            color_theme: ColorTheme::Graphite,
            rounded_corners: false,
            ui_font: "Inter".into(),
            ui_font_size: 15.0,
            themed_folders: false,
            view: ViewMode::Columns,
            sort: Sorting {
                key: SortKey::Modified,
                order: SortOrder::Descending,
            },
            icon_size: 96.0,
            show_hidden: true,
            show_sidebar: false,
            confirm_trash: true,
            terminal: "codes.tanis.tterm.desktop".into(),
            log_level: LogLevel::Debug,
            check_updates: false,
            show_whats_new: false,
            favorites: vec!["/home/ana/dev".into()],
            servers: vec!["smb://nas/photos".into()],
            server_names: [("smb://nas/photos".into(), "Home NAS".into())].into(),
        };
        write_settings(dir.path(), &settings);
        assert_eq!(read_settings(dir.path()), settings);
    }

    #[test]
    fn a_server_shows_the_name_it_was_given() {
        let mut settings = Settings {
            servers: vec!["smb://192.168.1.20".into()],
            ..Settings::default()
        };
        let share = SmbAddress::parse("smb://ana@192.168.1.20/photos").unwrap();
        assert_eq!(settings.server_name(&share), "192.168.1.20");
        settings.name_server("smb://192.168.1.20", " Home NAS ");
        assert_eq!(settings.server_name(&share), "Home NAS");
        let other = SmbAddress::parse("smb://192.168.1.20:4450").unwrap();
        assert_eq!(settings.server_name(&other), "192.168.1.20:4450");
        settings.name_server("smb://192.168.1.20", "");
        assert_eq!(settings.server_name(&share), "192.168.1.20");
    }

    #[test]
    fn a_server_typed_in_the_file_is_read_as_the_others() {
        let settings = parse_settings("servers = [\"nas\", \"smb://nas:4450\"]");
        assert_eq!(settings.servers, ["smb://nas", "smb://nas:4450"]);
    }

    #[test]
    fn a_server_that_goes_takes_its_name() {
        let mut settings = Settings {
            servers: vec!["smb://nas".into()],
            ..Settings::default()
        };
        settings.name_server("smb://nas", "Home NAS");
        settings.remove_server("smb://nas");
        assert!(settings.servers.is_empty() && settings.server_names.is_empty());
    }

    #[test]
    fn blue_moon_is_the_default() {
        assert_eq!(Settings::default().color_theme.key(), "blue_moon");
    }

    #[test]
    fn a_wrong_field_does_not_discard_the_others() {
        let settings = parse_settings(
            "view = \"list\"\nsort = \"weight\"\nicon_size = 9000\nshow_hidden = \"yes\"\nnew = 1\n",
        );
        assert_eq!(settings.view, ViewMode::List);
        assert_eq!(settings.sort, Sorting::default());
        assert_eq!(settings.icon_size, *ICON_SIZE_RANGE.end());
        assert!(!settings.show_hidden);
        assert_eq!(parse_settings("not toml at all"), Settings::default());
    }
}
