//! The drawing of an item at any size: a folder in the color of the theme, a picture, or a page
//! with its extension. The drawings are images, not gpui's one color `svg`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::{Entry, FileKind};
use horreo_fs::places::UserFolder;

use crate::theme::folder::{FolderColors, label_color};

/// A folder is 80 x 64 and a page 64 x 68, in the units of the design.
const FOLDER_RATIO: f32 = 64.0 / 80.0;
const PAGE_WIDTH: f32 = 0.86;
const PAGE_RATIO: f32 = 68.0 / 64.0;
/// Narrowest page that has room for its extension.
const LABEL_MIN_SIZE: f32 = 32.0;

/// The drawing of a folder, made once per color and shared, so gpui rasterizes each size once.
fn folder_image(colors: FolderColors) -> Arc<Image> {
    static IMAGES: LazyLock<Mutex<HashMap<FolderColors, Arc<Image>>>> =
        LazyLock::new(Mutex::default);
    let mut images = IMAGES.lock().unwrap_or_else(PoisonError::into_inner);
    images
        .entry(colors)
        .or_insert_with(|| {
            svg_image(format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 64"><path d="M4 12a6 6 0 0 1 6-6h18a6 6 0 0 1 4.6 2.2L36 12h34a6 6 0 0 1 6 6v36a6 6 0 0 1-6 6H10a6 6 0 0 1-6-6z" fill="{}"/><path d="M4 25a5 5 0 0 1 5-5h62a5 5 0 0 1 5 5v29a6 6 0 0 1-6 6H10a6 6 0 0 1-6-6z" fill="{}"/></svg>"#,
                colors.back, colors.front
            ))
        })
        .clone()
}

fn page_image() -> Arc<Image> {
    static IMAGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
        svg_image(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 68"><path d="M9 7a5 5 0 0 1 5-5h25l16 16v43a5 5 0 0 1-5 5H14a5 5 0 0 1-5-5z" fill="#f6f7f9" stroke="#c3c7d0" stroke-width="1.5"/><path d="M39 2v11a5 5 0 0 0 5 5h11z" fill="#d5d8e0"/><path d="M18 27h28M18 35h20" stroke="#dcdfe6" stroke-width="3" stroke-linecap="round"/></svg>"##
                .to_string(),
        )
    });
    IMAGE.clone()
}

fn svg_image(source: String) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, source.into_bytes()))
}

/// The symbol of a standard folder.
pub fn user_folder_icon(folder: UserFolder) -> IconName {
    match folder {
        UserFolder::Home => IconName::House,
        UserFolder::Desktop => IconName::Monitor,
        UserFolder::Documents => IconName::FileText,
        UserFolder::Downloads => IconName::Download,
        UserFolder::Pictures => IconName::Image,
        UserFolder::Music => IconName::Music,
        UserFolder::Videos => IconName::Film,
    }
}

/// What an icon needs besides its item.
#[derive(Clone)]
pub struct IconStyle {
    pub folder: FolderColors,
    /// The side of the square the icon fits in.
    pub size: f32,
}

/// A folder, with the symbol of a standard one on its front.
pub fn folder_icon(style: &IconStyle, glyph: Option<IconName>) -> Div {
    let height = style.size * FOLDER_RATIO;
    div()
        .relative()
        .flex_none()
        .w(px(style.size))
        .h(px(height))
        .child(img(folder_image(style.folder)).size_full())
        .when_some(
            glyph.filter(|_| style.size >= LABEL_MIN_SIZE),
            |icon, glyph| {
                icon.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(height * 0.38))
                        .flex()
                        .justify_center()
                        .child(
                            Icon::new(glyph)
                                .size(px(style.size * 0.34))
                                .text_color(rgb(style.folder.glyph)),
                        ),
                )
            },
        )
}

/// A page with the extension of the file, or a colored band when it is too small to read.
fn page_icon(size: f32, extension: &str, kind: FileKind) -> Div {
    let width = match size >= LABEL_MIN_SIZE {
        true => size * PAGE_WIDTH,
        false => size * 0.94,
    };
    let height = width * PAGE_RATIO;
    let color = rgb(label_color(kind));
    let page = div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .child(img(page_image()).size_full());
    if extension.is_empty() {
        return page;
    }
    if size < LABEL_MIN_SIZE {
        return page.child(
            div()
                .absolute()
                .left(px(width * 0.27))
                .right(px(width * 0.27))
                .bottom(px(height * 0.2))
                .h(px((height * 0.12).max(2.0)))
                .rounded(px(1.0))
                .bg(color),
        );
    }
    // A long extension would leave the page: `APPIMAGE` is `APPI`.
    let label: String = extension.chars().take(5).collect::<String>().to_uppercase();
    let shrink = if label.chars().count() > 4 { 0.82 } else { 1.0 };
    page.child(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(height * 0.13))
            .flex()
            .justify_center()
            .text_size(px(width * 0.2 * shrink))
            .line_height(px(width * 0.24))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .child(label),
    )
}

/// The icon of an item. `picture` is its thumbnail, once there is one.
pub fn item_icon(
    entry: &Entry,
    glyph: Option<IconName>,
    picture: Option<Arc<RenderImage>>,
    style: &IconStyle,
) -> Div {
    let icon = match (entry.is_folder(), picture) {
        (true, _) => folder_icon(style, glyph),
        (false, Some(picture)) => picture_icon(picture, style.size),
        (false, None) if is_drawing(&entry.path) => div().flex_none().size(px(style.size)).child(
            img(entry.path.clone())
                .size_full()
                .object_fit(ObjectFit::Contain),
        ),
        (false, None) => page_icon(style.size, &entry.extension(), entry.file_kind()),
    };
    icon.when(entry.hidden, |icon| icon.opacity(0.6))
}

/// gpui draws an SVG by itself, sharp at any size.
fn is_drawing(path: &Path) -> bool {
    horreo_core::entry::extension(path) == "svg"
}

fn picture_icon(picture: Arc<RenderImage>, size: f32) -> Div {
    let pixels = picture.size(0);
    let (width, height) = (pixels.width.0.max(1) as f32, pixels.height.0.max(1) as f32);
    let scale = (size / width).min(size * 0.88 / height).min(1.0);
    div().flex_none().child(
        img(picture)
            .w(px(width * scale))
            .h(px(height * scale))
            .rounded(px((size * 0.05).clamp(2.0, 6.0))),
    )
}
