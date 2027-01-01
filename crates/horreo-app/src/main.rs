//! Hórreo, the file explorer. The entry point: the command line, the settings, the log, the
//! language, the theme and the window.

// On Windows `horreo.exe` is a console subsystem binary, as ted and Postino: shells wait for
// `horreo --help` and read its exit code. `detach_from_console` frees the terminal when the window
// opens, and the manifest merged at release keeps Windows 11 from opening a console.

mod actions;
mod state;
mod theme;
mod views;

rust_i18n::i18n!("locales", fallback = "en");

use std::cell::Cell;
use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;

use gpui_kit::component::Root;
use gpui_kit::*;
use horreo_cli::IDENTITY;
use telaio_app::{logging, window};

use state::settings::{LogLevel, ThemeChoice};
use state::window::WindowState;
use views::AppView;

/// The smallest window, in logical pixels: the title bar keeps its controls and the icon view two
/// columns next to the side bar.
const MIN_WINDOW_SIZE: (f32, f32) = (720.0, 480.0);

fn main() -> ExitCode {
    let start = std::time::Instant::now();
    let opening = match horreo_cli::start(std::env::args_os().skip(1)) {
        Ok(opening) => opening,
        Err(code) => return code,
    };
    // On Windows a detached copy of this process opens the window and this one exits.
    if telaio_app::cli::detach_from_console() == telaio_app::cli::GuiLaunch::Relaunched {
        return ExitCode::SUCCESS;
    }

    let settings = state::settings::load_settings();
    start_log(settings.log_level);
    // Before the window opens, so its first frame is already in the right language.
    let language = state::locale::resolve(settings.language);
    state::locale::apply(language);
    log::info!("language {}", language.code());
    log::debug!("asked to open {opening:?}");

    let current = std::env::current_dir().unwrap_or_default();
    let targets = state::launch::targets(&opening.targets, &current);
    #[cfg(windows)]
    let (targets, asked) = match opening.from_windows {
        true => match state::launch::from_windows(&opening.targets) {
            Ok(target) => {
                let asked = target.folder().map(horreo_desktop::folders::asked_files);
                (vec![target], asked)
            }
            Err(place) => return open_in_explorer(&place),
        },
        false => (targets, None),
    };
    let question = opening.question;
    let choosing = question.is_some();
    // Recorded before the window opens, so a second one never shows the notes twice.
    let show_whats_new = !choosing
        && state::whats_new::opens_at_startup(
            state::whats_new::VERSION,
            &state::config::last_seen_version(),
            settings.show_whats_new,
            state::whats_new::NOTES.is_some(),
        );
    if !choosing && state::whats_new::records(state::whats_new::VERSION) {
        state::config::record_version(state::whats_new::VERSION);
    }

    let theme_choice = settings.theme;
    window::application().run(move |cx| {
        window::init(cx, &IDENTITY);
        actions::bind_keys(cx);
        theme::install(cx, &settings);

        let sizes = window::WindowSizes {
            min: MIN_WINDOW_SIZE,
            ..window::WindowSizes::default()
        };
        let mut options = window::options(cx, &IDENTITY, sizes);
        // The one that chooses has its own size, which is not kept.
        let saved = (!choosing).then(state::window::load).flatten();
        if choosing {
            let size = theme::metrics::CHOOSER_SIZE;
            options.window_bounds = Some(centered(size, cx));
        }
        if let Some(saved) = saved {
            options.window_bounds = Some(saved_window_bounds(&saved, sizes, cx));
        }
        cx.spawn(async move |cx| {
            let opened = cx.open_window(options, move |window, cx| {
                telaio_ui::ThemeChoice::from(theme_choice).apply(Some(window), cx);
                let view = cx.new(|cx| {
                    AppView::new(settings, targets, question, show_whats_new, window, cx)
                });
                #[cfg(windows)]
                if let Some(asked) = asked {
                    view.update(cx, |view, cx| view.select_asked(asked, cx));
                }
                let closing = view.downgrade();
                window.on_next_frame(move |_, _| {
                    log::debug!("first frame after {} ms", start.elapsed().as_millis());
                });
                window.on_window_should_close(cx, move |window, cx| {
                    closing
                        .update(cx, |view, cx| view.should_close(window, cx))
                        .unwrap_or(true)
                });
                if !choosing {
                    remember_window_size(saved, &view, window, cx);
                }
                // Always listening: Settings can switch to "System" at any time.
                let weak = view.downgrade();
                window::follow_system_appearance(window, move |cx| {
                    weak.upgrade()
                        .is_some_and(|view| view.read(cx).settings.theme == ThemeChoice::System)
                });
                cx.new(|cx| Root::new(view, window, cx))
            });
            // Without its only window there is nothing left to do.
            #[allow(clippy::expect_used)]
            opened.await.expect("failed to open the main window");
        })
        .detach();
    });
    ExitCode::SUCCESS
}

/// A place of Windows that Hórreo does not know, such as the Control Panel.
#[cfg(windows)]
fn open_in_explorer(place: &str) -> ExitCode {
    match horreo_desktop::folders::open_in_explorer(place) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("Explorer could not open {place}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Installs the logger and writes what a bug report needs first.
fn start_log(setting: LogLevel) {
    let variable = logging::env_var(&IDENTITY);
    let from_env = std::env::var(&variable).ok();
    let level = logging::startup_level(setting, from_env.as_deref());
    let path = logging::init(&IDENTITY, level.to_filter());
    log::info!(
        "Hórreo {} starting on {} {}, log level {level:?}, log file {}",
        horreo_cli::version_label(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        path.as_deref()
            .map_or_else(|| "none".into(), Path::to_string_lossy),
    );
    if let Some(value) = from_env.filter(|value| LogLevel::parse(value).is_none()) {
        log::warn!("ignoring {variable}={value:?}: not a log level");
    }
}

/// A window of this size, or of the one that fits, in the middle of the screen.
fn centered(wanted: (f32, f32), cx: &App) -> WindowBounds {
    // On Wayland the size has the shadow of the decorations, 20 px at each side.
    let shadow = match cx.compositor_name() {
        "Wayland" => 40.0,
        _ => 0.0,
    };
    let wanted = size(px(wanted.0 + shadow), px(wanted.1 + shadow));
    WindowBounds::Windowed(match cx.primary_display() {
        Some(display) => {
            let area = display.visible_bounds();
            Bounds::centered_at(area.center(), wanted.min(&area.size))
        }
        None => Bounds::new(point(px(0.0), px(0.0)), wanted),
    })
}

/// Where a window with a saved size opens: centered, as the first time.
fn saved_window_bounds(saved: &WindowState, sizes: window::WindowSizes, cx: &App) -> WindowBounds {
    let visible = cx.primary_display().map(|display| display.visible_bounds());
    let (width, height) = saved.fitted(
        visible.map(|area| (f32::from(area.size.width), f32::from(area.size.height))),
        sizes.min,
    );
    let size = size(px(width), px(height));
    let bounds = match visible {
        Some(area) => Bounds::centered_at(area.center(), size),
        None => Bounds::new(point(px(0.0), px(0.0)), size),
    };
    match saved.maximized {
        true => WindowBounds::Maximized(bounds),
        false => WindowBounds::Windowed(bounds),
    }
}

/// Keeps the last size in memory while it changes and saves it when the window closes.
fn remember_window_size(
    saved: Option<WindowState>,
    view: &Entity<AppView>,
    window: &mut Window,
    cx: &mut App,
) {
    // On X11 gpui asks to maximize before the window is mapped, and the request is lost.
    if saved.is_some_and(|saved| saved.maximized) && cx.compositor_name() == "X11" {
        window.on_next_frame(|window, _| {
            if !window.is_maximized() {
                window.zoom_window();
            }
        });
    }
    let wayland = cx.compositor_name() == "Wayland";
    let opened = reopening_size(wayland, window);
    let last = Rc::new(Cell::new(saved.unwrap_or(WindowState {
        width: opened.width.into(),
        height: opened.height.into(),
        maximized: false,
        sidebar_width: None,
        list: None,
    })));
    let resized = last.clone();
    view.update(cx, |view, cx| {
        if let Some(width) = saved.and_then(|saved| saved.sidebar_width) {
            view.set_sidebar_width(width);
        }
        if let Some(widths) = saved.and_then(|saved| saved.list) {
            view.set_list_widths(widths);
        }
        cx.observe_window_bounds(window, move |_, window, _| {
            let size = reopening_size(wayland, window);
            // A minimized window has no usable size: keep the one it had.
            if !state::window::usable_size(size.width.into(), size.height.into()) {
                return;
            }
            let mut state = resized.get();
            state.maximized = window.is_maximized();
            // A maximized or fullscreen window keeps the size it goes back to.
            if !state.maximized && !window.is_fullscreen() {
                state.width = size.width.into();
                state.height = size.height.into();
            }
            resized.set(state);
        })
        .detach();
    });
    let closing = view.downgrade();
    cx.on_window_closed(move |cx, _| {
        let mut state = last.get();
        if let Some(view) = closing.upgrade() {
            let view = view.read(cx);
            state.sidebar_width = Some(view.sidebar_width().round());
            state.list = Some(view.list_widths());
        }
        state::window::save(&state)
    })
    .detach();
}

/// The size that opens the window as it is now. gpui adds the shadow of the decorations around the
/// size on X11 and takes it out of it on Wayland.
fn reopening_size(wayland: bool, window: &Window) -> Size<Pixels> {
    match wayland {
        true => window.bounds().size,
        false => window.inner_window_bounds().get_bounds().size,
    }
}
