//! The title bar: the app, Back and Forward, the switcher with the place, the search box in the
//! middle of the window, the views and the actions of the folder.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::{SortKey, SortOrder, Sorting};
use rust_i18n::t;
use telaio_ui::components::{
    IconButton, MenuEntries, MenuItem, SegmentedControl, SegmentedItem, SwitcherAction,
    SwitcherEvent, SwitcherGroup, SwitcherLocation, WorkspaceSwitcher,
};

use crate::actions::*;
use crate::state::place::Place;
use crate::state::settings::ViewMode;
use crate::theme::metrics::{
    CHOOSER_PLACE_MAX, CHOOSER_SEARCH_MIN_WINDOW, LOGO_SIZE, RADIUS_MD, SEARCH_TRIGGER_HEIGHT,
    SEARCH_TRIGGER_MIN_WINDOW, SEARCH_TRIGGER_WIDTH, SWITCHER_NAME_MAX, TITLE_ACTIONS_GAP,
    TITLE_BAR_HEIGHT, TITLE_BUTTON, TITLE_BUTTON_ICON, TITLE_VIEWS_GAP,
};
use crate::theme::{Palette, PaletteExt};

use super::keys::{hint, with_hint};
use super::list::sort_label;
use super::logo::logo;
use super::root::AppView;

/// Between the parts of the bar.
const BAR_GAP: f32 = 4.0;

/// The ids of the actions of the switcher.
const COPY_PATH: &str = "copy-path";
const TERMINAL: &str = "terminal";
const NEW_TAB: &str = "new-tab";
const CONNECT: &str = "connect";

impl AppView {
    pub(super) fn render_title_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette();
        let wide = self.is_wide(window);
        let bar = telaio_app::window::title_bar(window, cx)
            .on_close_window(cx.listener(|this, _, window, cx| {
                if this.should_close(window, cx) {
                    window.remove_window();
                }
            }))
            .h(px(TITLE_BAR_HEIGHT))
            .child(
                h_flex()
                    .size_full()
                    .items_center()
                    .gap(px(BAR_GAP))
                    .map(|bar| match &self.chooser {
                        // Another program asks: what for matters more than who answers.
                        Some(chooser) => bar.child(
                            div()
                                .mr(px(TITLE_VIEWS_GAP))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(chooser.title()),
                        ),
                        None => bar
                            .child(logo(LOGO_SIZE))
                            .child(
                                div()
                                    .ml(px(4.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(horreo_cli::IDENTITY.name),
                            )
                            .child(
                                div()
                                    .w(px(1.0))
                                    .h(px(16.0))
                                    .ml(px(8.0))
                                    .mr(px(4.0))
                                    .bg(palette.border),
                            ),
                    })
                    .child(no_drag(self.render_history(cx)))
                    .child(no_drag(self.render_switcher(&palette, cx)))
                    .child(div().flex_1())
                    .children(self.render_update_button(cx).map(no_drag))
                    .children(self.render_transfers(cx).map(no_drag))
                    .when(!wide, |bar| {
                        bar.child(no_drag(
                            title_button("title-search", IconName::Search)
                                .tooltip(with_hint(t!("search.hint"), &OpenSearch, cx))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(OpenSearch), cx)
                                }),
                        ))
                    })
                    .child(no_drag(self.render_views(cx)))
                    .child(
                        h_flex()
                            .flex_none()
                            // The bar already leaves its own gap.
                            .ml(px(TITLE_VIEWS_GAP - BAR_GAP))
                            .gap(px(TITLE_ACTIONS_GAP))
                            .child(no_drag(self.render_sort(cx)))
                            .child(no_drag(
                                title_button("title-new-folder", IconName::FolderPlus)
                                    .tooltip(with_hint(t!("action.new_folder"), &NewFolder, cx))
                                    .disabled(self.tab().state.place().folder().is_none())
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(NewFolder), cx)
                                    }),
                            ))
                            .children(self.chooser.is_none().then(|| {
                                no_drag(
                                    title_button("title-settings", IconName::Settings)
                                        .tooltip(with_hint(t!("settings.title"), &OpenSettings, cx))
                                        .on_click(|_, window, cx| {
                                            window.dispatch_action(Box::new(OpenSettings), cx)
                                        }),
                                )
                            })),
                    )
                    .child(div().w(px(2.0))),
            );
        if !wide {
            return bar.into_any_element();
        }
        // Centered on the whole window: the bar lays its controls out beside the window buttons,
        // so centering inside it would be off by half their width.
        div()
            .relative()
            .w_full()
            .flex_none()
            .child(bar)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(match self.render_find_field(cx) {
                        Some(field) => no_drag(field).into_any_element(),
                        None => no_drag(render_search_trigger(&palette, cx)).into_any_element(),
                    }),
            )
            .into_any_element()
    }

    /// Whether the search box fits in the middle of the title bar.
    pub(super) fn is_wide(&self, window: &Window) -> bool {
        let least = match self.chooser {
            Some(_) => CHOOSER_SEARCH_MIN_WINDOW,
            None => SEARCH_TRIGGER_MIN_WINDOW,
        };
        f32::from(window.viewport_size().width) >= least
    }

    fn render_history(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = &self.tab().state;
        h_flex()
            .gap(px(2.0))
            .child(
                title_button("title-back", IconName::ChevronLeft)
                    .tooltip(with_hint(t!("action.back"), &GoBack, cx))
                    .disabled(!tab.can_go_back())
                    .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
            )
            .child(
                title_button("title-forward", IconName::ChevronRight)
                    .tooltip(with_hint(t!("action.forward"), &GoForward, cx))
                    .disabled(!tab.can_go_forward())
                    .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
            )
    }

    fn render_views(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.tab().state.view;
        let weak = cx.weak_entity();
        ViewMode::ALL
            .into_iter()
            .fold(SegmentedControl::new("views"), |control, view| {
                let weak = weak.clone();
                control.item(
                    SegmentedItem::new(view.label())
                        .icon(view_icon(view))
                        .icon_only(true)
                        .selected(view == current)
                        .on_click(move |_, cx| {
                            let _ = weak.update(cx, |this, cx| this.set_view(view, cx));
                        }),
                )
            })
    }

    /// The sort menu: the column, the direction and the hidden files.
    fn render_sort(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let weak = cx.weak_entity();
        let sorting = self.tab().state.sorting();
        let hidden = self.settings.show_hidden;
        Button::new("title-sort")
            .ghost()
            .size(px(TITLE_BUTTON))
            .rounded(px(RADIUS_MD - 2.0))
            .text_color(palette.fg_muted)
            .icon(Icon::new(IconName::ArrowUpDown).with_size(px(TITLE_BUTTON_ICON)))
            .tooltip(t!("sort.tooltip"))
            .dropdown_menu(move |menu, window, cx| {
                let set = |sorting: Sorting| {
                    let weak = weak.clone();
                    move |_: &mut Window, cx: &mut App| {
                        let _ = weak.update(cx, |this, cx| this.set_sorting(sorting, cx));
                    }
                };
                let mut entries = MenuEntries::new();
                for key in SortKey::ALL {
                    // The natural direction of the column, as a click on its header.
                    let next = match key == sorting.key {
                        true => sorting,
                        false => sorting.toggled(key),
                    };
                    entries = entries.item(
                        MenuItem::handler(sort_label(key), set(next)).checked(key == sorting.key),
                    );
                }
                entries = entries.separator();
                for (order, label) in [
                    (SortOrder::Ascending, t!("sort.ascending")),
                    (SortOrder::Descending, t!("sort.descending")),
                ] {
                    entries = entries.item(
                        MenuItem::handler(label, set(Sorting { order, ..sorting }))
                            .checked(order == sorting.order),
                    );
                }
                entries
                    .separator()
                    .item(
                        MenuItem::action(t!("action.show_hidden"), Box::new(ToggleHidden))
                            .checked(hidden),
                    )
                    .render(menu, window, cx)
            })
    }

    /// The place and telaio's popover with its path and the recent folders.
    fn render_switcher(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_switcher(cx);
        let place = self.tab().state.place();
        let name = self.place_name(place);
        let trigger = Button::new("switcher")
            .ghost()
            .h(px(TITLE_BUTTON))
            .px_2()
            .rounded(px(RADIUS_MD - 2.0))
            .text_color(palette.fg)
            .icon(
                Icon::new(self.place_icon(place))
                    .small()
                    .text_color(palette.fg_muted),
            )
            .child(
                div()
                    .max_w(px(match self.chooser {
                        Some(_) => CHOOSER_PLACE_MAX,
                        None => SWITCHER_NAME_MAX,
                    }))
                    .truncate()
                    .child(name.clone()),
            )
            .dropdown_caret(true)
            .tooltip_with_action(name, &OpenSwitcher, None);
        WorkspaceSwitcher::new("switcher-popover", &self.switcher).trigger(trigger)
    }

    /// Gives the switcher the place, the recents and the labels in the current language. It only
    /// repaints when something changed.
    fn sync_switcher(&self, cx: &mut App) {
        let folder = self.tab().state.place().folder().map(Path::to_path_buf);
        let action = |id, icon, label: String, action: &dyn Action, cx: &App| {
            SwitcherAction::new(id, icon, label, hint(action, cx).unwrap_or_default())
        };
        let location = folder.clone().map(|path| SwitcherLocation {
            heading: t!("switcher.location").into_owned().into(),
            path,
            actions: vec![
                action(
                    COPY_PATH,
                    IconName::Copy,
                    t!("action.copy_path").into_owned(),
                    &CopyPath,
                    cx,
                ),
                action(
                    TERMINAL,
                    IconName::SquareTerminal,
                    t!("action.terminal").into_owned(),
                    &OpenTerminal,
                    cx,
                ),
            ],
        });
        let recents = self.recents.folders.clone();
        let groups = vec![SwitcherGroup::folders(
            t!("switcher.recents").into_owned(),
            recents,
        )];
        let footer = vec![
            action(
                NEW_TAB,
                IconName::Plus,
                t!("action.new_tab").into_owned(),
                &NewTab,
                cx,
            ),
            action(
                CONNECT,
                IconName::Server,
                t!("action.connect").into_owned(),
                &ConnectToServer,
                cx,
            ),
        ];
        self.switcher.update(cx, |switcher, cx| {
            switcher.set_placeholder(t!("switcher.placeholder").into_owned());
            switcher.set_current(folder, cx);
            switcher.set_location(location, cx);
            switcher.set_groups(groups, cx);
            switcher.set_footer(footer, cx);
        });
    }

    pub(super) fn switcher_event(
        &mut self,
        event: &SwitcherEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SwitcherEvent::Open(path) => self.go(Place::Folder(path.clone()), cx),
            SwitcherEvent::Forget(path) => {
                self.recents.remove(path);
                let recents = self.recents.clone();
                cx.background_spawn(async move { crate::state::recents::save(&recents) })
                    .detach();
                cx.notify();
            }
            SwitcherEvent::Action(id) => {
                let action: Box<dyn Action> = match id.as_ref() {
                    COPY_PATH => Box::new(CopyPath),
                    TERMINAL => Box::new(OpenTerminal),
                    NEW_TAB => Box::new(NewTab),
                    CONNECT => Box::new(ConnectToServer),
                    _ => return,
                };
                // The popover gives the focus back first.
                window.defer(cx, move |window, cx| window.dispatch_action(action, cx));
            }
        }
    }
}

fn title_button(id: &'static str, icon: IconName) -> IconButton {
    IconButton::new(id, icon)
        .box_size(TITLE_BUTTON)
        .icon_size(TITLE_BUTTON_ICON)
}

pub(super) fn view_icon(view: ViewMode) -> IconName {
    match view {
        ViewMode::Icons => IconName::LayoutGrid,
        ViewMode::List => IconName::List,
        ViewMode::Columns => IconName::Columns3,
        ViewMode::Gallery => IconName::GalleryThumbnails,
    }
}

/// The `group` of the search box, so its icon follows the box's hover.
const SEARCH_GROUP: &str = "title-search-box";

/// The search box of ted and Postino: hovered, an accent border with a soft glow.
fn render_search_trigger(palette: &Palette, cx: &App) -> impl IntoElement {
    let (accent, muted, ring) = (palette.accent, palette.fg_muted, palette.accent_subtle);
    let glow = |opacity: f32, blur: f32| {
        BoxShadow::new(px(0.0), px(0.0), accent.opacity(opacity)).blur_radius(px(blur))
    };
    let hovered = vec![glow(0.55, 5.0), glow(0.35, 15.0)];
    h_flex()
        .id("title-search-box")
        .group(SEARCH_GROUP)
        .w(px(SEARCH_TRIGGER_WIDTH))
        .h(px(SEARCH_TRIGGER_HEIGHT))
        .items_center()
        .gap_2()
        .px(px(10.0))
        .cursor_pointer()
        .rounded(px(RADIUS_MD - 1.0))
        .bg(palette.raised)
        .border_1()
        .border_color(palette.border_strong)
        .text_color(palette.fg_subtle)
        .hover(move |style| {
            style
                .border_color(accent)
                .text_color(muted)
                .shadow(hovered.clone())
        })
        .active(move |style| {
            style.border_color(accent).shadow(vec![
                BoxShadow::new(px(0.0), px(0.0), ring).spread_radius(px(3.0)),
            ])
        })
        .child(
            svg()
                .path(IconName::Search.path())
                .flex_none()
                .size_3p5()
                .text_color(palette.fg_subtle)
                .group_hover(SEARCH_GROUP, move |style| style.text_color(muted)),
        )
        .child(div().flex_1().truncate().child(t!("search.hint")))
        .children(hint(&OpenSearch, cx).map(|keys| {
            div()
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(px(11.0))
                .border_1()
                .border_color(palette.border_strong)
                .rounded(px(4.0))
                .px(px(4.0))
                .child(keys)
        }))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSearch), cx))
}

/// Wraps a control so the mouse reaches it: the whole bar is a window drag area, and on Windows
/// the system would take the clicks.
fn no_drag(control: impl IntoElement) -> impl IntoElement {
    div().flex_none().occlude().child(control)
}
