//! The tabs, which only show from the second one on: with one folder the window is that folder.

use gpui_kit::component::menu::PopupMenu;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_ui::components::{
    CloseScope, DocumentTab, DocumentTabs, IconButton, TabMenuTarget, close_targets,
    tab_close_items,
};

use gpui_kit::assets::IconName;

use crate::actions::{CloseTab, NewTab};
use crate::theme::PaletteExt;
use crate::theme::metrics::ICON_BUTTON_LG;

use super::keys::with_hint;
use super::root::AppView;

impl AppView {
    pub(super) fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let palette = cx.palette();
        // telaio's Close menu asks which tabs have unsaved changes: a folder never does.
        let clean = vec![false; self.tabs.len()];
        let reorder = weak.clone();
        let mut tabs = DocumentTabs::new("tabs").on_reorder(move |from, to, _, cx| {
            let _ = reorder.update(cx, |view, cx| view.move_tab(from, to, cx));
        });
        for (index, tab) in self.tabs.iter().enumerate() {
            let place = tab.state.place();
            let id = tab.state.id;
            let tooltip = match place.folder() {
                Some(path) => path.display().to_string(),
                None => place.name(),
            };
            let (select, close, menu) = (weak.clone(), weak.clone(), weak.clone());
            let target = TabMenuTarget::new(index, &clean);
            tabs = tabs.item(
                DocumentTab::new(place.name())
                    .icon(self.place_icon(place))
                    .icon_color(palette.fg_muted)
                    .selected(index == self.active)
                    .tooltip(tooltip)
                    .on_click(move |window, cx| {
                        let _ = select.update(cx, |view, cx| {
                            if let Some(index) = view.tab_index(id) {
                                view.activate_tab(index, window, cx);
                            }
                        });
                    })
                    .on_close(move |window, cx| {
                        let _ = close.update(cx, |view, cx| {
                            if let Some(index) = view.tab_index(id) {
                                view.close_tab(index, window, cx);
                            }
                        });
                    })
                    .context_menu(move |popup: PopupMenu, _, _| {
                        let menu = menu.clone();
                        tab_close_items(
                            popup,
                            &target,
                            Some(&CloseTab),
                            move |scope, window, cx| {
                                let _ = menu.update(cx, |view, cx| {
                                    view.close_scope(id, scope, window, cx);
                                });
                            },
                        )
                    }),
            );
        }
        tabs.suffix(
            IconButton::new("new-tab", IconName::Plus)
                .box_size(ICON_BUTTON_LG)
                .tooltip(with_hint(t!("action.new_tab"), &NewTab, cx))
                .on_click(cx.listener(|this, _, window, cx| this.new_tab(window, cx))),
        )
    }

    fn tab_index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.state.id == id)
    }

    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        let active = self.tab().state.id;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self.tab_index(active).unwrap_or(0);
        cx.notify();
    }

    fn close_scope(
        &mut self,
        id: u64,
        scope: CloseScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tab_index(id) else {
            return;
        };
        let clean = vec![false; self.tabs.len()];
        let ids: Vec<u64> = close_targets(&clean, index, scope)
            .into_iter()
            .map(|index| self.tabs[index].state.id)
            .collect();
        for id in ids {
            if let Some(index) = self.tab_index(id) {
                self.close_tab(index, window, cx);
            }
        }
    }
}
