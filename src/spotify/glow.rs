// The cover's colour, lighting the player's pages: a band across a page's top, the fill behind the lyrics. The
// smallest copy of the art is fetched and averaged once off the UI thread, each pixel pushed from grey first so a
// muted cover still has a colour.
use gpui_kit::Hsla;
use image::imageops;

// Side the cover is shrunk to before averaging, in pixels.
const SIDE: u32 = 24;
// How much further from grey each pixel is pushed, so a muted cover still lights the page.
const SATURATE: f32 = 1.6;

pub struct Glow {
    pub tint: Hsla,
}

/// The cover at `url` as the player's glow; None when it won't load or decode.
pub async fn fetch(url: String) -> Option<Glow> {
    let bytes = crate::discord::runtime().spawn(async move { reqwest::get(&url).await.ok()?.bytes().await.ok() }).await.ok()??;
    crate::discord::runtime().spawn_blocking(move || tint(&bytes)).await.ok()?
}

fn tint(bytes: &[u8]) -> Option<Glow> {
    let picture = image::load_from_memory(bytes).ok()?.to_rgba8();
    let small = imageops::resize(&picture, SIDE, SIDE, imageops::FilterType::Triangle);
    let mut sum = [0f32; 3];
    for pixel in small.pixels() {
        let [r, g, b, _] = pixel.0;
        let grey = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
        let push = |c: u8| (grey + (f32::from(c) - grey) * SATURATE).clamp(0., 255.);
        sum = [sum[0] + push(r), sum[1] + push(g), sum[2] + push(b)];
    }
    let count = (SIDE * SIDE) as f32 * 255.;
    Some(Glow { tint: gpui_kit::Rgba { r: sum[0] / count, g: sum[1] / count, b: sum[2] / count, a: 1. }.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_red_cover_tints_red() {
        let mut cover = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 40, 20, 255]));
        cover.put_pixel(0, 0, image::Rgba([0, 0, 0, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(cover).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).expect("encodes");
        let tint: gpui_kit::Rgba = tint(&png).expect("decodes").tint.into();
        assert!(tint.r > 0.6 && tint.b < 0.2, "{tint:?}");
    }
}
