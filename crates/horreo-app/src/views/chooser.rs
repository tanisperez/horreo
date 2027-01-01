//! The window that chooses files for another program: the bar with the name, the types and the
//! buttons, in place of the status bar.

use std::path::{Path, PathBuf};

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::choose::{Answer, Ask, Question, places, typed};
use horreo_core::crumbs::name_of;
use rust_i18n::t;
use telaio_app::window::WindowCorners as _;
use telaio_ui::components::{
    PrimaryButton, SearchableSelect, SecondaryButton, SelectHandle, SelectOption, on_pick,
    select_state, text_field,
};

use crate::state::chooser::{Choosing, Next, Seen};
use crate::state::format;
use crate::state::place::Place;
use crate::theme::PaletteExt;
use crate::theme::metrics::{CHOOSER_BAR_PADDING, CHOOSER_GAP, CHOOSER_TYPES_WIDTH};

use super::operations::confirm;
use super::root::AppView;

/// What another program asked, and the controls that answer it.
pub struct Chooser {
    pub(super) choosing: Choosing,
    name: Entity<InputState>,
    types: Option<SelectHandle>,
    /// One for each choice that has options.
    choices: Vec<Option<SelectHandle>>,
    /// Why what was chosen does not do.
    problem: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl Chooser {
    pub(super) fn new(question: Question, window: &mut Window, cx: &mut Context<AppView>) -> Self {
        let choosing = Choosing::new(question);
        let text = choosing.name().to_string();
        let name = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            // Typing keeps the extension.
            let stem = horreo_core::name::split(&text).0.len();
            input.set_value(text, window, cx);
            input.set_selected_range(0..stem, cx);
            input
        });
        let question = &choosing.question;
        let mut subscriptions = vec![
            cx.subscribe_in(&name, window, |view, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => view.accept_choice(window, cx),
                InputEvent::Change => view.forget_problem(cx),
                _ => {}
            }),
            cx.observe_self(|view, cx| view.name_the_selection(cx)),
        ];
        let types = (!question.types.is_empty()).then(|| {
            let types = question.types.iter().enumerate();
            let types =
                types.map(|(index, one)| SelectOption::new(index.to_string(), one.label.clone()));
            let current = question.current.to_string();
            let select = select_state(types.collect(), Some(&current), false, window, cx);
            subscriptions.push(on_pick(
                &select,
                window,
                cx,
                |view: &mut AppView, key, _, cx| view.choose_type(key, cx),
            ));
            select
        });
        let mut choices = Vec::new();
        for (index, choice) in question.choices.iter().enumerate() {
            choices.push((!choice.options.is_empty()).then(|| {
                let options = choice.options.iter();
                let options =
                    options.map(|(id, label)| SelectOption::new(id.clone(), label.clone()));
                let select =
                    select_state(options.collect(), Some(&choice.chosen), false, window, cx);
                subscriptions.push(on_pick(
                    &select,
                    window,
                    cx,
                    move |view: &mut AppView, key, _, _| view.choose_option(index, key),
                ));
                select
            }));
        }
        Self {
            choosing,
            name,
            types,
            choices,
            problem: None,
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn ask(&self) -> &Ask {
        &self.choosing.question.ask
    }

    /// What the window does, in its bar.
    pub(super) fn title(&self) -> String {
        match self.ask() {
            Ask::Open { .. } => t!("chooser.open"),
            Ask::Folder { .. } => t!("chooser.folder"),
            Ask::Save { .. } | Ask::SaveAll { .. } => t!("chooser.save"),
        }
        .into_owned()
    }

    /// The title that the program gave, for the lists of windows.
    pub(super) fn window_title(&self) -> String {
        match self.choosing.question.title.trim() {
            "" => self.title(),
            title => title.to_string(),
        }
    }

    /// Saving starts in the name, and opening in the files.
    pub(super) fn starts_in_name(&self) -> bool {
        matches!(self.ask(), Ask::Save { .. })
    }

    pub(super) fn focus_name(&self, window: &mut Window, cx: &mut App) {
        self.name.update(cx, |name, cx| name.focus(window, cx));
    }
}

impl AppView {
    /// The field says what is selected.
    fn name_the_selection(&mut self, cx: &mut Context<Self>) {
        let selection = &self.tabs[self.active].state.selection;
        let Some(chooser) = &mut self.chooser else {
            return;
        };
        if !chooser.choosing.is_new(selection) {
            return;
        }
        let entries = self.tabs[self.active].state.selected_entries();
        let typed = chooser.name.read(cx).value();
        chooser.problem = None;
        if let Some(text) = chooser.choosing.told(selection, &entries, &typed) {
            let name = chooser.name.clone();
            self.in_window(cx, move |_, window, cx| {
                name.update(cx, |name, cx| name.set_value(text, window, cx));
            });
        }
    }

    fn forget_problem(&mut self, cx: &mut Context<Self>) {
        if let Some(chooser) = &mut self.chooser {
            chooser.problem = None;
            cx.notify();
        }
    }

    fn choose_type(&mut self, key: &str, cx: &mut Context<Self>) {
        let (Some(chooser), Ok(index)) = (&mut self.chooser, key.parse()) else {
            return;
        };
        chooser.choosing.question.current = index;
        let wanted = chooser.choosing.wanted();
        for tab in &mut self.tabs {
            tab.state.set_wanted(wanted.clone());
        }
        cx.notify();
    }

    fn choose_option(&mut self, index: usize, chosen: &str) {
        let chooser = self.chooser.as_mut();
        let choices = chooser.map(|chooser| &mut chooser.choosing.question.choices);
        if let Some(choice) = choices.and_then(|choices| choices.get_mut(index)) {
            choice.chosen = chosen.to_string();
        }
    }

    /// The button, Enter, or a double click: answers, goes into a folder or says what is wrong.
    pub(super) fn accept_choice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chooser) = &self.chooser else {
            return;
        };
        let folder = self.tab().state.place().folder().map(Path::to_path_buf);
        let text = chooser.name.read(cx).value();
        if !chooser.choosing.is_ready(&text, folder.as_deref()) {
            return;
        }
        if chooser.choosing.by_selection(&text) {
            let entries = self.tab().state.selected_entries();
            if let Some(next) = chooser.choosing.selected(&entries, folder.as_deref()) {
                self.follow_choice(next, window, cx);
            }
            return;
        }
        if let (Ask::SaveAll { names }, Some(folder)) = (chooser.ask(), folder.clone()) {
            let names = names.clone();
            let free = cx.background_spawn(async move {
                places(&folder, &names, |path| path.symlink_metadata().is_ok())
            });
            cx.spawn_in(window, async move |view, cx| {
                let paths = free.await;
                let _ = view.update_in(cx, |view, window, cx| {
                    view.follow_choice(Next::Done(paths), window, cx)
                });
            })
            .detach();
            return;
        }
        let home = dirs::home_dir();
        if let Some(path) = typed(&text, folder.as_deref(), home.as_deref()) {
            self.choose_path(path, window, cx);
        }
    }

    /// A file that was opened, or a path that was typed.
    pub(super) fn choose_path(&self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let look = cx.background_spawn(async move {
            let seen = Seen::of(&path);
            (path, seen)
        });
        cx.spawn_in(window, async move |view, cx| {
            let (path, seen) = look.await;
            let _ = view.update_in(cx, |view, window, cx| {
                if let Some(chooser) = &view.chooser {
                    let next = chooser.choosing.path(path, seen);
                    view.follow_choice(next, window, cx);
                }
            });
        })
        .detach();
    }

    fn follow_choice(&mut self, next: Next, window: &mut Window, cx: &mut Context<Self>) {
        let problem = match next {
            Next::Enter(folder) => {
                self.go(Place::Folder(folder), cx);
                return;
            }
            Next::Done(paths) => {
                self.answer_choice(paths, window, cx);
                return;
            }
            Next::Replace(path) => {
                let weak = cx.weak_entity();
                confirm(
                    t!("chooser.replace", name = name_of(&path)).into_owned(),
                    t!("chooser.replace_detail").into_owned(),
                    t!("chooser.replace_confirm").into_owned(),
                    true,
                    move |window, cx| {
                        let paths = vec![path.clone()];
                        let _ = weak.update(cx, |view, cx| view.answer_choice(paths, window, cx));
                    },
                    window,
                    cx,
                );
                return;
            }
            Next::Missing => t!("chooser.missing"),
            Next::NotAFolder => t!("chooser.not_a_folder"),
        };
        if let Some(chooser) = &mut self.chooser {
            chooser.problem = Some(problem.into_owned());
            cx.notify();
        }
    }

    /// Gives the files to the program and closes.
    fn answer_choice(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.should_close(window, cx) {
            return;
        }
        let Some(chooser) = &self.chooser else {
            return;
        };
        let question = &chooser.choosing.question;
        let answer = Answer {
            paths: paths.into_iter().map(PathBuf::into_os_string).collect(),
            current: question.current,
            choices: question
                .choices
                .iter()
                .map(|choice| (choice.id.clone(), choice.chosen.clone()))
                .collect(),
        };
        #[cfg(target_os = "linux")]
        if let Err(error) = horreo_desktop::portal::tell(&answer) {
            log::error!("the program did not get its files: {error}");
        }
        #[cfg(not(target_os = "linux"))]
        drop(answer);
        window.remove_window();
    }

    /// Closes without an answer, which the program reads as nothing chosen.
    pub(super) fn cancel_choice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.should_close(window, cx) {
            window.remove_window();
        }
    }

    /// The bar at the bottom, in place of the status bar.
    pub(super) fn render_chooser(
        &self,
        chooser: &Chooser,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette();
        let question = &chooser.choosing.question;
        let folder = self.tab().state.place().folder();
        let ready = chooser
            .choosing
            .is_ready(&chooser.name.read(cx).value(), folder);
        let label = match (&question.accept, question.ask.is_save()) {
            (Some(accept), _) if !accept.trim().is_empty() => accept.clone(),
            (_, true) => t!("chooser.save").into_owned(),
            (_, false) => t!("chooser.open").into_owned(),
        };
        let name = match &question.ask {
            Ask::SaveAll { names } => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(palette.fg_muted)
                .child(t!("chooser.save_all", items = format::items(names.len())).into_owned()),
            _ => h_flex()
                .flex_1()
                .min_w_0()
                .gap(px(CHOOSER_GAP))
                .child(
                    div()
                        .flex_none()
                        .text_color(palette.fg_muted)
                        .child(t!("chooser.name").into_owned()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "escape" {
                                cx.stop_propagation();
                                view.cancel_choice(window, cx);
                            }
                        }))
                        .child(text_field(&chooser.name, cx)),
                ),
        };
        let choices = question.choices.iter().zip(&chooser.choices).enumerate();
        let choices: Vec<AnyElement> = choices
            .map(|(index, (choice, select))| match select {
                Some(select) => h_flex()
                    .gap(px(CHOOSER_GAP))
                    .child(
                        div()
                            .text_color(palette.fg_muted)
                            .child(choice.label.clone()),
                    )
                    .child(SearchableSelect::new(("choice", index), select))
                    .into_any_element(),
                None => Checkbox::new(("choice", index))
                    .label(choice.label.clone())
                    .checked(choice.chosen == "true")
                    .on_click(cx.listener(move |view, on: &bool, _, cx| {
                        view.choose_option(index, &on.to_string());
                        cx.notify();
                    }))
                    .into_any_element(),
            })
            .collect();
        let bar = h_flex()
            .gap(px(CHOOSER_GAP))
            .child(name)
            .children(chooser.types.as_ref().map(|types| {
                SearchableSelect::new("choose-type", types).width(CHOOSER_TYPES_WIDTH)
            }))
            .child(
                SecondaryButton::new("choose-cancel", t!("chooser.cancel"))
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_choice(window, cx))),
            )
            .child(
                PrimaryButton::new("choose-accept", label)
                    .disabled(!ready)
                    .on_click(cx.listener(|view, _, window, cx| view.accept_choice(window, cx))),
            );
        v_flex()
            .flex_none()
            .gap(px(CHOOSER_GAP))
            .p(px(CHOOSER_BAR_PADDING))
            .bg(palette.chrome)
            .window_bottom_corners(window, cx)
            .border_t_1()
            .border_color(palette.border)
            .children(chooser.problem.as_ref().map(|problem| {
                div()
                    .text_size(px(12.0))
                    .text_color(palette.danger)
                    .child(problem.clone())
            }))
            .when(!choices.is_empty(), |bar| {
                bar.child(
                    h_flex()
                        .flex_wrap()
                        .gap(px(2.0 * CHOOSER_GAP))
                        .children(choices),
                )
            })
            .child(bar)
            .into_any_element()
    }
}
