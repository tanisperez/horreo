//! The properties of the selected items, or of the folder shown. The size of the folders is
//! counted while it is open.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::Entry;
use horreo_fs::details::{self, Details};
use horreo_fs::{Control, list};
use rust_i18n::t;
use telaio_app::number::format_integer;
use telaio_ui::components::{
    ModalPlacement, PrimaryButton, framed_dialog, modal_body, modal_footer, modal_header,
};

use crate::state::format;
use crate::state::locale::plural;
use crate::theme::PaletteExt;
use crate::theme::metrics::{CONFLICT_ICON, PROPERTIES_WIDTH};

use super::item_icon::item_icon;
use super::opener::Opener;
use super::preview::fact;
use super::root::AppView;

/// What the dialog shows, and the count that runs behind.
struct Properties {
    entries: Vec<Arc<Entry>>,
    location: String,
    details: Option<Details>,
    /// The bytes and the files, once counted.
    total: Option<(u64, u64)>,
    control: Arc<Control>,
    /// What opens it, for a single file.
    opener: Option<Entity<Opener>>,
}

impl Drop for Properties {
    /// Closing the dialog stops the count.
    fn drop(&mut self) {
        self.control.cancel();
    }
}

impl AppView {
    pub(super) fn show_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.tab().state.selected_entries();
        if !entries.is_empty() {
            self.open_properties(entries, window, cx);
            return;
        }
        let Some(folder) = self.tab().state.place().folder().map(PathBuf::from) else {
            return;
        };
        let read = cx.background_spawn(async move { list::read_entry(&folder) });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(entry) = read.await {
                let _ = this.update_in(cx, |view, window, cx| {
                    view.open_properties(vec![Arc::new(entry)], window, cx);
                });
            }
        })
        .detach();
    }

    fn open_properties(
        &mut self,
        entries: Vec<Arc<Entry>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let control = Arc::new(Control::default());
        let paths: Vec<PathBuf> = entries.iter().map(|entry| entry.path.clone()).collect();
        let location = paths
            .first()
            .and_then(|path| path.parent())
            .map(|folder| folder.display().to_string())
            .unwrap_or_default();
        let single = entries.len() == 1;
        let opener = match entries.as_slice() {
            [entry] if !entry.is_folder() => Opener::new(entry.path.clone(), window, cx),
            _ => None,
        };
        let counting = control.clone();
        let properties = cx.new(|cx: &mut Context<Properties>| {
            let read = cx.background_spawn(async move {
                let details = match single {
                    true => details::read(&paths[0]).ok(),
                    false => None,
                };
                let total = paths.iter().fold((0, 0), |sum, path| {
                    let (bytes, files) = details::total(path, &counting);
                    (sum.0 + bytes, sum.1 + files)
                });
                (details, total)
            });
            cx.spawn(async move |this, cx| {
                let (details, total) = read.await;
                let _ = this.update(cx, |properties, cx| {
                    properties.details = details;
                    properties.total = Some(total);
                    cx.notify();
                });
            })
            .detach();
            Properties {
                entries,
                location,
                details: None,
                total: None,
                control,
                opener,
            }
        });
        if let Some(opener) = properties.read(cx).opener.clone() {
            cx.observe_in(&opener, window, |_, _, window, _| window.refresh())
                .detach();
        }
        // The dialog redraws with its window, so it follows the count.
        cx.observe_in(&properties, window, |_, _, window, _| window.refresh())
            .detach();
        let style = self.icon_style(CONFLICT_ICON, cx);
        let glyph = properties
            .read(cx)
            .entries
            .first()
            .and_then(|entry| self.glyph(&entry.path));
        window.open_dialog(cx, move |dialog, window, _| {
            let (properties, style) = (properties.clone(), style.clone());
            framed_dialog(
                dialog.on_ok(|_, _, _| true),
                PROPERTIES_WIDTH,
                None,
                ModalPlacement::DEFAULT,
                window,
                move |_, cx| {
                    let palette = cx.palette();
                    let state = properties.read(cx);
                    let Some(first) = state.entries.first() else {
                        return div().into_any_element();
                    };
                    let (name, kind) = match state.entries.len() {
                        1 => (first.name.clone(), format::kind(first)),
                        count => (format::items(count), String::new()),
                    };
                    v_flex()
                        .child(modal_header(t!("action.properties"), cx))
                        .child(
                            modal_body()
                                .child(
                                    h_flex()
                                        .gap(px(14.0))
                                        .child(item_icon(first, glyph, None, &style))
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(name),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .text_color(palette.fg_muted)
                                                        .child(kind),
                                                ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .gap(px(6.0))
                                        .pt(px(14.0))
                                        .border_t_1()
                                        .border_color(palette.border)
                                        .children(
                                            rows(state)
                                                .into_iter()
                                                .map(|(label, value)| fact(label, value, cx)),
                                        ),
                                )
                                .children(state.opener.clone().map(|opener| {
                                    div()
                                        .pt(px(14.0))
                                        .border_t_1()
                                        .border_color(palette.border)
                                        .child(opener)
                                })),
                        )
                        .child(
                            modal_footer(cx).child(
                                PrimaryButton::new("properties-close", t!("common.close"))
                                    .autofocus()
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            ),
                        )
                        .into_any_element()
                },
            )
        });
    }
}

fn rows(state: &Properties) -> Vec<(String, String)> {
    let mut rows = vec![(t!("fact.location").into_owned(), state.location.clone())];
    let folders = state.entries.iter().any(|entry| entry.is_folder());
    rows.push((
        t!("fact.size").into_owned(),
        match state.total {
            None => t!("fact.counting").into_owned(),
            Some((bytes, files)) => {
                let exact = t!("fact.bytes", count = format_integer(bytes));
                let mut text = format!("{} ({exact})", format::bytes(bytes));
                if folders {
                    text = format!("{text}, {}", plural("fact.files", files as usize));
                }
                text
            }
        },
    ));
    if let [entry] = state.entries.as_slice() {
        if let Some(created) = state.details.as_ref().and_then(|details| details.created) {
            let created = format::full_date(Some(created));
            rows.push((t!("fact.created").into_owned(), created));
        }
        rows.push((
            t!("fact.modified").into_owned(),
            format::full_date(entry.modified),
        ));
        if let Some(details) = &state.details {
            let access = match details.writable {
                true => t!("fact.read_write"),
                false => t!("fact.read_only"),
            };
            let text = match &details.mode {
                Some(mode) => format!("{access} ({mode})"),
                None => access.into_owned(),
            };
            rows.push((t!("fact.permissions").into_owned(), text));
        }
    }
    rows
}
