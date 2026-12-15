// Making a picture over the upload limit fit under it: JPEG at the highest quality that fits, smaller when even
// the lowest won't; a picture with see-through pixels stays PNG and only gets smaller. Blocking: call from a
// background task.

use std::{
    io::Cursor,
    path::{Path, PathBuf},
};

use image::{DynamicImage, ImageDecoder, ImageReader, codecs::jpeg::JpegEncoder, imageops::FilterType};

// The lowest JPEG quality tried before the picture is made smaller instead.
const MIN_QUALITY: u8 = 60;
const MAX_QUALITY: u8 = 92;
// Below this many pixels on the long side a picture isn't worth sending; give up instead.
const MIN_SIDE: u32 = 256;
// Each shrink aims a little under the target, so it rarely takes a second pass.
const SHRINK_MARGIN: f64 = 0.92;

#[derive(Debug)]
pub struct Fitted {
    pub path: PathBuf,
    pub size: u64,
}

/// Whether `fit_image` can read this file: what the `image` crate decodes with Waffle's features.
// HEIC, WebP and GIF aren't decoded (Waffle builds `image` without them), so they keep the too-big error.
pub fn can_fit(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg")
}

/// Writes a copy of the picture at `path` that's at most `limit` bytes, named like the original.
pub fn fit_image(path: &Path, name: &str, limit: u64) -> Result<Fitted, String> {
    let picture = decode(path)?;
    let (bytes, ext) = encode_to_fit(&picture, limit)?;
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    let name = format!("{stem}.{ext}");
    let dir = std::env::temp_dir().join(format!("waffle-fit-{}", crate::nonce()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(name);
    std::fs::write(&out, &bytes).map_err(|e| e.to_string())?;
    Ok(Fitted { path: out, size: bytes.len() as u64 })
}

// Phone photos store their rotation as EXIF, which re-encoding drops: apply it to the pixels first.
fn decode(path: &Path) -> Result<DynamicImage, String> {
    let mut decoder = ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

fn encode_to_fit(picture: &DynamicImage, limit: u64) -> Result<(Vec<u8>, &'static str), String> {
    let see_through = picture.color().has_alpha() && picture.to_rgba8().pixels().any(|p| p.0[3] < u8::MAX);
    let mut current = picture.clone();
    loop {
        let (bytes, ext) = match see_through {
            true => (png(&current)?, "png"),
            false => match best_jpeg(&current, limit)? {
                Ok(bytes) => return Ok((bytes, "jpg")),
                Err(smallest) => (smallest, "jpg"),
            },
        };
        if bytes.len() as u64 <= limit {
            return Ok((bytes, ext));
        }
        let scale = ((limit as f64 / bytes.len() as f64).sqrt() * SHRINK_MARGIN).min(SHRINK_MARGIN);
        let (w, h) = ((current.width() as f64 * scale) as u32, (current.height() as f64 * scale) as u32);
        if w.max(h) < MIN_SIDE {
            return Err("it can't be made small enough".into());
        }
        current = picture.resize(w, h, FilterType::CatmullRom);
    }
}

// The highest quality that fits, by binary search; or the bytes at the lowest quality when none does.
fn best_jpeg(picture: &DynamicImage, limit: u64) -> Result<Result<Vec<u8>, Vec<u8>>, String> {
    let rgb = DynamicImage::ImageRgb8(picture.to_rgb8());
    let lowest = jpeg(&rgb, MIN_QUALITY)?;
    if lowest.len() as u64 > limit {
        return Ok(Err(lowest));
    }
    let (mut lo, mut hi, mut best) = (MIN_QUALITY, MAX_QUALITY, lowest);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let bytes = jpeg(&rgb, mid)?;
        if bytes.len() as u64 <= limit {
            (lo, best) = (mid, bytes);
        } else {
            hi = mid - 1;
        }
    }
    Ok(Ok(best))
}

fn jpeg(picture: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    picture
        .write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality))
        .map_err(|e| e.to_string())?;
    Ok(out)
}

fn png(picture: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;

    // Noise compresses badly, so a modest picture is already megabytes: the worst case for fitting.
    fn noisy(w: u32, h: u32) -> RgbImage {
        let mut seed = 7u32;
        RgbImage::from_fn(w, h, |_, _| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            Rgb([(seed >> 16) as u8, (seed >> 8) as u8, seed as u8])
        })
    }

    #[test]
    fn an_opaque_picture_becomes_a_jpeg_under_the_limit() {
        let picture = DynamicImage::ImageRgb8(noisy(1600, 1200));
        let limit = 400_000;
        assert!(png(&picture).unwrap().len() as u64 > limit);
        let (bytes, ext) = encode_to_fit(&picture, limit).unwrap();
        assert_eq!(ext, "jpg");
        assert!(bytes.len() as u64 <= limit, "{} bytes", bytes.len());
    }

    #[test]
    fn see_through_stays_png_and_shrinks() {
        let mut rgba = RgbaImage::from_fn(1200, 900, |x, y| Rgba([(x % 251) as u8, (y % 241) as u8, ((x * y) % 239) as u8, 255]));
        rgba.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
        let picture = DynamicImage::ImageRgba8(rgba);
        let limit = png(&picture).unwrap().len() as u64 / 3;
        let (bytes, ext) = encode_to_fit(&picture, limit).unwrap();
        assert_eq!(ext, "png");
        assert!(bytes.len() as u64 <= limit);
        assert!(image::load_from_memory(&bytes).unwrap().width() < 1200);
    }

    #[test]
    fn an_alpha_channel_that_is_all_opaque_still_becomes_jpeg() {
        let picture = DynamicImage::ImageRgba8(DynamicImage::ImageRgb8(noisy(800, 600)).to_rgba8());
        let (_, ext) = encode_to_fit(&picture, 300_000).unwrap();
        assert_eq!(ext, "jpg");
    }

    #[test]
    fn a_limit_too_small_for_any_picture_is_an_error() {
        let picture = DynamicImage::ImageRgb8(noisy(600, 600));
        assert!(encode_to_fit(&picture, 500).is_err());
    }

    #[test]
    fn writes_a_file_named_like_the_original() {
        let dir = std::env::temp_dir().join(format!("waffle-fit-test-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("IMG_4821.png");
        DynamicImage::ImageRgb8(noisy(900, 700)).save(&source).unwrap();
        let fitted = fit_image(&source, "holiday.png", 250_000).unwrap();
        assert_eq!(fitted.path.file_name().unwrap(), "holiday.jpg");
        assert!(fitted.size <= 250_000);
        assert_eq!(std::fs::metadata(&fitted.path).unwrap().len(), fitted.size);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(fitted.path.parent().unwrap());
    }

    #[test]
    fn only_png_and_jpeg_are_fitted() {
        assert!(can_fit(Path::new("a.JPG")));
        assert!(can_fit(Path::new("a.png")));
        assert!(!can_fit(Path::new("a.heic")));
        assert!(!can_fit(Path::new("a.gif")));
    }
}
