// A magnifier for picking a colour off the screen. macOS has its own, which the system draws and reads, so it needs no
// permission to record the screen; Windows has none to ask for, so there it's ours.
#[cfg(not(target_os = "windows"))]
use futures::channel::oneshot;

pub const SUPPORTED: bool = cfg!(any(target_os = "macos", target_os = "windows"));

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::pick;

/// Shows the magnifier; the answer is the colour clicked as 0xRRGGBB, or None when it was put away.
#[cfg(target_os = "macos")]
pub fn pick() -> oneshot::Receiver<Option<u32>> {
    use std::{cell::Cell, ptr::NonNull};

    use block2::RcBlock;
    use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};

    let (tell, answer) = oneshot::channel();
    let tell = Cell::new(Some(tell));
    let chosen = RcBlock::new(move |color: *mut NSColor| {
        // SAFETY: the system hands over a live colour, or null when nothing was chosen.
        let color = NonNull::new(color).and_then(|color| unsafe { color.as_ref() }.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
        let picked = color.map(|c| rgb([c.redComponent(), c.greenComponent(), c.blueComponent()]));
        if let Some(tell) = tell.take() {
            _ = tell.send(picked);
        }
    });
    // SAFETY: called on the main thread, from a click; the sampler keeps itself and the block until it answers.
    unsafe { NSColorSampler::new().showSamplerWithSelectionHandler(&chosen) };
    answer
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn pick() -> oneshot::Receiver<Option<u32>> {
    oneshot::channel().1
}

#[cfg(any(target_os = "macos", test))]
fn rgb(parts: [f64; 3]) -> u32 {
    parts.into_iter().fold(0, |color, part| color << 8 | (part.clamp(0., 1.) * 255.).round() as u32)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_colour_off_the_screen_becomes_hex() {
        assert_eq!(super::rgb([1., 0.5, 0.]), 0xFF8000);
        assert_eq!(super::rgb([-0.1, 1.2, 0.2]), 0x00FF33, "a wide colour is held to sRGB");
    }
}
