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

/// The option of the command line that runs [`listen`].
pub const LISTENER: &str = "--shortcut-listener";

/// Whether the last change needs the user to sign out and in again. Only on Windows.
pub fn waits_for_sign_in() -> bool {
    system::waits_for_sign_in()
}

/// Opens Hórreo each time Win+E is pressed, until [`stop_listener`]. Only on Windows, in a process
/// of its own.
pub fn listen() -> Result<(), DesktopError> {
    system::listen()
}

/// Starts the process that listens when it should run and does not: a policy of the company may
/// keep Windows from starting it with the session, and it may have been ended. Only on Windows.
pub fn ensure_listener() {
    system::ensure_listener();
}

/// Ends the process that listens, so the installer can replace the program.
pub fn stop_listener() {
    system::stop_listener();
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
    /// `KGlobalAccel::SetPresent`: listen to these keys now. Without it the service only saves
    /// them, and they do nothing until the next session.
    const SET_PRESENT: u32 = 0x2;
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

    pub fn waits_for_sign_in() -> bool {
        false
    }

    pub fn listen() -> Result<(), DesktopError> {
        Err(DesktopError::Unsupported)
    }

    pub fn ensure_listener() {}

    pub fn stop_listener() {}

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
        let flags = SET_PRESENT | NO_AUTOLOADING;
        service.call::<_, _, Vec<Keys>>("setShortcutKeys", &(action, &keys, flags))?;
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

/// Explorer has Win+E and since the 2026 updates of Windows 11 no setting of the registry gives it
/// to another program. So Explorer is told to leave the key alone (`DisabledHotkeys`), which it
/// reads when the user signs in, and a process of Hórreo without a window, started with the
/// session, takes it: [`listen`].
#[cfg(windows)]
mod system {
    use std::fs::{self, File, TryLockError};
    use std::os::windows::process::CommandExt as _;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
    use winsafe::prelude::*;
    use winsafe::{self as w, co};

    use super::*;

    /// The programs that start with the session.
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// What the user turned off among them in the Task Manager or in the settings of Windows.
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    /// Our value in both. The Windows installer reads it.
    const RUN_VALUE: &str = "HorreoShortcut";
    const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    /// The letters Explorer does not take with the Windows key.
    const DISABLED: &str = "DisabledHotkeys";

    const HOTKEY_ID: i32 = 1;
    /// `winbase.h`: without a console, so the process does not start itself again to lose it.
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    /// How long the listener may take to start or to end.
    const ATTEMPTS: u32 = 20;
    const PAUSE: Duration = Duration::from_millis(100);

    pub fn state() -> State {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let command: Option<String> = user
            .open_subkey_with_flags(RUN, KEY_READ)
            .and_then(|key| key.get_value(RUN_VALUE))
            .ok();
        // An odd first byte means turned off.
        let turned_off = user
            .open_subkey_with_flags(APPROVED, KEY_READ)
            .and_then(|key| key.get_raw_value(RUN_VALUE))
            .is_ok_and(|value| value.bytes.first().is_some_and(|byte| byte % 2 == 1));
        match command.is_some() && !turned_off {
            true => State::On,
            false => State::Off,
        }
    }

    pub fn set(on: bool) -> Result<(), DesktopError> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let (run, _) = user.create_subkey(RUN)?;
        let (explorer, _) = user.create_subkey(EXPLORER)?;
        let disabled: String = explorer.get_value(DISABLED).unwrap_or_default();
        if on {
            let exe = std::env::current_exe()?;
            run.set_value(RUN_VALUE, &format!("\"{}\" {LISTENER}", exe.display()))?;
            if let Ok(approved) = user.open_subkey_with_flags(APPROVED, KEY_SET_VALUE) {
                let _ = approved.delete_value(RUN_VALUE);
            }
            explorer.set_value(DISABLED, &with_key(&disabled))?;
            start_listener()
        } else {
            // Never touch the keys of Explorer when they are not ours.
            if run.get_raw_value(RUN_VALUE).is_ok() {
                run.delete_value(RUN_VALUE)?;
                match without_key(&disabled) {
                    keys if keys.is_empty() => {
                        let _ = explorer.delete_value(DISABLED);
                    }
                    keys => explorer.set_value(DISABLED, &keys)?,
                }
            }
            stop_listener();
            Ok(())
        }
    }

    pub fn waits_for_sign_in() -> bool {
        match state() {
            State::On => !is_listening(),
            // Nobody has the key: Explorer takes it back when the user signs in.
            _ => {
                let free = take_key().is_ok();
                if free {
                    let _ = w::HWND::NULL.UnregisterHotKey(HOTKEY_ID);
                }
                free
            }
        }
    }

    fn take_key() -> w::SysResult<()> {
        // Without repetition: holding the keys down opens one window.
        w::HWND::NULL.RegisterHotKey(HOTKEY_ID, co::MOD::WIN | co::MOD::NOREPEAT, co::VK::CHAR_E)
    }

    /// The lock says that the listener runs, and the other file which process it is.
    fn files() -> std::io::Result<(PathBuf, PathBuf)> {
        let folder = dirs::data_local_dir()
            .ok_or(std::io::ErrorKind::NotFound)?
            .join("horreo");
        fs::create_dir_all(&folder)?;
        Ok((folder.join("shortcut.lock"), folder.join("shortcut.pid")))
    }

    fn is_listening() -> bool {
        files()
            .and_then(|(lock, _)| File::create(lock))
            .is_ok_and(|lock| matches!(lock.try_lock(), Err(TryLockError::WouldBlock)))
    }

    fn start_listener() -> Result<(), DesktopError> {
        if is_listening() {
            return Ok(());
        }
        spawn(&[LISTENER])?;
        // It ends by itself while Explorer has the key: until the user signs in again.
        for _ in 0..ATTEMPTS {
            if is_listening() {
                break;
            }
            std::thread::sleep(PAUSE);
        }
        Ok(())
    }

    pub fn ensure_listener() {
        if state() != State::On || is_listening() {
            return;
        }
        match start_listener() {
            Ok(()) if is_listening() => log::info!("started the listener of Win+E"),
            Ok(()) => log::warn!("Win+E still belongs to another program"),
            Err(error) => log::warn!("the listener of Win+E did not start: {error}"),
        }
    }

    pub fn stop_listener() {
        // The number is only right while the lock is taken: Windows uses it again.
        if !is_listening() {
            return;
        }
        let process = files()
            .and_then(|(_, process)| fs::read_to_string(process))
            .ok()
            .and_then(|process| process.trim().parse().ok());
        if let Some(process) = process {
            // It keeps nothing that could be lost.
            let ended = w::HPROCESS::OpenProcess(co::PROCESS::TERMINATE, false, process)
                .and_then(|process| process.TerminateProcess(0));
            if let Err(error) = ended {
                log::warn!("the listener of Win+E did not stop: {error}");
                return;
            }
        }
        for _ in 0..ATTEMPTS {
            if !is_listening() {
                break;
            }
            std::thread::sleep(PAUSE);
        }
    }

    pub fn listen() -> Result<(), DesktopError> {
        let (lock, process) = files()?;
        let lock = File::create(lock)?;
        // Another one is already listening.
        if lock.try_lock().is_err() {
            return Ok(());
        }
        take_key().map_err(|_| DesktopError::Ignored)?;
        fs::write(process, std::process::id().to_string())?;
        log::info!("listening to Win+E");
        let mut message = w::MSG::default();
        while w::GetMessage(&mut message, None, 0, 0).is_ok_and(|go_on| go_on) {
            if message.message == co::WM::HOTKEY {
                // The key was pressed here, so only this process may put a window in front. It
                // lets the new one do it.
                let _ = w::AllowSetForegroundWindow(None);
                if let Err(error) = spawn(&[]) {
                    log::error!("Win+E could not open a window: {error}");
                }
            }
        }
        Ok(())
    }

    /// Starts Hórreo in the home folder, never in its own one: it could not be uninstalled.
    fn spawn(arguments: &[&str]) -> std::io::Result<()> {
        let mut command = Command::new(std::env::current_exe()?);
        if let Some(home) = dirs::home_dir() {
            command.current_dir(home);
        }
        command
            .args(arguments)
            .creation_flags(DETACHED_PROCESS)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
    }
}

/// `DisabledHotkeys` with E, keeping the letters of the user.
#[cfg(any(windows, test))]
fn with_key(keys: &str) -> String {
    match keys.contains(['E', 'e']) {
        true => keys.to_string(),
        false => format!("{keys}E"),
    }
}

/// `DisabledHotkeys` without E.
#[cfg(any(windows, test))]
fn without_key(keys: &str) -> String {
    keys.replace(['E', 'e'], "")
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

    pub fn waits_for_sign_in() -> bool {
        false
    }

    pub fn listen() -> Result<(), DesktopError> {
        Err(DesktopError::Unsupported)
    }

    pub fn ensure_listener() {}

    pub fn stop_listener() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_keys_of_the_user_stay() {
        assert_eq!(with_key(""), "E");
        assert_eq!(with_key("SV"), "SVE");
        assert_eq!(with_key("SEV"), "SEV");
        assert_eq!(without_key("SVE"), "SV");
        assert_eq!(without_key("E"), "");
    }
}
