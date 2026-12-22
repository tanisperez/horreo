//! Dragging files: between folders, onto the side bar, and from and to other applications.

use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::Entry;

use crate::state::locale::plural;
use crate::theme::PaletteExt;
use crate::theme::metrics::RADIUS_SM;

use super::root::AppView;

/// The items being dragged, which are the selected ones when the drag starts.
#[derive(Clone)]
pub struct DraggedItems {
    /// The one under the pointer.
    path: PathBuf,
    name: SharedString,
}

/// The label under the pointer.
struct DragLabel(SharedString);

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        h_flex()
            .gap(px(6.0))
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(RADIUS_SM))
            .bg(palette.raised)
            .border_1()
            .border_color(palette.border_strong)
            .text_color(palette.fg)
            .text_size(px(12.0))
            .child(Icon::new(IconName::Copy).with_size(px(13.0)))
            .child(self.0.clone())
    }
}

impl AppView {
    /// Lets an item be dragged, also out of the window.
    pub(super) fn draggable(
        &self,
        element: Stateful<Div>,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (start, leave) = (cx.weak_entity(), cx.weak_entity());
        let dragged = DraggedItems {
            path: entry.path.clone(),
            name: entry.name.clone().into(),
        };
        element
            .on_drag(dragged, move |dragged, _, _, cx| {
                let count = start
                    .update(cx, |view, _| {
                        let mut paths = view.tab().state.selected_paths();
                        if !paths.contains(&dragged.path) {
                            paths = vec![dragged.path.clone()];
                        }
                        view.dragging = paths;
                        view.dragging.len()
                    })
                    .unwrap_or(1);
                let label = match count {
                    1 => dragged.name.clone(),
                    count => plural("status.items", count).into(),
                };
                cx.new(|_| DragLabel(label))
            })
            .external_drag_payload(move |_: &DraggedItems, _, cx| {
                let view = leave.upgrade()?;
                let state = view.read(cx);
                let tab = &state.tab().state;
                let rows = tab.rows();
                let files = state.dragging.iter().map(|path| {
                    let folder = tab
                        .index_of(path)
                        .is_some_and(|index| rows[index].entry.is_folder());
                    (path.clone(), folder)
                });
                Some(ExternalDragPayload::Files(FileDragPaths::new(files)))
            })
    }

    /// Takes what is dropped on an element into `folder`, lighting it meanwhile.
    pub(super) fn drop_target(
        &self,
        element: Stateful<Div>,
        folder: &Path,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let accent = cx.palette().accent_subtle;
        let (inside, outside) = (folder.to_path_buf(), folder.to_path_buf());
        let target = folder.to_path_buf();
        element
            .drag_over::<DraggedItems>(move |style, dragged, _, _| {
                // Dropping it here would do nothing: it is this folder, or already in it.
                match dragged.path == target || dragged.path.parent() == Some(&target) {
                    true => style,
                    false => style.bg(accent),
                }
            })
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(accent))
            .on_drop(cx.listener(move |this, _: &DraggedItems, window, cx| {
                cx.stop_propagation();
                let paths = std::mem::take(&mut this.dragging);
                this.drop_into(paths, inside.clone(), window, cx);
            }))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                cx.stop_propagation();
                this.drop_into(paths.paths().to_vec(), outside.clone(), window, cx);
            }))
    }
}
