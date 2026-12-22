//! The pictures of the image files: read and shrunk in the background, only for what is on screen,
//! and kept in memory up to a limit.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use gpui_kit::*;
use horreo_core::{Entry, FileKind};
use image::{DynamicImage, Frame, ImageDecoder as _, ImageReader};

use super::root::AppView;

/// The side of a thumbnail: the largest icon on a screen at 150%.
const SIDE: u32 = 256;
/// Thumbnails in memory, some 250 KB each at most, besides the ones on screen.
const LIMIT: usize = 240;
/// Pictures read at the same time.
const WORKERS: usize = 4;
/// A larger file shows its page: reading it takes too long, above all from the network.
pub(super) const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// A picture that would need more memory than this is not read.
const MAX_MEMORY: u64 = 512 * 1024 * 1024;

/// A file as it was: one that changes gets a new thumbnail.
type Key = (PathBuf, Option<SystemTime>);

enum Thumbnail {
    /// Waiting for its turn or being read.
    Pending,
    Ready(Arc<RenderImage>),
    /// Not a picture after all.
    Failed,
}

/// The thumbnails of the window.
#[derive(Default)]
pub struct Thumbnails {
    kept: HashMap<Key, (Thumbnail, u64)>,
    /// The last one asked for goes first: it is on screen now.
    waiting: Vec<Key>,
    working: usize,
    /// The frames drawn so far.
    clock: u64,
}

impl Thumbnails {
    /// A new frame starts: what it does not ask for is no longer on screen.
    pub(super) fn next_frame(&mut self) {
        self.clock += 1;
    }

    fn on_screen(&self, used: u64) -> bool {
        seen_lately(used, self.clock)
    }
}

/// Whether something was drawn in this frame or the one before, which may be the last finished.
fn seen_lately(used: u64, clock: u64) -> bool {
    used + 1 >= clock
}

impl AppView {
    /// The thumbnail of an item, asking for it the first time.
    pub(super) fn thumbnail(
        &mut self,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let extension = entry.extension();
        if !FileKind::has_thumbnail(&extension)
            || extension == "svg"
            || entry.size.is_none_or(|size| size > MAX_BYTES)
        {
            return None;
        }
        let thumbnails = &mut self.thumbnails;
        let clock = thumbnails.clock;
        let key = (entry.path.clone(), entry.modified);
        if let Some((thumbnail, used)) = thumbnails.kept.get_mut(&key) {
            *used = clock;
            return match thumbnail {
                Thumbnail::Ready(picture) => Some(picture.clone()),
                Thumbnail::Pending | Thumbnail::Failed => None,
            };
        }
        thumbnails
            .kept
            .insert(key.clone(), (Thumbnail::Pending, clock));
        thumbnails.waiting.push(key);
        self.read_thumbnails(cx);
        None
    }

    fn read_thumbnails(&mut self, cx: &mut Context<Self>) {
        while self.thumbnails.working < WORKERS
            && let Some(key) = self.thumbnails.waiting.pop()
        {
            // Scrolled away before its turn: it is asked for again if it comes back.
            if self
                .thumbnails
                .kept
                .get(&key)
                .is_some_and(|(_, used)| !self.thumbnails.on_screen(*used))
            {
                self.thumbnails.kept.remove(&key);
                continue;
            }
            self.thumbnails.working += 1;
            let path = key.0.clone();
            let read = cx.background_spawn(async move { read(&path) });
            cx.spawn(async move |this, cx| {
                let result = read.await;
                let _ = this.update(cx, |view, cx| {
                    view.thumbnails.working -= 1;
                    let thumbnail = match result {
                        Ok(picture) => Thumbnail::Ready(picture),
                        Err(error) => {
                            log::debug!("a picture has no thumbnail: {error}");
                            Thumbnail::Failed
                        }
                    };
                    if let Some((kept, _)) = view.thumbnails.kept.get_mut(&key) {
                        *kept = thumbnail;
                    }
                    view.forget_thumbnails(cx);
                    view.read_thumbnails(cx);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Lets go of the ones not seen for longest, in memory and in the graphics card.
    fn forget_thumbnails(&mut self, cx: &mut Context<Self>) {
        let clock = self.thumbnails.clock;
        let kept = &mut self.thumbnails.kept;
        if kept.len() <= LIMIT {
            return;
        }
        let mut used: Vec<u64> = kept.values().map(|(_, used)| *used).collect();
        used.sort_unstable();
        // A quarter at once, so it does not run for every picture.
        let oldest = used[LIMIT / 4];
        let mut gone = Vec::new();
        kept.retain(|_, (thumbnail, used)| {
            let keep = *used > oldest
                || seen_lately(*used, clock)
                || matches!(thumbnail, Thumbnail::Pending);
            if !keep && let Thumbnail::Ready(picture) = thumbnail {
                gone.push(picture.clone());
            }
            keep
        });
        cx.defer(move |cx| {
            for picture in gone {
                cx.drop_image(picture, None);
            }
        });
    }
}

/// Reads a picture and shrinks it, turned as the camera was held.
fn read(path: &Path) -> io::Result<Arc<RenderImage>> {
    Ok(to_render(shrink(path, SIDE)?))
}

/// The picture of `path` at most `side` pixels wide and high.
pub(super) fn shrink(path: &Path, side: u32) -> io::Result<DynamicImage> {
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(io::Error::other)?;
    let orientation = decoder.orientation().map_err(io::Error::other)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(io::Error::other)?;
    if picture.width() > side || picture.height() > side {
        picture = picture.thumbnail(side, side);
    }
    picture.apply_orientation(orientation);
    Ok(picture)
}

pub(super) fn to_render(picture: DynamicImage) -> Arc<RenderImage> {
    let mut pixels = picture.into_rgba8();
    // gpui wants blue first.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{SIDE, shrink, to_render};

    #[test]
    fn a_picture_shrinks_and_keeps_its_shape() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        image::RgbaImage::from_pixel(1000, 500, image::Rgba([200, 10, 20, 255]))
            .save(&path)
            .unwrap();
        let small = shrink(&path, SIDE).unwrap();
        assert_eq!((small.width(), small.height()), (256, 128));
        let render = to_render(small);
        assert_eq!(render.as_bytes(0).unwrap()[..4], [20, 10, 200, 255]);
    }

    #[test]
    fn a_file_that_is_not_a_picture_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, "text").unwrap();
        assert!(shrink(&path, SIDE).is_err());
    }
}
