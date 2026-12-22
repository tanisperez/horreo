//! Finding files by name under a folder (`Ctrl+F`). The matches take the place of the files of
//! the tab, so they are opened, copied and deleted as in any folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::Local;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::{Entry, crumbs};
use horreo_fs::search::{LIMIT, Outcome, search};
use rust_i18n::t;
use telaio_app::number::format_integer;
use telaio_ui::components::{
    Chip, CloseButton, HoverInput, MenuEntries, MenuItem, SegmentedControl, SegmentedItem,
    highlighted,
};

use crate::state::filter::{DateFilter, KindFilter, positions};
use crate::state::locale::plural;
use crate::state::place::Place;
use crate::theme::PaletteExt;
use crate::theme::metrics::{
    FIND_BAR_HEIGHT, SEARCH_TRIGGER_HEIGHT, SEARCH_TRIGGER_MIN_WINDOW, SEARCH_TRIGGER_WIDTH,
};

use super::root::AppView;

/// A pause this long in the typing starts the search.
const TYPING: Duration = Duration::from_millis(150);
/// How long matches are gathered before they show.
const GATHER: Duration = Duration::from_millis(80);

/// The search of a tab.
pub struct Find {
    input: Entity<InputState>,
    /// Where it looks: the folder it was opened in, or the home folder.
    folder: PathBuf,
    home: bool,
    kind: Option<KindFilter>,
    date: Option<DateFilter>,
    text: String,
    found: Vec<Arc<Entry>>,
    /// `None` while it runs.
    outcome: Option<Outcome>,
    cancel: Arc<AtomicBool>,
    _changes: Subscription,
}

impl Find {
    fn root(&self) -> PathBuf {
        match self.home {
            true => dirs::home_dir().unwrap_or_else(|| self.folder.clone()),
            false => self.folder.clone(),
        }
    }
}

impl Drop for Find {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl AppView {
    /// Starts a search in the folder of the tab, with `text` typed, or goes back to its field.
    pub(super) fn find_files(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = &self.tab().find {
            let input = find.input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        let Some(folder) = self.tab().state.place().folder().map(Path::to_path_buf) else {
            return;
        };
        let text = text.trim().to_string();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("find.placeholder"))
                .default_value(text.clone())
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let changes = cx.subscribe_in(
            &input,
            window,
            |view, input, event, window, cx| match event {
                InputEvent::Change => {
                    let text = input.read(cx).value().to_string();
                    view.search_again(cx, |find| find.text = text);
                }
                // To the results.
                InputEvent::PressEnter { .. } => {
                    view.focus.focus(window, cx);
                    if view.tab().state.selection.is_empty() {
                        view.tab_mut().state.move_cursor(0, false);
                    }
                    cx.notify();
                }
                _ => {}
            },
        );
        let tab = self.tab_mut();
        tab.state.start_search();
        tab.find = Some(Find {
            input,
            folder,
            home: false,
            kind: None,
            date: None,
            text,
            found: Vec::new(),
            outcome: Some(Outcome::Finished),
            cancel: Arc::default(),
            _changes: changes,
        });
        self.search_again(cx, |_| {});
    }

    /// Back to the files of the folder.
    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab_mut().find.take().is_some() {
            self.tab_mut().state.end_search();
            self.focus.focus(window, cx);
            self.shown(cx);
        }
    }

    /// Changes what is searched and starts over.
    fn search_again(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Find)) {
        let hidden = self.settings.show_hidden;
        let tab = self.tab_mut();
        let id = tab.state.id;
        let Some(find) = &mut tab.find else {
            return;
        };
        change(find);
        find.cancel.store(true, Ordering::Relaxed);
        find.cancel = Arc::default();
        find.found.clear();
        let cancel = find.cancel.clone();
        let (root, text, kind, date) = (find.root(), find.text.clone(), find.kind, find.date);
        find.outcome = match text.trim().is_empty() {
            true => Some(Outcome::Finished),
            false => None,
        };
        let running = find.outcome.is_none();
        cx.notify();
        if !running {
            tab.state.set_entries(Vec::new(), None);
            return;
        }
        let (send, receive) = async_channel::unbounded::<Vec<Arc<Entry>>>();
        let stop = cancel.clone();
        let work = cx.background_executor().clone();
        let walk = cx.background_spawn(async move {
            work.timer(TYPING).await;
            let today = Local::now().date_naive();
            let accepts = |entry: &Entry| {
                kind.is_none_or(|kind| kind.accepts(entry))
                    && date.is_none_or(|date| date.accepts(entry.modified, today))
            };
            search(&root, &text, hidden, &stop, accepts, |found| {
                let _ = send.try_send(found);
            })
        });
        cx.spawn(async move |this, cx| {
            // The matches show as they come. The channel closes when the search ends.
            let mut first = true;
            while let Ok(mut found) = receive.recv().await {
                if !first {
                    cx.background_executor().timer(GATHER).await;
                }
                first = false;
                while let Ok(more) = receive.try_recv() {
                    found.extend(more);
                }
                let _ = this.update(cx, |view, cx| view.found(id, &cancel, found, None, cx));
            }
            let outcome = walk.await;
            let _ = this.update(cx, |view, cx| {
                view.found(id, &cancel, Vec::new(), Some(outcome), cx)
            });
        })
        .detach();
    }

    fn found(
        &mut self,
        tab: u64,
        search: &Arc<AtomicBool>,
        entries: Vec<Arc<Entry>>,
        outcome: Option<Outcome>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.iter_mut().find(|open| open.state.id == tab) else {
            return;
        };
        let Some(find) = &mut tab.find else {
            return;
        };
        // Another search started meanwhile.
        if !Arc::ptr_eq(&find.cancel, search) {
            return;
        }
        find.found.extend(entries);
        find.outcome = outcome;
        tab.state.set_entries(find.found.clone(), None);
        cx.notify();
    }

    /// Takes away from the matches what is no longer there, after a file operation.
    pub(super) fn recheck_found(&mut self, cx: &mut Context<Self>) {
        self.search_again(cx, |_| {});
    }

    /// The field of the search, in the title bar or in its own bar on a narrow window.
    pub(super) fn render_find_field(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.tab().find.as_ref()?;
        let palette = cx.palette();
        let field = Input::new(&find.input)
            .h(px(SEARCH_TRIGGER_HEIGHT))
            .prefix(
                Icon::new(IconName::Search)
                    .with_size(px(14.0))
                    .text_color(palette.fg_subtle),
            )
            .suffix(
                CloseButton::new("find-close")
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
            );
        Some(
            div()
                .id("find-field")
                .w(px(SEARCH_TRIGGER_WIDTH))
                .h(px(SEARCH_TRIGGER_HEIGHT))
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    match event.keystroke.key.as_str() {
                        "escape" => {
                            cx.stop_propagation();
                            this.close_find(window, cx);
                        }
                        "down" => {
                            cx.stop_propagation();
                            this.focus.focus(window, cx);
                            this.tab_mut().state.move_cursor(0, false);
                            cx.notify();
                        }
                        _ => {}
                    }
                }))
                .child(HoverInput::new("find-input", &find.input, field).focus_halo(true))
                .into_any_element(),
        )
    }

    /// Where it looks and what narrows it.
    pub(super) fn render_find_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let find = self.tab().find.as_ref()?;
        let palette = cx.palette();
        let narrow = f32::from(window.viewport_size().width) < SEARCH_TRIGGER_MIN_WINDOW;
        let weak = cx.weak_entity();
        let is_home = Some(&find.folder) == dirs::home_dir().as_ref();
        let scopes: &[bool] = if is_home { &[false] } else { &[false, true] };
        let mut scope = SegmentedControl::new("find-scope");
        for &home in scopes {
            let label = match home {
                true => t!("find.home").into_owned(),
                false => Place::Folder(find.folder.clone()).name(),
            };
            let weak = weak.clone();
            scope = scope.item(
                SegmentedItem::new(label)
                    .selected(find.home == home)
                    .on_click(move |_, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.search_again(cx, |find| find.home = home)
                        });
                    }),
            );
        }
        let kind = find.kind.map(|kind| {
            let weak = weak.clone();
            Chip::new("find-kind", kind.label())
                .icon(IconName::File)
                .on_dismiss(move |_, cx| {
                    let _ = weak.update(cx, |view, cx| {
                        view.search_again(cx, |find| find.kind = None)
                    });
                })
        });
        let date = find.date.map(|date| {
            let weak = weak.clone();
            Chip::new("find-date", date.label())
                .icon(IconName::Clock)
                .on_dismiss(move |_, cx| {
                    let _ = weak.update(cx, |view, cx| {
                        view.search_again(cx, |find| find.date = None)
                    });
                })
        });
        let (with_kind, with_date) = (find.kind, find.date);
        let filter = Button::new("find-filter")
            .ghost()
            .small()
            .text_color(palette.fg_muted)
            .icon(Icon::new(IconName::Plus))
            .label(t!("find.filter"))
            .dropdown_menu(move |menu, window, cx| {
                let mut entries = MenuEntries::new();
                for kind in KindFilter::ALL {
                    let weak = weak.clone();
                    let set = move |_: &mut Window, cx: &mut App| {
                        let _ = weak.update(cx, |view, cx| {
                            view.search_again(cx, |find| find.kind = Some(kind))
                        });
                    };
                    entries = entries.item(
                        MenuItem::handler(kind.label(), set).checked(with_kind == Some(kind)),
                    );
                }
                entries = entries.separator();
                for date in DateFilter::ALL {
                    let weak = weak.clone();
                    let set = move |_: &mut Window, cx: &mut App| {
                        let _ = weak.update(cx, |view, cx| {
                            view.search_again(cx, |find| find.date = Some(date))
                        });
                    };
                    entries = entries.item(
                        MenuItem::handler(date.label(), set).checked(with_date == Some(date)),
                    );
                }
                entries.render(menu, window, cx)
            });
        let field = narrow.then(|| self.render_find_field(cx)).flatten();
        Some(
            h_flex()
                .id("find-bar")
                .flex_none()
                .min_h(px(FIND_BAR_HEIGHT))
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .px(px(14.0))
                .py(px(6.0))
                .border_b_1()
                .border_color(palette.border)
                .children(field)
                .child(div().text_color(palette.fg_muted).child(t!("find.scope")))
                .child(div().mr(px(8.0)).child(scope))
                .children(kind)
                .children(date)
                .child(filter)
                .into_any_element(),
        )
    }

    /// `7 results · search finished`, while the tab searches.
    pub(super) fn find_summary(&self) -> Option<String> {
        let find = self.tab().find.as_ref()?;
        if find.text.trim().is_empty() {
            return Some(String::new());
        }
        let count = plural("find.results", find.found.len());
        let state = match find.outcome {
            None => t!("find.running"),
            Some(Outcome::Limited) => t!("find.limited", count = format_integer(LIMIT as u64)),
            Some(_) => t!("find.finished"),
        };
        Some(format!("{count} \u{b7} {state}"))
    }

    /// The name of a match, with what was searched highlighted.
    pub(super) fn found_name(&self, entry: &Entry, cx: &App) -> Option<AnyElement> {
        let find = self.tab().find.as_ref()?;
        let positions = positions(&entry.name, &find.text);
        Some(highlighted(&entry.name, &positions, cx))
    }

    /// The folder of a match, from where the search looks.
    pub(super) fn found_folder(&self, entry: &Entry) -> String {
        let Some((find, folder)) = self.tab().find.as_ref().zip(entry.path.parent()) else {
            return String::new();
        };
        let root = find.root();
        match folder.strip_prefix(&root) {
            Ok(inside) if inside.as_os_str().is_empty() => crumbs::name_of(&root),
            Ok(inside) => inside
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join(" \u{203a} "),
            Err(_) => folder.display().to_string(),
        }
    }

    /// Whether what was searched has an answer: nothing found, or nothing typed yet.
    pub(super) fn find_empty(&self) -> Option<(IconName, String, String)> {
        let find = self.tab().find.as_ref()?;
        let (title, detail) = match (find.text.trim().is_empty(), find.outcome) {
            (true, _) => (t!("find.start"), t!("find.start_detail")),
            (false, None) => (t!("find.running_title"), t!("find.running_detail")),
            (false, Some(_)) => (t!("find.nothing"), t!("find.nothing_detail")),
        };
        Some((IconName::Search, title.into_owned(), detail.into_owned()))
    }
}
