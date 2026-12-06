// gpui keeps every frame of a GIF or WebP decoded at canvas size, so a long GIF attachment could take
// hundreds of MB. The vendored decoder stops at a byte budget (64 MB) and shows the first frame instead.
use std::sync::Arc;

use gpui_kit::{Image, ImageFormat, SvgRenderer};

const SIDE: u16 = 2048;
const FRAME_BYTES: usize = SIDE as usize * SIDE as usize * 4;

// A GIF with a `SIDE`-square canvas and `frames` one-pixel frames: tiny on disk, but each frame decodes
// to the whole canvas.
fn gif(frames: usize) -> Vec<u8> {
    let mut bytes = b"GIF89a".to_vec();
    bytes.extend(SIDE.to_le_bytes());
    bytes.extend(SIDE.to_le_bytes());
    bytes.extend([0x80, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff]);
    for _ in 0..frames {
        bytes.extend([0x21, 0xf9, 0x04, 0x00, 0x0a, 0x00, 0x00, 0x00]);
        bytes.extend([0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        // LZW, minimum code size 2: clear, pixel 0, end.
        bytes.extend([0x02, 0x02, 0x44, 0x01, 0x00]);
    }
    bytes.push(0x3b);
    bytes
}

fn frame_count(frames: usize) -> usize {
    Image::from_bytes(ImageFormat::Gif, gif(frames)).to_image_data(SvgRenderer::new(Arc::new(()))).unwrap().frame_count()
}

#[test]
fn an_animation_within_the_budget_keeps_every_frame() {
    const { assert!(2 * FRAME_BYTES <= 64 << 20) };
    assert_eq!(frame_count(2), 2);
}

#[test]
fn an_animation_past_the_budget_shows_its_first_frame() {
    const { assert!(5 * FRAME_BYTES > 64 << 20) };
    assert_eq!(frame_count(5), 1);
}
