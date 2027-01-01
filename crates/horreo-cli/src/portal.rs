//! `--portal` and `--choose`: Hórreo chooses files for the other programs. D-Bus runs the first one,
//! and it runs the second one for each question.

use std::path::PathBuf;
use std::process::ExitCode;

use horreo_desktop::portal;
use telaio_app::{cli, logging};

use crate::Opening;

/// Answers the other programs until the session ends.
pub(crate) fn run() -> u8 {
    logging::init(&crate::IDENTITY, logging::LogLevel::Info.to_filter());
    // The AppImage is mounted in another place each time.
    let program = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let served = match program.map_or_else(std::env::current_exe, Ok) {
        Ok(program) => portal::serve(program),
        Err(error) => Err(error.into()),
    };
    match served {
        Ok(()) => cli::EXIT_SUCCESS,
        Err(error) => {
            log::warn!("not choosing files for the other programs: {error}");
            1
        }
    }
}

/// What the window opens to answer a question, which comes in the input.
pub(crate) fn window() -> Result<Opening, ExitCode> {
    match portal::question() {
        Ok(question) => Ok(Opening {
            targets: question.folder.clone().into_iter().collect(),
            question: Some(question),
            ..Opening::default()
        }),
        Err(error) => {
            eprintln!("error: --choose reads its question from the input: {error}");
            Err(ExitCode::from(cli::EXIT_USAGE))
        }
    }
}
