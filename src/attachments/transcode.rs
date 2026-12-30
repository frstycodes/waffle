// Re-encoding a video to a planned size and bitrate (and optionally a clip of it), and pictures of moments in it: through
// AVFoundation on macOS, and through the app's own player and Media Foundation's encoder on Windows. Blocking: call from
// a background task.
use super::watch::Plan;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::{frames, probe, still, transcode};
#[cfg(any(target_os = "windows", test))]
mod own;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use own::{frames, probe, still};
#[cfg(target_os = "windows")]
pub use windows::transcode;

/// Whether videos can be read and re-encoded here.
pub const SUPPORTED: bool = cfg!(any(target_os = "macos", target_os = "windows"));

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Probe {
    pub width: u32,
    pub height: u32,
    pub secs: f64,
    // The source's own video bitrate: re-encoding above it only wastes bytes.
    pub video_bps: u32,
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod nowhere {
    use std::path::Path;

    use super::{Plan, Probe};

    const WHY: &str = "videos can't be compressed on this system yet";

    pub fn probe(_: &Path) -> Result<Probe, String> {
        Err(WHY.into())
    }

    pub fn transcode(_: &Path, _: &Path, _: &Plan, _: Option<(f64, f64)>, _: impl Fn(f32)) -> Result<(), String> {
        Err(WHY.into())
    }

    pub fn frames(_: &Path, _: usize, _: u32) -> Vec<image::RgbaImage> {
        Vec::new()
    }

    pub fn still(_: &Path, _: f64, _: u32) -> Option<image::RgbaImage> {
        None
    }
}
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub use nowhere::{frames, probe, still, transcode};

#[cfg(test)]
mod tests {
    use super::*;

    // Needs a real video: `WAFFLE_TEST_VIDEO=clip.mp4 cargo test transcode -- --ignored`.
    #[test]
    #[ignore]
    fn squeezes_a_real_video_under_the_limit() {
        let source = std::path::PathBuf::from(std::env::var("WAFFLE_TEST_VIDEO").expect("WAFFLE_TEST_VIDEO names a video"));
        let limit = 10 << 20;
        let p = probe(&source).unwrap();
        // The whole video when it can fit, then a short clip and a long one.
        let spans = [None, Some((10., 15.)), Some((0., p.secs.min(450.)))];
        for span in spans {
            let secs = span.map_or(p.secs, |(a, b)| b - a);
            let Some(plan) = crate::attachments::watch::plan(p.width, p.height, secs, limit) else { continue };
            let out = std::env::temp_dir().join(format!("waffle-transcode-{}.mp4", crate::nonce()));
            transcode(&source, &out, &plan, span, |_| {}).unwrap_or_else(|e| panic!("{span:?} {plan:?}: {e}"));
            let size = std::fs::metadata(&out).unwrap().len();
            eprintln!("{span:?} → {plan:?}: {size} bytes");
            assert!(size <= limit, "{size} bytes");
            assert!((probe(&out).unwrap().secs - secs).abs() < 0.5);
            let _ = std::fs::remove_file(out);
        }
        let strip = frames(&source, 4, 48);
        assert_eq!(strip.len(), 4);
        assert!(strip.iter().all(|f| f.height() == 48));
    }
}
