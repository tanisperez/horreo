//! The shortcut that opens the file manager: Win+E on Windows and Meta+E on KDE.

use crate::{DesktopError, State};

/// Whether the shortcut opens Hórreo.
pub fn state() -> State {
    system::state()
}

/// Makes the shortcut open Hórreo, or gives it back to the file manager of the system.
pub fn set(on: bool) -> Result<(), DesktopError> {
    let result = system::set(on);
    match &result {
        Ok(()) => log::info!(
            "the file manager shortcut is now {}",
            if on { "on" } else { "off" }
        ),
        Err(error) => log::warn!("the file manager shortcut did not change: {error}"),
    }
    result
}

/// KDE keeps its global shortcuts in a service. It is asked over D-Bus, never through its file:
/// the service rewrites the file and would undo the change. It applies at once and saves it.
#[cfg(target_os = "linux")]
mod system {
    use std::time::Duration;

    use zbus::blocking::{Connection, Proxy};

    use super::*;
    use crate::{DESKTOP_FILE, installed_entry};

    /// Meta+E as Qt writes it: `Qt::MetaModifier | Qt::Key_E`.
    const META_E: i32 = 0x1000_0000 | 0x45;
    const DOLPHIN: &str = "org.kde.dolphin.desktop";
    /// The action of a desktop entry that opens the application.
    const LAUNCH: &str = "_launch";
    /// `KGlobalAccel::NoAutoloading`: take these keys, not the saved ones.
    const NO_AUTOLOADING: u32 = 0x4;
    /// `KGlobalAccel::MatchType::Equal`.
    const EQUAL: i32 = 0;

    /// How long the service may take to see a new application.
    const ATTEMPTS: u32 = 10;
    const PAUSE: Duration = Duration::from_millis(300);

    /// A Qt key sequence: up to four keys, one after another.
    type Keys = (Vec<i32>,);
    /// `KGlobalShortcutInfo`: action, its name, component, its name, context, its name, the keys
    /// and the default keys.
    type Shortcut = (
        String,
        String,
        String,
        String,
        String,
        String,
        Vec<i32>,
        Vec<i32>,
    );

    pub fn state() -> State {
        if !is_kde() {
            return State::Unsupported;
        }
        match owners() {
            Ok(owners) if owners.iter().any(|owner| owner.2 == DESKTOP_FILE) => State::On,
            Ok(_) => State::Off,
            Err(error) => {
                log::debug!("the shortcuts of KDE could not be read: {error}");
                State::Unsupported
            }
        }
    }

    fn is_kde() -> bool {
        std::env::var("XDG_CURRENT_DESKTOP")
            .is_ok_and(|desktop| desktop.split(':').any(|name| name == "KDE"))
    }

    pub fn set(on: bool) -> Result<(), DesktopError> {
        let service = service()?;
        if on {
            if installed_entry().is_none() {
                return Err(DesktopError::NotInstalled);
            }
            // The service ignores, without an error, an application it does not know: right after
            // an install it is not in the catalogue of KDE yet.
            crate::refresh_catalogue();
            // Only one application can have the keys: whoever has them lets go first.
            let mut previous = owners()?;
            previous.retain(|owner| owner.2 != DESKTOP_FILE);
            for owner in &previous {
                set_keys(&service, &names(owner), &[])?;
            }
            let horreo = [DESKTOP_FILE, LAUNCH, "Hórreo", "Hórreo"];
            for attempt in 0..ATTEMPTS {
                if attempt > 0 {
                    std::thread::sleep(PAUSE);
                }
                service.call::<_, _, ()>("doRegister", &(horreo.as_slice(),))?;
                set_keys(&service, &horreo, &[META_E])?;
                if state_of(&owners()?) == State::On {
                    return Ok(());
                }
            }
            // Never leave the keys without an owner.
            for owner in &previous {
                set_keys(&service, &names(owner), &[META_E])?;
            }
            Err(DesktopError::Ignored)
        } else {
            if state_of(&owners()?) != State::On {
                return Ok(());
            }
            set_keys(&service, &[DESKTOP_FILE, LAUNCH, "Hórreo", "Hórreo"], &[])?;
            let dolphin = [DOLPHIN, LAUNCH, "Dolphin", "Dolphin"];
            service.call::<_, _, ()>("doRegister", &(dolphin.as_slice(),))?;
            set_keys(&service, &dolphin, &[META_E])
        }
    }

    /// The names of a shortcut as the other calls want them.
    fn names(shortcut: &Shortcut) -> [&str; 4] {
        [&shortcut.2, &shortcut.0, &shortcut.3, &shortcut.1]
    }

    fn state_of(owners: &[Shortcut]) -> State {
        match owners.iter().any(|owner| owner.2 == DESKTOP_FILE) {
            true => State::On,
            false => State::Off,
        }
    }

    fn service() -> zbus::Result<Proxy<'static>> {
        Proxy::new(
            &Connection::session()?,
            "org.kde.kglobalaccel",
            "/kglobalaccel",
            "org.kde.KGlobalAccel",
        )
    }

    /// Who has Meta+E now.
    fn owners() -> zbus::Result<Vec<Shortcut>> {
        service()?.call("globalShortcutsByKey", &(sequence(&[META_E]), (EQUAL,)))
    }

    /// `action` is component, action and the names of both.
    fn set_keys(service: &Proxy<'_>, action: &[&str], keys: &[i32]) -> Result<(), DesktopError> {
        let keys: Vec<Keys> = keys.iter().map(|key| sequence(&[*key])).collect();
        service.call::<_, _, Vec<Keys>>("setShortcutKeys", &(action, &keys, NO_AUTOLOADING))?;
        // Tells the running application too, when it has the component active.
        service.call::<_, _, ()>("setForeignShortcutKeys", &(action, &keys))?;
        Ok(())
    }

    fn sequence(keys: &[i32]) -> Keys {
        let mut all = keys.to_vec();
        all.resize(4, 0);
        (all,)
    }
}

/// Explorer opens a new window through a class of the registry. A command for it in the user's
/// own classes wins over the system's, for Win+E and for the Explorer button of the task bar.
#[cfg(windows)]
mod system {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

    use super::*;

    /// The class of "This PC, new window". The Windows installer writes the same key.
    const CLASS: &str = r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
    const COMMAND: &str = r"shell\opennewwindow\command";

    pub fn state() -> State {
        let command: Option<String> = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(format!("{CLASS}\\{COMMAND}"), KEY_READ)
            .and_then(|key| key.get_value(""))
            .ok();
        match command.is_some_and(|command| command.to_lowercase().contains("horreo.exe")) {
            true => State::On,
            false => State::Off,
        }
    }

    pub fn set(on: bool) -> Result<(), DesktopError> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        if on {
            let (key, _) = user.create_subkey(format!("{CLASS}\\{COMMAND}"))?;
            key.set_value("", &format!("\"{}\"", std::env::current_exe()?.display()))?;
            // Empty: otherwise the system's own handler goes before the command.
            key.set_value("DelegateExecute", &"")?;
        } else if state() == State::On {
            user.delete_subkey_all(CLASS)?;
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod system {
    use super::*;

    pub fn state() -> State {
        State::Unsupported
    }

    pub fn set(_on: bool) -> Result<(), DesktopError> {
        Err(DesktopError::Unsupported)
    }
}
