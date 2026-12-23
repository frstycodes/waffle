// Waffle patch in gpui-fast's image loader: an animated PNG keeps to the memory cap GIF and WebP have. Every frame
// is held decoded, so a small file of many blank frames could otherwise take gigabytes.
use std::{future::Future, pin::Pin, sync::Arc};

use gpui_kit::{Asset, ImageAssetLoader, RenderImage, Resource, TestAppContext};

type Loading = Pin<Box<dyn Future<Output = <ImageAssetLoader as Asset>::Output> + Send>>;

fn apng(side: u32, frames: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, side, side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_animated(frames, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    let blank = vec![0; (side * side * 4) as usize];
    (0..frames).for_each(|_| writer.write_image_data(&blank).unwrap());
    writer.finish().unwrap();
    out
}

async fn load(name: &str, bytes: Vec<u8>, cx: &mut TestAppContext) -> Arc<RenderImage> {
    let path = std::env::temp_dir().join(format!("waffle-apng-{}-{name}.png", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let source = Resource::Path(Arc::from(path.as_path()));
    let loading: Loading = cx.update(|cx| -> Loading { Box::pin(ImageAssetLoader::load(source, cx)) });
    let loaded = loading.await;
    std::fs::remove_file(&path).ok();
    loaded.expect("a picture")
}

#[gpui_kit::test]
async fn an_animated_png_past_the_cap_shows_its_first_frame(cx: &mut TestAppContext) {
    // A sticker's size and length: 160 × 160, five seconds at 60 frames a second, 31 MB decoded.
    assert_eq!(load("sticker", apng(160, 300), cx).await.frame_count(), 300);
    // 20 frames of 4 MB each, from a file of a few KB.
    let bomb = apng(1024, 20);
    assert!(bomb.len() < 200_000, "{}", bomb.len());
    assert_eq!(load("bomb", bomb, cx).await.frame_count(), 1);
}
