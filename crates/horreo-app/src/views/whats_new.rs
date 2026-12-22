//! What's new: telaio's view of the notes of this version, in a dialog, since the tabs are for
//! folders.

use gpui_kit::component::WindowExt as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_app::whats_new::{WhatsNewEvent, WhatsNewView};
use telaio_ui::components::{ModalPlacement, framed_dialog, modal_header};

use crate::state::whats_new::NOTES;
use crate::theme::metrics::{WHATS_NEW_HEIGHT, WHATS_NEW_WIDTH};

use super::root::AppView;

impl AppView {
    pub(super) fn open_whats_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.settings.show_whats_new;
        let view = cx.new(|cx| WhatsNewView::new(&horreo_cli::IDENTITY, NOTES, show, cx));
        cx.subscribe(&view, |this, view, event, cx| match event {
            WhatsNewEvent::ShowAfterUpdate(on) => {
                this.settings.show_whats_new = *on;
                view.update(cx, |view, cx| view.set_show_after_update(*on, cx));
                this.save_settings(cx);
            }
        })
        .detach();
        window.open_dialog(cx, move |dialog, window, _| {
            let view = view.clone();
            let height = WHATS_NEW_HEIGHT.min(f32::from(window.viewport_size().height) - 80.0);
            framed_dialog(
                dialog,
                WHATS_NEW_WIDTH,
                Some(height),
                ModalPlacement::Centered,
                window,
                move |_, cx| {
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(modal_header(WhatsNewView::tab_title(), cx))
                        .child(div().flex_1().min_h_0().child(view.clone()))
                        .into_any_element()
                },
            )
        });
    }
}
