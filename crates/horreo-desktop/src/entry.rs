//! The desktop entries of Linux: the installed applications, their names and how they start.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

/// An installed application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DesktopEntry {
    /// `org.kde.konsole.desktop`.
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    /// Not hidden from the menus.
    pub shown: bool,
    pub terminal_emulator: bool,
    /// The program and its arguments, without the fields for the files.
    pub command: Vec<String>,
}

pub(crate) fn data_folders() -> Vec<PathBuf> {
    let system = std::env::var_os("XDG_DATA_DIRS").unwrap_or_default();
    dirs::data_dir()
        .into_iter()
        .chain(std::env::split_paths(&system))
        .chain(["/usr/local/share".into(), "/usr/share".into()])
        .filter(|path| path.is_absolute())
        .collect()
}

/// The application with this id, `None` when it is not installed.
pub(crate) fn find(id: &str, languages: &[String]) -> Option<DesktopEntry> {
    let path = data_folders()
        .into_iter()
        .map(|folder| folder.join("applications").join(id))
        .find(|path| path.exists())?;
    parse(id, path.clone(), &fs::read_to_string(path).ok()?, languages)
}

/// Every installed application, by name. The entry of the user hides the one of the system.
pub(crate) fn installed(languages: &[String]) -> Vec<DesktopEntry> {
    let mut seen = HashSet::new();
    let mut entries: Vec<DesktopEntry> = data_folders()
        .into_iter()
        .filter_map(|folder| fs::read_dir(folder.join("applications")).ok())
        .flatten()
        .flatten()
        .filter_map(|file| {
            let id = file.file_name().into_string().ok()?;
            if !id.ends_with(".desktop") || !seen.insert(id.clone()) {
                return None;
            }
            let text = fs::read_to_string(file.path()).ok()?;
            parse(&id, file.path(), &text, languages)
        })
        .collect();
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    entries
}

/// Reads an entry, with its name in the first of `languages` (`gl-ES`, `es`) it has. `None` for
/// one that is hidden by being uninstalled.
fn parse(id: &str, path: PathBuf, text: &str, languages: &[String]) -> Option<DesktopEntry> {
    let main: Vec<(&str, &str)> = text
        .lines()
        .skip_while(|line| line.trim() != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
        .collect();
    let value = |key: &str| {
        main.iter()
            .find(|(found, _)| *found == key)
            .map(|(_, value)| *value)
    };
    if value("Hidden") == Some("true") {
        return None;
    }
    let name = languages
        .iter()
        .filter_map(|language| language.split(['-', '_']).next())
        .find_map(|language| value(&format!("Name[{language}]")))
        .or_else(|| value("Name"))?;
    Some(DesktopEntry {
        id: id.to_string(),
        path,
        name: name.to_string(),
        shown: value("NoDisplay") != Some("true"),
        terminal_emulator: value("Categories")
            .is_some_and(|list| list.split(';').any(|name| name == "TerminalEmulator")),
        command: command(value("Exec").unwrap_or_default()),
    })
}

/// The words of `Exec`. The fields (`%F`, `%u`) are for what the caller passes, which is nothing.
fn command(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    let mut letters = exec.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '"' => (quoted, started) = (!quoted, true),
            '\\' if quoted => word.extend(letters.next()),
            ' ' | '\t' if !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            '%' if !quoted => {
                // `%%` is the only one that stands for a letter.
                if letters.next() == Some('%') {
                    word.push('%');
                    started = true;
                }
            }
            letter => {
                word.push(letter);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn read(text: &str, language: &str) -> Option<DesktopEntry> {
        parse("x.desktop", PathBuf::new(), text, &[language.to_string()])
    }

    #[test]
    fn the_name_is_the_one_of_the_language() {
        let entry = "[Desktop Entry]\nName=Files\nName[es]=Archivos\n\
                     [Desktop Action new]\nName=New window\n";
        let name = |language: &str| read(entry, language).map(|entry| entry.name);
        assert_eq!(name("es-ES").as_deref(), Some("Archivos"));
        assert_eq!(name("gl").as_deref(), Some("Files"));
        assert_eq!(read("[Desktop Entry]\nName=x\nHidden=true", "en"), None);
    }

    #[test]
    fn a_terminal_says_it_is_one() {
        let entry = |categories: &str| {
            read(
                &format!("[Desktop Entry]\nName=x\nCategories={categories}"),
                "en",
            )
            .is_some_and(|entry| entry.terminal_emulator)
        };
        assert!(entry("System;TerminalEmulator;"));
        assert!(!entry("System;Settings;"));
    }

    #[test]
    fn the_command_has_no_fields_and_keeps_what_is_quoted() {
        assert_eq!(command("tterm %F"), ["tterm"]);
        assert_eq!(
            command("wezterm start --cwd ."),
            ["wezterm", "start", "--cwd", "."]
        );
        assert_eq!(
            command(r#""/opt/My term/bin" --title "a \"b\"" "" 5%%"#),
            ["/opt/My term/bin", "--title", "a \"b\"", "", "5%"]
        );
    }
}
