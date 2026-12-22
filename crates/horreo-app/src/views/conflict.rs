//! The question of a name already taken: both files side by side, and what to do.

use std::sync::mpsc::Sender;

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::crumbs::name_of;
use horreo_core::{Entry, EntryKind};
use horreo_fs::transfer::Side;
use horreo_fs::{Choice, Conflict};
use rust_i18n::t;
use telaio_ui::components::{
    DangerButton, GhostButton, ModalPlacement, PrimaryButton, framed_dialog, labelled_checkbox,
    modal_body, modal_footer, modal_header_with_icon,
};

use crate::state::format;
use crate::state::place::Place;
use crate::theme::metrics::{CONFLICT_WIDTH, RADIUS_MD};
use crate::theme::{Palette, PaletteExt};

use super::item_icon::{IconStyle, item_icon};
use super::transfers::Answer;

struct Question {
    conflict: Conflict,
    moving: bool,
    /// Whether the answer is for the next conflicts too.
    all: bool,
    reply: Sender<Answer>,
    style: IconStyle,
}

/// Asks about `conflict`. Closing the dialog drops `reply`, which cancels the job.
pub(super) fn open(
    conflict: Conflict,
    moving: bool,
    reply: Sender<Answer>,
    style: IconStyle,
    window: &mut Window,
    cx: &mut App,
) {
    let question = cx.new(|_| Question {
        conflict,
        moving,
        all: false,
        reply,
        style,
    });
    window.open_dialog(cx, move |dialog, window, _| {
        let ok = question.clone();
        let content = question.clone();
        framed_dialog(
            dialog.overlay_closable(false).on_ok(move |_, _, cx| {
                answer(&ok, Choice::KeepBoth, cx);
                true
            }),
            CONFLICT_WIDTH,
            None,
            ModalPlacement::DEFAULT,
            window,
            move |_, cx| render(&content, cx),
        )
    });
}

fn answer(question: &Entity<Question>, choice: Choice, cx: &App) {
    let question = question.read(cx);
    let _ = question.reply.send(Some((choice, question.all)));
}

fn render(question: &Entity<Question>, cx: &mut App) -> AnyElement {
    let palette = cx.palette();
    let state = question.read(cx);
    let conflict = &state.conflict;
    let folder = conflict
        .existing
        .path
        .parent()
        .map(|folder| Place::Folder(folder.to_path_buf()).name())
        .unwrap_or_default();
    let newer = |a: &Side, b: &Side| match (a.modified, b.modified) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    };
    let (source, existing) = (&conflict.source, &conflict.existing);
    let source_label = match state.moving {
        true => t!("conflict.moving"),
        false => t!("conflict.copying"),
    };
    let button = |choice: Choice| {
        let question = question.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            answer(&question, choice, cx);
            window.close_dialog(cx);
        }
    };
    let toggle = question.clone();
    v_flex()
        .child(modal_header_with_icon(
            IconName::TriangleAlert,
            palette.warning,
            t!("conflict.title", name = name_of(&existing.path)),
            cx,
        ))
        .child(
            modal_body()
                .child(
                    div()
                        .text_color(palette.fg_muted)
                        .child(t!("conflict.text", folder = folder)),
                )
                .child(
                    h_flex()
                        .items_stretch()
                        .gap(px(12.0))
                        .child(card(
                            source_label.into(),
                            source,
                            newer(source, existing),
                            &state.style,
                            &palette,
                        ))
                        .child(card(
                            t!("conflict.existing").into(),
                            existing,
                            newer(existing, source),
                            &state.style,
                            &palette,
                        )),
                )
                .child(
                    labelled_checkbox("conflict-all", state.all, t!("conflict.all"), &palette)
                        .on_change(move |checked, _, cx| {
                            toggle.update(cx, |question, cx| {
                                question.all = *checked;
                                cx.notify();
                            });
                        }),
                ),
        )
        .child(
            modal_footer(cx)
                .child(
                    GhostButton::new("conflict-skip", t!("conflict.skip"))
                        .on_click(button(Choice::Skip)),
                )
                .child(div().flex_1())
                .when(conflict.can_replace(), |footer| {
                    footer.child(
                        DangerButton::new("conflict-replace", t!("conflict.replace"))
                            .on_click(button(Choice::Replace)),
                    )
                })
                .child(
                    PrimaryButton::new("conflict-keep", t!("conflict.keep_both"))
                        .autofocus()
                        .on_click(button(Choice::KeepBoth)),
                ),
        )
        .into_any_element()
}

/// One of the two files.
fn card(
    label: SharedString,
    side: &Side,
    newer: bool,
    style: &IconStyle,
    palette: &Palette,
) -> impl IntoElement {
    let entry = Entry {
        name: name_of(&side.path),
        path: side.path.clone(),
        kind: match side.folder {
            true => EntryKind::Folder,
            false => EntryKind::File,
        },
        size: Some(side.size),
        modified: side.modified,
        hidden: false,
        symlink: false,
    };
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(10.0))
        .p(px(12.0))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(palette.border)
        .bg(palette.surface)
        .child(
            div()
                .text_size(px(12.0))
                .text_color(palette.fg_muted)
                .child(label),
        )
        .child(
            h_flex()
                .gap(px(12.0))
                .child(item_icon(&entry, None, None, style))
                .child(
                    v_flex()
                        .min_w_0()
                        .gap(px(2.0))
                        .text_size(px(12.0))
                        .text_color(palette.fg_muted)
                        .when(!side.folder, |column| {
                            column.child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(palette.fg)
                                    .child(format::bytes(side.size)),
                            )
                        })
                        .child(format::full_date(side.modified))
                        .when(newer, |column| {
                            column.child(
                                div()
                                    .text_color(palette.success)
                                    .child(t!("conflict.newer")),
                            )
                        }),
                ),
        )
}
