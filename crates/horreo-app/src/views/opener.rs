//! The application that opens a type of file, in Properties. On Linux it is chosen from a list.
//! Windows lets no application change it, so there the dialog of the system does.

use std::path::PathBuf;

use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

use crate::theme::PaletteExt;
use crate::theme::metrics::PREVIEW_LABEL_WIDTH;

pub use system::Opener;

/// The row: its label, the control and what it changes.
fn row(control: impl IntoElement, detail: String, cx: &App) -> Div {
    let muted = cx.palette().fg_muted;
    div()
        .flex()
        .items_start()
        .gap(px(12.0))
        .child(
            div()
                .flex_none()
                .w(px(PREVIEW_LABEL_WIDTH))
                .pt(px(7.0))
                .text_size(px(12.0))
                .text_color(muted)
                .child(t!("action.open_with")),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(control)
                .child(div().text_size(px(12.0)).text_color(muted).child(detail)),
        )
}

#[cfg(target_os = "linux")]
mod system {
    use horreo_desktop::open::{self, Application};
    use telaio_ui::components::{
        SearchableSelect, SelectHandle, SelectOption, on_pick, select_state,
    };

    use super::*;
    use crate::theme::metrics::PROPERTIES_SELECT_WIDTH;
    use crate::views::root::AppView;

    /// The option that shows every installed application.
    const OTHER: &str = "other";

    pub struct Opener {
        path: PathBuf,
        applications: Vec<Application>,
        select: SelectHandle,
        _picked: Subscription,
    }

    impl Opener {
        pub fn new(path: PathBuf, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
            Some(cx.new(|cx| {
                let (select, picked) = Self::select(&[], false, window, cx);
                let opener = Opener {
                    path,
                    applications: Vec::new(),
                    select,
                    _picked: picked,
                };
                opener.read(false, window, cx);
                opener
            }))
        }

        fn select(
            applications: &[Application],
            all: bool,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> (SelectHandle, Subscription) {
            let options = applications
                .iter()
                .map(|application| SelectOption::new(key(application), application.name.clone()))
                .chain((!all).then(|| SelectOption::new(OTHER, t!("open.another").into_owned())))
                .collect();
            // The first one is the default. Among all of them none is chosen yet.
            let default = applications.first().filter(|_| !all).map(key);
            let select = select_state(options, default.as_deref(), all, window, cx);
            let picked = on_pick(&select, window, cx, |this, key, window, cx| {
                this.pick(key, window, cx)
            });
            (select, picked)
        }

        /// Asks for the applications of the file, or for all of them.
        fn read(&self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
            let path = self.path.clone();
            let languages = vec![rust_i18n::locale().to_string()];
            let read = cx.background_spawn(async move {
                match all {
                    true => open::all(&languages),
                    false => open::for_files(&[path], &languages),
                }
            });
            cx.spawn_in(window, async move |this, cx| {
                let applications = read.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let (select, picked) = Self::select(&applications, all, window, cx);
                    if all {
                        let handle = select.read(cx).focus_handle(cx);
                        handle.focus(window, cx);
                    }
                    this.applications = applications;
                    this.select = select;
                    this._picked = picked;
                    cx.notify();
                });
            })
            .detach();
        }

        fn pick(&mut self, picked: &str, window: &mut Window, cx: &mut Context<Self>) {
            if picked == OTHER {
                self.read(true, window, cx);
                return;
            }
            let Some(application) = self
                .applications
                .iter()
                .find(|application| key(application) == picked)
                .cloned()
            else {
                return;
            };
            let path = self.path.clone();
            let set = cx.background_spawn(async move { open::set_default(&application, &path) });
            cx.spawn_in(window, async move |this, cx| {
                let result = set.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if let Err(error) = result {
                        log::warn!("the default application did not change: {error}");
                        let text = t!("open.default_failed", error = error.to_string());
                        AppView::notify_error(text.into_owned(), window, cx);
                    }
                    // What the system says now, whatever was asked.
                    this.read(false, window, cx);
                });
            })
            .detach();
        }
    }

    fn key(application: &Application) -> String {
        application.entry.display().to_string()
    }

    impl Render for Opener {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let select =
                SearchableSelect::new("open-with", &self.select).width(PROPERTIES_SELECT_WIDTH);
            row(select, t!("open.applies").into_owned(), cx)
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod system {
    use telaio_ui::components::SecondaryButton;

    use super::*;
    use crate::views::root::AppView;

    pub struct Opener {
        path: PathBuf,
        /// `.txt`.
        extension: String,
        /// The name of the application, once Windows says it.
        current: Option<String>,
        _activation: Subscription,
    }

    impl Opener {
        /// `None` for a file without an extension, which has no type for Windows.
        pub fn new(path: PathBuf, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
            let extension = format!(".{}", path.extension()?.to_str()?);
            Some(cx.new(|cx| {
                // The dialog of the system gives no answer: it is asked for when the window is
                // back.
                let activation =
                    cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                        if window.is_window_active() {
                            this.read(cx);
                        }
                    });
                let opener = Opener {
                    path,
                    extension,
                    current: None,
                    _activation: activation,
                };
                opener.read(cx);
                opener
            }))
        }

        fn read(&self, cx: &mut Context<Self>) {
            let path = self.path.clone();
            let read = cx.background_spawn(async move { current(&path) });
            cx.spawn(async move |this, cx| {
                let current = read.await;
                let _ = this.update(cx, |this, cx| {
                    this.current = Some(current.unwrap_or_else(|| t!("open.none").into_owned()));
                    cx.notify();
                });
            })
            .detach();
        }

        fn change(&self, window: &mut Window, cx: &mut Context<Self>) {
            let path = self.path.clone();
            let ask = cx.background_spawn(async move { horreo_desktop::open::choose(&path) });
            cx.spawn_in(window, async move |_, cx| {
                if let Err(error) = ask.await {
                    let _ = cx.update(|window, cx| {
                        let text = t!("open.default_failed", error = error.to_string());
                        AppView::notify_error(text.into_owned(), window, cx);
                    });
                }
            })
            .detach();
        }
    }

    #[cfg(windows)]
    fn current(path: &std::path::Path) -> Option<String> {
        horreo_desktop::open::current(path)
    }

    #[cfg(not(windows))]
    fn current(_: &std::path::Path) -> Option<String> {
        None
    }

    impl Render for Opener {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let control = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(self.current.clone().unwrap_or_default()),
                )
                .child(
                    SecondaryButton::new("open-with-change", t!("open.change"))
                        .on_click(cx.listener(|this, _, window, cx| this.change(window, cx))),
                );
            let detail = t!("open.windows_asks", extension = self.extension.as_str());
            row(control, detail.into_owned(), cx)
        }
    }
}
