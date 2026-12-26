// Waffle's app icon choices: one per coat and the one-offs, picked in Settings › Appearance. They're Icon Composer
// files (design/icon); tools/app_icons.py renders the PNGs.
use serde::{Deserialize, Serialize};

use crate::coat::Coat;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppIcon {
    Puddle,
    Tongue,
    Potato,
    Bath,
    #[serde(rename = "coat")]
    Raincoat,
    Belly,
    Grass,
    Blueprint,
    Pixel,
    Groovy,
    Neon,
    Balloon,
    // Last because it also takes any icon no longer offered, so an old pick can't fail the whole prefs
    // file, and serde wants that catch-all at the end.
    #[default]
    #[serde(other)]
    Ball,
}

impl AppIcon {
    // One per coat, in `Coat::ALL`'s order.
    pub const COATS: [AppIcon; 8] = [AppIcon::Ball, AppIcon::Puddle, AppIcon::Tongue, AppIcon::Potato, AppIcon::Bath, AppIcon::Raincoat, AppIcon::Belly, AppIcon::Grass];
    // The one-offs: the same dog made of something else.
    pub const SPECIAL: [AppIcon; 5] = [AppIcon::Blueprint, AppIcon::Pixel, AppIcon::Groovy, AppIcon::Neon, AppIcon::Balloon];

    // The icon that goes with a coat, worn until another is picked.
    pub fn of(coat: Coat) -> AppIcon {
        match coat {
            Coat::Ball => AppIcon::Ball,
            Coat::Puddle => AppIcon::Puddle,
            Coat::Tongue => AppIcon::Tongue,
            Coat::Potato => AppIcon::Potato,
            Coat::Bath => AppIcon::Bath,
            Coat::Raincoat => AppIcon::Raincoat,
            Coat::Belly => AppIcon::Belly,
            Coat::Grass => AppIcon::Grass,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AppIcon::Ball => "Tennis ball",
            AppIcon::Puddle => "Puddle",
            AppIcon::Tongue => "Tongue",
            AppIcon::Potato => "Sweet potato",
            AppIcon::Bath => "Bath time",
            AppIcon::Raincoat => "Raincoat",
            AppIcon::Belly => "Belly rub",
            AppIcon::Grass => "Long grass",
            AppIcon::Balloon => "Balloon",
            AppIcon::Groovy => "Groovy",
            AppIcon::Neon => "Neon",
            AppIcon::Blueprint => "Blueprint",
            AppIcon::Pixel => "8-bit",
        }
    }

    // The 512px PNG's asset path, served by `icons::Assets`.
    pub fn asset(self) -> &'static str {
        BRAND_ICONS[self as usize].0
    }

    pub fn bytes(self) -> &'static [u8] {
        BRAND_ICONS[self as usize].1
    }

    // Shows this icon now (Dock; window and tray on Windows) and while Waffle is closed (the bundle's
    // icon on macOS; Start menu, desktop and pinned shortcuts on Windows).
    pub fn apply(self) {
        let custom = (self != AppIcon::default()).then(|| self.bytes());
        #[cfg(target_os = "macos")]
        {
            macos::set_dock_icon(custom.or_else(|| (!macos::bundled()).then(|| self.bytes())));
            macos::set_bundle_icon(custom);
        }
        #[cfg(target_os = "windows")]
        {
            crate::tray::set_icon(self.bytes());
            windows::set_window_icon(self.bytes());
            windows::set_shortcut_icons(custom);
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = custom;
    }
}

// Gives the main window the picked icon; its own class icon is the build's.
#[cfg(target_os = "windows")]
pub fn attach_window(hwnd: ::windows::Win32::Foundation::HWND) {
    windows::attach(hwnd, crate::settings::Prefs::load().app_icon.bytes());
}

// Order matches `AppIcon`.
pub const BRAND_ICONS: [(&str, &[u8]); 13] = [
    ("brand/icons/puddle.png", include_bytes!("../assets/brand/icons/puddle.png")),
    ("brand/icons/tongue.png", include_bytes!("../assets/brand/icons/tongue.png")),
    ("brand/icons/potato.png", include_bytes!("../assets/brand/icons/potato.png")),
    ("brand/icons/bath.png", include_bytes!("../assets/brand/icons/bath.png")),
    ("brand/icons/coat.png", include_bytes!("../assets/brand/icons/coat.png")),
    ("brand/icons/belly.png", include_bytes!("../assets/brand/icons/belly.png")),
    ("brand/icons/grass.png", include_bytes!("../assets/brand/icons/grass.png")),
    ("brand/icons/blueprint.png", include_bytes!("../assets/brand/icons/blueprint.png")),
    ("brand/icons/pixel.png", include_bytes!("../assets/brand/icons/pixel.png")),
    ("brand/icons/groovy.png", include_bytes!("../assets/brand/icons/groovy.png")),
    ("brand/icons/neon.png", include_bytes!("../assets/brand/icons/neon.png")),
    ("brand/icons/balloon.png", include_bytes!("../assets/brand/icons/balloon.png")),
    ("brand/icons/ball.png", include_bytes!("../assets/brand/icons/ball.png")),
];

// `png`'s tile at `px` square, edge to edge as Windows draws icons: the files leave macOS's clear margin round it.
#[cfg(any(target_os = "windows", test))]
pub fn tile_at(png: &[u8], px: u32) -> Option<image::RgbaImage> {
    // The tile's side in Apple's icon grid, of 1024.
    const TILE: u32 = 824;
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    let side = image.width() * TILE / 1024;
    let margin = (image.width() - side) / 2;
    let tile = image::imageops::crop_imm(&image, margin, margin, side, side).to_image();
    Some(image::imageops::resize(&tile, px, px, image::imageops::FilterType::Lanczos3))
}

// `tile_at` as PNG bytes.
#[cfg(any(target_os = "windows", test))]
fn png_at(png: &[u8], px: u32) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    let sized = tile_at(png, px)?;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(&sized, px, px, image::ExtendedColorType::Rgba8).ok()?;
    Some(out)
}

// An .ico holding `png` at the sizes Explorer asks for, each entry stored as PNG.
#[cfg(any(target_os = "windows", test))]
fn ico(png: &[u8]) -> Option<Vec<u8>> {
    const SIZES: [u32; 4] = [16, 32, 48, 256];
    let images = SIZES.map(|px| png_at(png, px));
    let mut out = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut offset = 6 + 16 * SIZES.len();
    for (px, image) in SIZES.iter().zip(&images) {
        let len = image.as_ref()?.len();
        // A width or height of 256 is written as 0.
        let side = (px % 256) as u8;
        out.extend([side, side, 0, 0, 1, 0, 32, 0]);
        out.extend((len as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += len;
    }
    images.into_iter().flatten().for_each(|image| out.extend(image));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_its_png_in_order() {
        for icon in AppIcon::COATS.into_iter().chain(AppIcon::SPECIAL) {
            let (path, bytes) = BRAND_ICONS[icon as usize];
            assert!(path.ends_with(&format!("/{}.png", serde_json::to_string(&icon).unwrap().trim_matches('"'))), "{path}");
            assert_eq!(&bytes[1..4], b"PNG", "{path} is a PNG");
        }
        assert_eq!(AppIcon::COATS.len() + AppIcon::SPECIAL.len(), BRAND_ICONS.len());
        let saved: AppIcon = serde_json::from_str("\"neon\"").unwrap();
        assert_eq!(saved, AppIcon::Neon);
    }

    #[test]
    fn a_coat_and_its_icon_share_a_name() {
        for (coat, icon) in Coat::ALL.into_iter().zip(AppIcon::COATS) {
            assert_eq!(AppIcon::of(coat), icon);
            assert_eq!(coat.label(), icon.label());
            assert!(icon.asset().ends_with(&format!("/{}.png", coat.key())));
        }
    }

    #[test]
    fn a_windows_icon_fills_its_square() {
        let tile = tile_at(AppIcon::Ball.bytes(), 64).expect("tile");
        for (x, y) in [(32, 1), (32, 62), (1, 32), (62, 32)] {
            assert_eq!(tile.get_pixel(x, y).0[3], 255, "the tile reaches {x},{y}");
        }
    }

    #[test]
    fn the_ico_points_each_entry_at_its_png() {
        let ico = ico(AppIcon::Neon.bytes()).expect("ico");
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 4, 0]);
        for entry in ico[6..6 + 4 * 16].chunks(16) {
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            assert_eq!(&ico[offset + 1..offset + 4], b"PNG");
        }
    }

    #[test]
    fn a_retired_icon_falls_back_to_the_default() {
        let saved: AppIcon = serde_json::from_str("\"bone\"").unwrap();
        assert_eq!(saved, AppIcon::default());
    }
}
