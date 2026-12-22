//! What the selected item looks like, for the columns, the gallery and Quick look: its picture or
//! the start of its text, and its details. One item is kept at a time, read in the background.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::{Entry, FileKind};
use horreo_fs::details::{self, Details};
use rust_i18n::t;
use telaio_ui::components::SecondaryButton;

use crate::actions::{OpenItem, ShowProperties};
use crate::state::format;
use crate::state::place::Place;
use crate::theme::PaletteExt;
use crate::theme::metrics::{PREVIEW_ICON, PREVIEW_LABEL_WIDTH, RADIUS_MD};

use super::item_icon::item_icon;
use super::root::AppView;
use super::thumbnails::{MAX_BYTES, shrink, to_render};

/// The side of the picture: the whole of Quick look on a screen at 200%.
const SIDE: u32 = 1640;

/// The item in preview.
pub struct Preview {
    path: PathBuf,
    modified: Option<SystemTime>,
    pub content: Content,
    pub dimensions: Option<(u32, u32)>,
    pub details: Details,
}

pub enum Content {
    /// Being read, or nothing better than its icon.
    Icon,
    Picture(Arc<RenderImage>),
    Text(SharedString),
}

/// What the background reads.
struct Read {
    picture: Option<Arc<RenderImage>>,
    text: Option<String>,
    dimensions: Option<(u32, u32)>,
    details: Details,
}

impl AppView {
    /// The preview of `entry`, asking for it when it is another item than the last time.
    pub(super) fn preview(&mut self, entry: &Entry, cx: &mut Context<Self>) -> &Preview {
        let fresh = self.preview.as_ref().is_some_and(|preview| {
            preview.path == entry.path && preview.modified == entry.modified
        });
        if !fresh {
            self.read_preview(entry, cx);
        }
        self.preview.get_or_insert_with(|| Preview::new(entry))
    }

    fn read_preview(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        let last = self.preview.replace(Preview::new(entry));
        if let Some(Preview {
            content: Content::Picture(picture),
            ..
        }) = last
        {
            cx.defer(move |cx| cx.drop_image(picture, None));
        }
        let (path, kind, size) = (entry.path.clone(), entry.file_kind(), entry.size);
        let (key, modified) = (entry.path.clone(), entry.modified);
        let read = cx.background_spawn(async move { read(&path, kind, size.unwrap_or(0)) });
        // Kept in the field: another item drops the task of the one before.
        self.preview_task = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |view, cx| {
                if let Some(preview) = &mut view.preview
                    && preview.path == key
                    && preview.modified == modified
                {
                    preview.dimensions = read.dimensions;
                    preview.details = read.details;
                    preview.content = match (read.picture, read.text) {
                        (Some(picture), _) => Content::Picture(picture),
                        (None, Some(text)) => Content::Text(text.into()),
                        (None, None) => Content::Icon,
                    };
                    cx.notify();
                }
            });
        }));
    }

    /// The item as large as it fits: its picture, its text or its icon.
    pub(super) fn render_preview(
        &mut self,
        entry: &Entry,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette();
        let mono = cx.theme().mono_font_family.clone();
        let icon = PREVIEW_ICON.min(height * 0.8);
        let style = self.icon_style(icon, cx);
        let glyph = self.glyph(&entry.path);
        // The thumbnail is already there: it shows until the large one comes.
        let small = self.thumbnail(entry, cx);
        match &self.preview(entry, cx).content {
            Content::Picture(picture) => {
                let pixels = picture.size(0);
                let (w, h) = (pixels.width.0.max(1) as f32, pixels.height.0.max(1) as f32);
                let scale = (width / w).min(height / h).min(1.0);
                img(picture.clone())
                    .flex_none()
                    .w(px(w * scale))
                    .h(px(h * scale))
                    .rounded(px(RADIUS_MD))
                    .into_any_element()
            }
            Content::Text(text) => div()
                .id("preview-text")
                .w(px(width))
                .h(px(height))
                .overflow_y_scroll()
                .p(px(14.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(palette.border)
                .bg(palette.surface)
                .font_family(mono)
                .text_size(px(11.5))
                .line_height(px(17.0))
                .text_color(palette.fg)
                .child(text.clone())
                .into_any_element(),
            Content::Icon if horreo_core::entry::extension(&entry.path) == "svg" => {
                img(entry.path.clone())
                    .w(px(width))
                    .h(px(height))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            }
            Content::Icon => item_icon(entry, glyph, small, &style).into_any_element(),
        }
    }

    /// The name, the details and the buttons of an item.
    pub(super) fn render_facts(&mut self, entry: &Entry, cx: &mut Context<Self>) -> Div {
        let palette = cx.palette();
        let trash = *self.tab().state.place() == Place::Trash;
        let facts = self.facts(entry, cx);
        let kind = match entry.size {
            Some(size) => format!("{}, {}", format::kind(entry), format::bytes(size)),
            None => format::kind(entry),
        };
        v_flex()
            .gap(px(16.0))
            .child(
                v_flex()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(entry.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(palette.fg_muted)
                            .child(kind),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(4.0))
                    .pt(px(14.0))
                    .border_t_1()
                    .border_color(palette.border)
                    .children(
                        facts
                            .into_iter()
                            .map(|(label, value)| fact(label, value, cx)),
                    ),
            )
            .when(!trash, |column| {
                column.child(
                    h_flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            SecondaryButton::new("preview-open", t!("action.open"))
                                .icon(IconName::ExternalLink)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.focus.focus(window, cx);
                                    window.dispatch_action(Box::new(OpenItem), cx);
                                })),
                        )
                        .child(
                            SecondaryButton::new("preview-properties", t!("action.properties"))
                                .icon(IconName::Info)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.focus.focus(window, cx);
                                    window.dispatch_action(Box::new(ShowProperties), cx);
                                })),
                        ),
                )
            })
    }

    /// The rows of details that are known.
    pub(super) fn facts(&mut self, entry: &Entry, cx: &mut Context<Self>) -> Vec<(String, String)> {
        let modified = entry.modified;
        let preview = self.preview(entry, cx);
        let mut facts = Vec::new();
        if preview.details.created.is_some() {
            let created = format::full_date(preview.details.created);
            facts.push((t!("fact.created").into_owned(), created));
        }
        facts.push((
            t!("fact.modified").into_owned(),
            format::full_date(modified),
        ));
        if let Some((width, height)) = preview.dimensions {
            let size = format!("{width} x {height}");
            facts.push((t!("fact.dimensions").into_owned(), size));
        }
        let access = match preview.details.writable {
            true => t!("fact.read_write"),
            false => t!("fact.read_only"),
        };
        facts.push((t!("fact.permissions").into_owned(), access.into_owned()));
        facts
    }
}

impl Preview {
    fn new(entry: &Entry) -> Self {
        Self {
            path: entry.path.clone(),
            modified: entry.modified,
            content: Content::Icon,
            dimensions: None,
            details: Details {
                writable: true,
                ..Details::default()
            },
        }
    }
}

/// One row of details.
pub(super) fn fact(label: String, value: String, cx: &App) -> Div {
    h_flex()
        .items_start()
        .gap(px(12.0))
        .text_size(px(12.0))
        .line_height(px(18.0))
        .child(
            div()
                .flex_none()
                .w(px(PREVIEW_LABEL_WIDTH))
                .text_color(cx.palette().fg_muted)
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(value))
}

/// Blocking.
fn read(path: &std::path::Path, kind: FileKind, size: u64) -> Read {
    let is_picture = kind == FileKind::Image && size <= MAX_BYTES;
    let dimensions = match is_picture {
        true => image::image_dimensions(path).ok(),
        false => None,
    };
    let picture = match dimensions {
        Some(_) => shrink(path, SIDE).ok().map(to_render),
        None => None,
    };
    let text = match kind {
        FileKind::Text | FileKind::Code => details::text_start(path).ok().flatten(),
        _ => None,
    };
    Read {
        picture,
        text,
        dimensions,
        details: details::read(path).unwrap_or_default(),
    }
}
