// Gets at a clip's file: whole from the demo, piece by piece from Discord, and a little of it for a poster where Discord
// has none.
use std::sync::Arc;

use gpui_kit::RenderImage;
use image::{RgbaImage, imageops::thumbnail};
use tokio::{runtime::Handle, sync::Semaphore};

use crate::{
    cloud::{shared::SharedFile, stream},
    playback::{Failure, Playback, Source, still},
};

// A server that ignores ranges sends whole files; past this one isn't worth holding.
const MOST_WHOLE: u64 = 128 << 20;
// A poster is worth the file's index and first picture, no more, and only a few at a time.
const POSTER_BYTES: u64 = 4 << 20;
const POSTERS_AT_ONCE: usize = 2;
const POSTER_SIDE: u32 = 640;

fn source(url: &str, most_whole: u64, runtime: Handle) -> Result<Arc<Source>, Failure> {
    if let Some(path) = crate::clips::file_of(url) {
        return std::fs::read(path).map(|bytes| Source::memory(bytes.into())).map_err(|e| Failure::Other(e.to_string()));
    }
    match crate::discord::demo_media(url) {
        Some(bytes) => Ok(Source::memory(bytes)),
        None => Source::http(url, most_whole, runtime).map_err(Failure::Other),
    }
}

// A clip in someone's storage is played from there; its `url` is only the page it's shared by.
pub async fn open(url: String, shared: Option<SharedFile>) -> Result<Playback, Failure> {
    let runtime = Handle::current();
    let opened =
        tokio::task::spawn_blocking(move || {
            let shared = shared.filter(|_| crate::discord::demo_media(&url).is_none());
            Playback::open(match shared {
                Some(file) => stream::source(&file, runtime).map_err(Failure::Other)?,
                None => source(&url, MOST_WHOLE, runtime)?,
            })
        })
        .await;
    opened.unwrap_or_else(|_| Err(Failure::File("this file, which is damaged".into())))
}

// The clip's first picture, small.
pub async fn poster(url: String) -> Option<Arc<RenderImage>> {
    static GATE: Semaphore = Semaphore::const_new(POSTERS_AT_ONCE);
    let _permit = GATE.acquire().await.ok()?;
    let runtime = Handle::current();
    let drawn = tokio::task::spawn_blocking(move || {
        let source = source(&url, POSTER_BYTES, runtime).ok()?;
        source.allow(POSTER_BYTES);
        let picture = still(source)?;
        Some(shrunk(&picture))
    });
    Some(Arc::new(RenderImage::new([image::Frame::new(
        drawn.await.ok()??,
    )])))
}

fn shrunk(picture: &RgbaImage) -> RgbaImage {
    let (width, height) = picture.dimensions();
    let scale = (POSTER_SIDE as f32 / width.max(height) as f32).min(1.);
    let side = |length: u32| ((length as f32 * scale) as u32).max(1);
    thumbnail(picture, side(width), side(height))
}

// A picture off the screen, as small as a poster.
pub fn small(frame: &RenderImage) -> Option<Arc<RenderImage>> {
    let size = frame.size(0);
    let picture = RgbaImage::from_raw(
        size.width.0 as u32,
        size.height.0 as u32,
        frame.as_bytes(0)?.to_vec(),
    )?;
    Some(Arc::new(RenderImage::new([image::Frame::new(shrunk(
        &picture,
    ))])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_left_picture_keeps_its_shape_and_colours() {
        let full = RgbaImage::from_pixel(1920, 1080, image::Rgba([10, 20, 30, 255]));
        let small = small(&RenderImage::new([image::Frame::new(full)])).unwrap();
        assert_eq!(
            (small.size(0).width.0, small.size(0).height.0),
            (POSTER_SIDE as i32, 360)
        );
        assert_eq!(small.as_bytes(0).unwrap()[..4], [10, 20, 30, 255]);
    }
}
