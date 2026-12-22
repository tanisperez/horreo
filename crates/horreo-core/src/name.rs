//! File names: which ones can be written, and the free one next to a name already taken.

/// Why a name cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("the name is empty")]
    Empty,
    #[error("the name has a character that is not allowed")]
    Character,
    #[error("the name is reserved")]
    Reserved,
}

/// Checks a name typed by the user. `windows` adds the rules of Windows, which also hold for a
/// network folder served by one.
pub fn check(name: &str, windows: bool) -> Result<(), NameError> {
    if name.trim().is_empty() {
        return Err(NameError::Empty);
    }
    if name == "." || name == ".." {
        return Err(NameError::Reserved);
    }
    if name.contains(['/', '\0']) {
        return Err(NameError::Character);
    }
    if windows {
        let forbidden = |c: char| c.is_control() || "<>:\"\\|?*".contains(c);
        if name.contains(forbidden) || name.ends_with(['.', ' ']) {
            return Err(NameError::Character);
        }
        let stem = name.split('.').next().unwrap_or_default().to_uppercase();
        let port = |prefix: &str| {
            stem.strip_prefix(prefix)
                .is_some_and(|rest| rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()))
        };
        if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || port("COM") || port("LPT") {
            return Err(NameError::Reserved);
        }
    }
    Ok(())
}

/// Splits a file name in its stem and its extension with the dot. The double extension of a
/// compressed tar stays whole, and a dot file has none.
pub fn split(name: &str) -> (&str, &str) {
    let Some(dot) = name.rfind('.').filter(|dot| *dot > 0) else {
        return (name, "");
    };
    let dot = match name[..dot].rfind('.') {
        Some(inner) if inner > 0 && name[inner..dot].eq_ignore_ascii_case(".tar") => inner,
        _ => dot,
    };
    name.split_at(dot)
}

/// The first of `name`, `name (2)`, `name (3)`... that `taken` does not have. The number goes
/// before the extension of a file, and a copy of `a (2).txt` is `a (3).txt`.
pub fn free(name: &str, folder: bool, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    let (stem, extension) = if folder { (name, "") } else { split(name) };
    let (base, first) = numbered(stem);
    // A folder has fewer items than `u64`, so a number is always free.
    (first..)
        .map(|number| format!("{base} ({number}){extension}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| name.to_string())
}

/// `photo (2)` is `photo`, next number 3. A plain name starts at 2.
fn numbered(stem: &str) -> (&str, u64) {
    stem.strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .filter(|(base, _)| !base.is_empty())
        .and_then(|(base, number)| Some((base, number.parse::<u32>().ok()?)))
        .map_or((stem, 2), |(base, number)| (base, u64::from(number) + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_goes_before_the_extension() {
        let taken = ["a.txt", "a (2).txt", "x.tar.gz", "Docs.old", ".bashrc"];
        let taken = |name: &str| taken.contains(&name);
        assert_eq!(free("new.txt", false, taken), "new.txt");
        assert_eq!(free("a.txt", false, taken), "a (3).txt");
        assert_eq!(free("a (2).txt", false, taken), "a (3).txt");
        assert_eq!(free("x.tar.gz", false, taken), "x (2).tar.gz");
        assert_eq!(free("Docs.old", true, taken), "Docs.old (2)");
        assert_eq!(free(".bashrc", false, taken), ".bashrc (2)");
    }

    #[test]
    fn a_name_that_is_only_a_number_in_brackets_is_a_name() {
        assert_eq!(free(" (2)", true, |name| name == " (2)"), " (2) (2)");
    }

    #[test]
    fn names_no_system_accepts() {
        assert_eq!(check("  ", false), Err(NameError::Empty));
        assert_eq!(check("..", false), Err(NameError::Reserved));
        assert_eq!(check("a/b", false), Err(NameError::Character));
        assert_eq!(check("what?.txt", false), Ok(()));
    }

    #[test]
    fn names_only_windows_rejects() {
        for name in ["what?.txt", "a\\b", "end.", "end ", "a:b"] {
            assert_eq!(check(name, true), Err(NameError::Character), "{name}");
        }
        for name in ["con", "NUL.txt", "com1", "LPT9.log"] {
            assert_eq!(check(name, true), Err(NameError::Reserved), "{name}");
        }
        assert_eq!(check("common.txt", true), Ok(()));
        assert_eq!(check("com10", true), Ok(()));
    }
}
