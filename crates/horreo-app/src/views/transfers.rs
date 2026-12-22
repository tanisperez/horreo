//! The jobs that take time: they run in their own thread, ask here about each name already taken,
//! and show in a popover of the title bar.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_fs::transfer::Failure;
use horreo_fs::{Action, Choice, Conflict, Report, archive, transfer};
use rust_i18n::t;
use telaio_ui::components::{IconButton, ProgressBar};

use crate::state::locale::plural;
use crate::state::transfers::{Job, Progress, Work};
use crate::theme::metrics::{
    CONFLICT_ICON, RADIUS_MD, TITLE_BUTTON, TITLE_BUTTON_ICON, TRANSFERS_WIDTH,
};
use crate::theme::{Palette, PaletteExt};

use super::operations::confirm;
use super::root::AppView;

/// How often the progress repaints. Nothing runs once the last job ends.
const TICK: Duration = Duration::from_millis(250);

/// How often a window that closes looks whether its jobs ended.
const CLEAN_UP: Duration = Duration::from_millis(50);

/// The answer to a conflict, and whether it is for the next ones too.
pub type Answer = Option<(Choice, bool)>;

/// What a job tells the window.
enum Event {
    Conflict(Conflict, mpsc::Sender<Answer>),
    Ended(Report),
}

impl AppView {
    /// Runs a job in its own thread: it may take hours, or wait for the user to answer.
    pub(super) fn start_job(&mut self, work: Work, window: &mut Window, cx: &mut Context<Self>) {
        let ticking = self.transfers.any_running();
        let (id, control) = self.transfers.start(work.clone(), Instant::now());
        let (send, events) = async_channel::unbounded::<Event>();
        let job = work.clone();
        std::thread::spawn(move || {
            let report = match &job {
                Work::Compress(sources, folder, name) => {
                    match archive::compress(sources, folder, name, &control) {
                        Ok(Some(path)) => Report {
                            placed: vec![(path.clone(), path)],
                            ..Report::default()
                        },
                        Ok(None) => Report {
                            cancelled: true,
                            ..Report::default()
                        },
                        Err(error) => Report {
                            failures: vec![Failure {
                                path: folder.join(format!("{name}.zip")),
                                message: error.to_string(),
                            }],
                            ..Report::default()
                        },
                    }
                }
                Work::Transfer(request) => {
                    let mut always: Option<Choice> = None;
                    transfer(request, &control, &mut |conflict| {
                        // Replacing makes no sense between a file and a folder: ask again.
                        if let Some(choice) = always
                            && (choice != Choice::Replace || conflict.can_replace())
                        {
                            return Some(choice);
                        }
                        let (reply, answer) = mpsc::channel();
                        send.send_blocking(Event::Conflict(conflict.clone(), reply))
                            .ok()?;
                        // Closing the dialog drops the sender: the job is cancelled.
                        let (choice, all) = answer.recv().ok()??;
                        always = all.then_some(choice);
                        Some(choice)
                    })
                }
            };
            let _ = send.send_blocking(Event::Ended(report));
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let updated = this.update_in(cx, |view, window, cx| match event {
                    Event::Conflict(conflict, reply) => {
                        let moving = matches!(&work, Work::Transfer(request)
                            if request.action == Action::Move);
                        let style = view.icon_style(CONFLICT_ICON, cx);
                        super::conflict::open(conflict, moving, reply, style, window, cx);
                    }
                    Event::Ended(report) => {
                        view.job_ended(&work, &report, window, cx);
                        view.transfers.end(id, report, Instant::now());
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        if !ticking {
            self.tick(cx);
        }
        cx.notify();
    }

    /// Whether the window can close now. With jobs running it asks, and then waits for them to
    /// clean up what they left half done.
    pub fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.transfers.any_running() {
            return true;
        }
        let weak = cx.weak_entity();
        confirm(
            t!("transfer.close").into_owned(),
            t!("transfer.close_detail").into_owned(),
            t!("transfer.close_confirm").into_owned(),
            true,
            move |window, cx| {
                let _ = weak.update(cx, |view, cx| view.close_after_jobs(window, cx));
            },
            window,
            cx,
        );
        false
    }

    fn close_after_jobs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for job in &self.transfers.jobs {
            job.control.cancel();
        }
        cx.spawn_in(window, async move |this, cx| {
            while this
                .update(cx, |view, _| view.transfers.any_running())
                .unwrap_or(false)
            {
                cx.background_executor().timer(CLEAN_UP).await;
            }
            let _ = cx.update(|window, _| window.remove_window());
        })
        .detach();
    }

    fn tick(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let running = this.update(cx, |view, cx| {
                    let running = view.transfers.sample(Instant::now());
                    cx.notify();
                    running
                });
                if !running.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The button of the title bar, `None` while there is nothing to show.
    pub(super) fn render_transfers(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.transfers.is_visible(Instant::now()) {
            return None;
        }
        let palette = cx.palette();
        let running = self.transfers.any_running();
        let weak = cx.weak_entity();
        let trigger = Button::new("title-transfers")
            .ghost()
            .size(px(TITLE_BUTTON))
            .rounded(px(RADIUS_MD - 2.0))
            .when(running, |button| button.bg(palette.accent_subtle))
            .text_color(match running {
                true => palette.accent_text,
                false => palette.fg_muted,
            })
            .icon(Icon::new(IconName::HardDriveDownload).with_size(px(TITLE_BUTTON_ICON)))
            .tooltip(t!("transfer.title"));
        Some(
            Popover::new("transfers")
                .anchor(Anchor::TopRight)
                .p_0()
                .trigger(trigger)
                .content(move |_, _, cx| {
                    weak.upgrade().map_or_else(
                        || div().into_any_element(),
                        |view| view.update(cx, |view, cx| view.render_jobs(cx).into_any_element()),
                    )
                }),
        )
    }

    fn render_jobs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let ended = self.transfers.jobs.iter().any(|job| !job.is_running());
        let jobs: Vec<AnyElement> = self
            .transfers
            .jobs
            .iter()
            .map(|job| self.render_job(job, &palette, cx))
            .collect();
        v_flex()
            .w(px(TRANSFERS_WIDTH))
            .child(
                h_flex()
                    .h(px(40.0))
                    .px(px(14.0))
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("transfer.title")),
                    )
                    .when(ended, |row| {
                        row.child(
                            link(
                                "transfers-clear",
                                t!("transfer.clear"),
                                palette.fg_muted,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.transfers.clear_ended();
                                cx.notify();
                            })),
                        )
                    }),
            )
            .child(
                v_flex()
                    .id("transfers-list")
                    .max_h(px(360.0))
                    .overflow_y_scroll()
                    .children(jobs),
            )
    }

    fn render_job(&self, job: &Job, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let id = job.id;
        let (icon, color) = match (&job.progress, &job.work) {
            (Progress::Done(report), _) if !report.failures.is_empty() => {
                (IconName::TriangleAlert, palette.warning)
            }
            (Progress::Done(_), _) => (IconName::Check, palette.success),
            (_, Work::Compress(..)) => (IconName::Archive, palette.fg_muted),
            (_, Work::Transfer(_)) => (IconName::Copy, palette.fg_muted),
        };
        let row = h_flex()
            .id(("job", id))
            .items_start()
            .gap(px(12.0))
            .px(px(14.0))
            .py(px(11.0))
            .border_t_1()
            .border_color(palette.border)
            .child(
                Icon::new(icon)
                    .flex_none()
                    .mt(px(2.0))
                    .with_size(px(15.0))
                    .text_color(color),
            );
        let title = div()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .child(job.work.title(!job.is_running()));
        let detail = |text: String| {
            div()
                .text_size(px(11.5))
                .text_color(palette.fg_muted)
                .child(text)
        };
        match &job.progress {
            Progress::Running => {
                let paused = job.control.is_paused();
                let (pause, cancel) = (job.control.clone(), job.control.clone());
                row.child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(5.0))
                        .child(title)
                        .child(h_flex().child(ProgressBar::new(job.fraction())))
                        .child(detail(job.detail())),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .child(
                            IconButton::new(
                                ("job-pause", id),
                                match paused {
                                    true => IconName::Play,
                                    false => IconName::Pause,
                                },
                            )
                            .tooltip(match paused {
                                true => t!("transfer.resume"),
                                false => t!("transfer.pause"),
                            })
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    pause.set_paused(!paused);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            IconButton::new(("job-cancel", id), IconName::X)
                                .tooltip(t!("common.cancel"))
                                .on_click(move |_, _, _| cancel.cancel()),
                        ),
                )
            }
            Progress::Done(report) => {
                let text = match (report.failures.len(), report.skipped) {
                    (0, 0) => t!("transfer.finished").into_owned(),
                    (0, skipped) => plural("transfer.skipped", skipped),
                    (failed, _) => plural("transfer.failed", failed),
                };
                let placed = report.placed.clone();
                row.child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.0))
                        .child(title)
                        .child(detail(text)),
                )
                .when(self.can_undo_placed(&report.placed), |row| {
                    row.child(
                        link(
                            ("job-undo", id),
                            t!("action.undo"),
                            palette.accent_text,
                            palette,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.undo_placed(&placed, window, cx),
                        )),
                    )
                })
            }
        }
        .into_any_element()
    }
}

/// A text that is a button.
fn link(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    color: Hsla,
    palette: &Palette,
) -> Stateful<Div> {
    let (hover, pressed) = (palette.hover, palette.pressed);
    div()
        .id(id.into())
        .flex_none()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .text_size(px(12.0))
        .text_color(color)
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
        .child(label.into())
}
