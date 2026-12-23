//! `--shortcut-listener`: the process that opens Hórreo with Win+E on Windows. It starts with the
//! session and has no window.

use horreo_desktop::shortcut;
use telaio_app::{cli, logging};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listener {
    Run,
    Stop,
}

impl Listener {
    /// The command asked by an argument, or `None` when it is not ours.
    pub fn parse(arg: &str) -> Option<Self> {
        match arg.strip_prefix(shortcut::LISTENER)? {
            "" => Some(Listener::Run),
            "=stop" => Some(Listener::Stop),
            _ => None,
        }
    }

    pub fn run(self) -> u8 {
        match self {
            Listener::Stop => shortcut::stop_listener(),
            Listener::Run => {
                // An older Windows opens a console for it when the session starts.
                if cli::detach_from_console() == cli::GuiLaunch::Relaunched {
                    return cli::EXIT_SUCCESS;
                }
                // It has no window nor console to say why it ends.
                logging::init(&crate::IDENTITY, logging::LogLevel::Info.to_filter());
                if let Err(error) = shortcut::listen() {
                    log::warn!("not listening to Win+E: {error}");
                    return 1;
                }
            }
        }
        cli::EXIT_SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_runs_or_stops() {
        assert_eq!(Listener::parse("--shortcut-listener"), Some(Listener::Run));
        assert_eq!(
            Listener::parse("--shortcut-listener=stop"),
            Some(Listener::Stop)
        );
        assert_eq!(Listener::parse("--shortcut-listeners"), None);
    }
}
