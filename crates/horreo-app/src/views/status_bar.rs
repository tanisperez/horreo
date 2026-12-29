//! The status bar: the side bar toggle, the path as buttons, what is selected, the free space and
//! the size of the icons.

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::crumbs::{Crumb, crumbs};
use horreo_fs::places::volume_of;
use rust_i18n::t;
use telaio_app::window::WindowCorners as _;
use telaio_ui::components::{IconButton, Slider, SliderEvent, SliderState};

use crate::actions::ToggleSidebar;
use crate::state::format;
use crate::state::place::Place;
use crate::state::settings::{ICON_SIZE_RANGE, ICON_SIZE_STEP, ViewMode};
use crate::state::tab::Listing;
use crate::theme::PaletteExt;
use crate::theme::metrics::{
    RADIUS_SM, STATUS_BAR_HEIGHT, STATUS_CONTROL_HEIGHT, STATUS_SLIDER_WIDTH, STATUS_TOGGLE_HEIGHT,
};

use super::keys::with_hint;
use super::root::AppView;

/// Parts of the path shown before the first ones become a "...".
const MAX_CRUMBS: usize = 5;

impl AppView {
    pub(super) fn new_icon_slider(
        size: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SliderState> {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(*ICON_SIZE_RANGE.start())
                .max(*ICON_SIZE_RANGE.end())
                .step(ICON_SIZE_STEP)
                .default_value(size)
        });
        cx.subscribe_in(&slider, window, |this, _, event, _, cx| match event {
            SliderEvent::Change(value) => {
                this.settings.icon_size = value.end();
                cx.notify();
            }
            SliderEvent::Release(_) => this.save_settings(cx),
        })
        .detach();
        slider
    }

    pub(super) fn render_status_bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        let tab = &self.tab().state;
        let free = tab
            .place()
            .folder()
            .and_then(|folder| volume_of(folder, &self.volumes))
            .filter(|_| tab.place().folder().is_some_and(|path| !is_network(path)))
            .map(|volume| t!("status.free", size = format::bytes(volume.available)).into_owned());
        let summary = match (self.find_summary(), &tab.listing) {
            (Some(found), _) if tab.selection.is_empty() => found,
            (_, Listing::Ready) => std::iter::once(self.summary())
                .chain(free)
                .collect::<Vec<_>>()
                .join(" \u{b7} "),
            _ => String::new(),
        };
        h_flex()
            .flex_none()
            .h(px(STATUS_BAR_HEIGHT))
            .items_center()
            .gap(px(2.0))
            .pl(px(4.0))
            .pr(px(12.0))
            .bg(palette.chrome)
            .window_bottom_corners(window, cx)
            .border_t_1()
            .border_color(palette.border)
            .text_size(px(11.5))
            .text_color(palette.fg_muted)
            .child(
                IconButton::new("toggle-sidebar", IconName::PanelLeft)
                    .box_size(STATUS_TOGGLE_HEIGHT)
                    .icon_size(15.0)
                    .selected(self.settings.show_sidebar)
                    .tooltip(with_hint(t!("action.sidebar"), &ToggleSidebar, cx))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(1.0))
                    .h(px(14.0))
                    .mx(px(4.0))
                    .bg(palette.border),
            )
            .child(self.render_crumbs(cx))
            .child(h_flex().flex_none().gap(px(14.0)).child(summary).when(
                tab.view == ViewMode::Icons,
                |row| {
                    row.child(
                        h_flex()
                            .gap(px(7.0))
                            .child(Icon::new(IconName::Image).with_size(px(11.0)))
                            .child(
                                div().w(px(STATUS_SLIDER_WIDTH)).child(
                                    Slider::new(&self.icon_slider)
                                        .accessibility_label(t!("status.icon_size")),
                                ),
                            )
                            .child(Icon::new(IconName::Image).with_size(px(15.0))),
                    )
                },
            ))
            .into_any_element()
    }

    /// How many items there are, or how many are selected and their size.
    fn summary(&self) -> String {
        let tab = &self.tab().state;
        let total = tab.rows().len();
        let selected = tab.selection.len();
        if selected == 0 {
            return format::items(total);
        }
        let text = format::selected(selected, total);
        // The size of a folder is not known without reading it.
        let bytes = tab
            .rows()
            .iter()
            .filter(|row| tab.selection.contains(&row.entry.path))
            .try_fold(0, |bytes, row| match row.entry.is_folder() {
                true => None,
                false => Some(bytes + row.entry.size.unwrap_or(0)),
            });
        match bytes {
            None => text,
            Some(bytes) => format!("{text}, {}", format::bytes(bytes)),
        }
    }

    /// The parts of the path of the place, from the disk or the home folder that holds it.
    pub(super) fn place_crumbs(&self) -> Vec<Crumb> {
        let Some(folder) = self.tab().state.place().folder() else {
            return Vec::new();
        };
        let home = dirs::home_dir();
        // A share starts at its own folder, wherever the system mounts it.
        let share = folder
            .ancestors()
            .find(|path| crate::state::place::share_name(path).is_some());
        let roots = self
            .volumes
            .iter()
            .map(|volume| volume.mount_point.as_path())
            .chain(home.as_deref())
            .chain(share);
        crumbs(folder, roots)
    }

    fn render_crumbs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let place = self.tab().state.place();
        let mut parts = self.place_crumbs();
        let hidden = parts.len().saturating_sub(MAX_CRUMBS);
        // The root always stays: it says which disk this is.
        if hidden > 0 {
            parts.drain(1..=hidden);
        }
        let row = h_flex()
            .id("crumbs")
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap(px(2.0));
        if parts.is_empty() {
            return row.child(
                h_flex()
                    .px(px(5.0))
                    .gap(px(5.0))
                    .text_color(palette.fg)
                    .child(Icon::new(self.place_icon(place)).with_size(px(13.0)))
                    .child(self.place_name(place)),
            );
        }
        let last = parts.len() - 1;
        let mut row = row;
        for (index, crumb) in parts.into_iter().enumerate() {
            if index > 0 {
                row = row.child(
                    Icon::new(IconName::ChevronRight)
                        .flex_none()
                        .with_size(px(11.0))
                        .text_color(palette.fg_subtle),
                );
            }
            if index == 1 && hidden > 0 {
                row = row.child("...").child(
                    Icon::new(IconName::ChevronRight)
                        .flex_none()
                        .with_size(px(11.0))
                        .text_color(palette.fg_subtle),
                );
            }
            let target = Place::Folder(crumb.path.clone());
            let name = match self.volume_at(&crumb.path) {
                Some(volume) if crumb.root => super::sidebar::volume_name(volume),
                _ => self.place_name(&target),
            };
            let (hover, pressed) = (palette.hover, palette.pressed);
            row = row.child(
                h_flex()
                    .id(("crumb", index))
                    .min_w_0()
                    .h(px(STATUS_CONTROL_HEIGHT))
                    .px(px(5.0))
                    .gap(px(5.0))
                    .items_center()
                    .cursor_pointer()
                    .rounded(px(RADIUS_SM))
                    .when(index == last, |crumb| crumb.text_color(palette.fg))
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .child(
                        Icon::new(self.place_icon(&target))
                            .flex_none()
                            .with_size(px(13.0))
                            .text_color(palette.fg_muted),
                    )
                    .child(div().min_w_0().truncate().child(name))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go(target.clone(), cx);
                        this.focus.focus(window, cx);
                    })),
            );
        }
        row
    }
}

/// Whether a path is inside a share, whose free space is not the one of the disk it hangs from.
pub(super) fn is_network(path: &std::path::Path) -> bool {
    path.ancestors()
        .any(|path| crate::state::place::share_name(path).is_some())
}
