// Gets at a clip's file: whole from the demo, piece by piece from Discord, and a little of it for a poster where Discord
// has none.
use std::sync::Arc;

use gpui_kit::RenderImage;
use image::imageops::thumbnail;
use tokio::{runtime::Handle, sync::Semaphore};

use crate::playback::{Failure, Playback, Source, still};

// A server that ignores ranges sends whole files; past this one isn't worth holding.
const MOST_WHOLE: u64 = 128 << 20;
// A poster is worth the file's index and first picture, no more, and only a few at a time.
const POSTER_BYTES: u64 = 4 << 20;
const POSTERS_AT_ONCE: usize = 2;
const POSTER_SIDE: u32 = 640;

fn source(url: &str, most_whole: u64, runtime: Handle) -> Result<Arc<Source>, Failure> {
    match crate::discord::demo_media(url) {
        Some(bytes) => Ok(Source::memory(bytes)),
        None => Source::http(url, most_whole, runtime).map_err(Failure::Other),
    }
}

pub async fn open(url: String) -> Result<Playback, Failure> {
    let runtime = Handle::current();
    let opened =
        tokio::task::spawn_blocking(move || Playback::open(source(&url, MOST_WHOLE, runtime)?))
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
        let (width, height) = picture.dimensions();
        let scale = (POSTER_SIDE as f32 / width.max(height) as f32).min(1.);
        let side = |length: u32| ((length as f32 * scale) as u32).max(1);
        Some(thumbnail(&picture, side(width), side(height)))
    });
    Some(Arc::new(RenderImage::new([image::Frame::new(
        drawn.await.ok()??,
    )])))
}
