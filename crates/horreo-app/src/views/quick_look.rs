//! Quick look: the selected item over the window with the space bar, and the arrows for the
//! others.

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_ui::components::{
    CloseButton, ModalPlacement, SecondaryButton, framed_dialog, modal_hints,
};

use crate::state::format;
use crate::theme::PaletteExt;
use crate::theme::metrics::{QUICK_LOOK_HEIGHT, QUICK_LOOK_WIDTH};

use super::root::AppView;

/// The header and the hints around the item.
const FRAME: f32 = 46.0 + 38.0;
const PADDING: f32 = 20.0;

impl AppView {
    pub(super) fn quick_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab().state.selection.is_empty() {
            return;
        }
        let (view, focus) = (cx.entity(), cx.focus_handle());
        let keys = focus.clone();
        window.open_dialog(cx, move |dialog, window, _| {
            let (view, keys) = (view.clone(), keys.clone());
            let size = window.viewport_size();
            let height = QUICK_LOOK_HEIGHT.min(f32::from(size.height) - 80.0);
            let width = QUICK_LOOK_WIDTH.min(f32::from(size.width) - 80.0);
            framed_dialog(
                dialog,
                width,
                Some(height),
                ModalPlacement::Centered,
                window,
                move |_, cx| {
                    view.update(cx, |view, cx| {
                        view.render_quick_look(&keys, width, height, cx)
                    })
                },
            )
        });
        window.defer(cx, move |window, cx| focus.focus(window, cx));
    }

    fn render_quick_look(
        &mut self,
        focus: &FocusHandle,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette();
        let rows = self.tab().state.rows();
        let entry = self
            .tab()
            .state
            .cursor()
            .and_then(|index| rows.get(index))
            .map(|row| row.entry.clone());
        // Deleted meanwhile.
        let Some(entry) = entry else {
            return div().into_any_element();
        };
        let item = self.render_preview(
            &entry,
            width - 2.0 * PADDING,
            height - FRAME - 2.0 * PADDING,
            cx,
        );
        let dimensions = self
            .preview(&entry, cx)
            .dimensions
            .map(|(width, height)| format!("{width} x {height}"));
        let size = entry.size.map(format::bytes);
        let about: Vec<String> = dimensions.into_iter().chain(size).collect();
        let file = entry.path.clone();
        v_flex()
            .size_full()
            .track_focus(focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let step = match event.keystroke.key.as_str() {
                    "left" | "up" => -1,
                    "right" | "down" => 1,
                    "space" => {
                        cx.stop_propagation();
                        window.close_dialog(cx);
                        return;
                    }
                    "enter" => {
                        cx.stop_propagation();
                        window.close_dialog(cx);
                        this.open_selected(window, cx);
                        return;
                    }
                    _ => return,
                };
                cx.stop_propagation();
                this.tab_mut().state.move_cursor(step, false);
                this.scroll_to_cursor();
                cx.notify();
            }))
            .child(
                h_flex()
                    .flex_none()
                    .h(px(46.0))
                    .pl(px(12.0))
                    .pr(px(10.0))
                    .gap(px(10.0))
                    .items_center()
                    .border_b_1()
                    .border_color(palette.border)
                    .child(CloseButton::new("quick-look-close"))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(entry.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(palette.fg_muted)
                            .child(about.join(", ")),
                    )
                    .when(!entry.is_folder(), |row| {
                        row.child(
                            SecondaryButton::new("quick-look-open", t!("action.open"))
                                .icon(IconName::ExternalLink)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    window.close_dialog(cx);
                                    this.open_file(file.clone(), window, cx);
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(item),
            )
            .child(modal_hints(
                [
                    (
                        t!("key.space").into_owned(),
                        t!("quick_look.close").into_owned(),
                    ),
                    (
                        "\u{2190} \u{2192}".to_string(),
                        t!("quick_look.step").into_owned(),
                    ),
                    (
                        t!("key.enter").into_owned(),
                        t!("quick_look.open").into_owned(),
                    ),
                ],
                cx,
            ))
            .into_any_element()
    }
}
