// How watchable a video will be once squeezed under the upload limit: the resolution and bitrates to encode at,
// and a plain-word tier. Pure arithmetic, shared by the encoder and the Clip trimmer.

// Aim this far under the limit: the container and the encoder's overshoot take the rest.
const HEADROOM: f64 = 0.97;
// Below this much video bitrate nothing legible comes out at any size.
const MIN_VIDEO_BPS: f64 = 100_000.;
// Bits per pixel per frame (at 30 fps) a resolution needs to look clean in H.264.
const CLEAN_BPP: f64 = 0.07;
const LADDER: [u32; 6] = [1080, 720, 540, 480, 360, 240];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    VeryBlurry,
    Blurry,
    Soft,
    Clear,
    Sharp,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            Tier::Sharp => "Sharp",
            Tier::Clear => "Clear",
            Tier::Soft => "Soft",
            Tier::Blurry => "Blurry",
            Tier::VeryBlurry => "Very blurry",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub width: u32,
    pub height: u32,
    pub video_bps: u32,
    pub audio_bps: u32,
    pub tier: Tier,
}

/// The encode that fits `secs` of a `width`×`height` video in `limit` bytes; None when even the floor won't fit.
pub fn plan(width: u32, height: u32, secs: f64, limit: u64) -> Option<Plan> {
    if secs <= 0. || width == 0 || height == 0 {
        return None;
    }
    let total = limit as f64 * HEADROOM * 8. / secs;
    let audio = match total {
        t if t >= 2_000_000. => 128_000.,
        t if t >= 800_000. => 96_000.,
        t if t >= 300_000. => 64_000.,
        _ => 32_000.,
    };
    let video = total - audio;
    if video < MIN_VIDEO_BPS {
        return None;
    }
    let short = width.min(height);
    let rungs: Vec<u32> = std::iter::once(short).chain(LADDER.into_iter().filter(|&r| r < short)).collect();
    let size = |rung: u32| scaled(width, height, rung);
    let clean = rungs.iter().copied().find(|&r| {
        let (w, h) = size(r);
        video / (w as f64 * h as f64 * 30.) >= CLEAN_BPP
    });
    let rung = clean.unwrap_or(*rungs.last().expect("the ladder always holds the source"));
    let (w, h) = size(rung);
    let tier = match (rung, clean.is_some()) {
        (_, false) => Tier::VeryBlurry,
        (r, _) if r >= 720 => Tier::Sharp,
        (r, _) if r >= 480 => Tier::Clear,
        (r, _) if r >= 360 => Tier::Soft,
        _ => Tier::Blurry,
    };
    Some(Plan { width: w, height: h, video_bps: video as u32, audio_bps: audio as u32, tier })
}

// The frame with its short side at `rung`, aspect kept, both sides even (H.264 needs it).
fn scaled(width: u32, height: u32, rung: u32) -> (u32, u32) {
    let short = width.min(height) as f64;
    let even = |v: f64| ((v / 2.).round() as u32 * 2).max(2);
    let k = rung as f64 / short;
    (even(width as f64 * k), even(height as f64 * k))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB10: u64 = 10 << 20;

    fn tier(secs: f64, limit: u64) -> Option<Tier> {
        plan(1920, 1080, secs, limit).map(|p| p.tier)
    }

    #[test]
    fn tiers_fall_with_length_at_ten_megabytes() {
        assert_eq!(tier(39., MB10), Some(Tier::Sharp));
        assert_eq!(tier(85., MB10), Some(Tier::Clear));
        assert_eq!(tier(148., MB10), Some(Tier::Soft));
        assert_eq!(tier(329., MB10), Some(Tier::Blurry));
        assert_eq!(tier(616., MB10), Some(Tier::VeryBlurry));
        assert_eq!(tier(1200., MB10), None);
    }

    #[test]
    fn tier_edges_match_the_mock() {
        assert_eq!(tier(41., MB10), Some(Tier::Clear));
        assert_eq!(tier(87., MB10), Some(Tier::Soft));
        assert_eq!(tier(150., MB10), Some(Tier::Blurry));
        assert_eq!(tier(331., MB10), Some(Tier::VeryBlurry));
    }

    #[test]
    fn never_scales_up_and_keeps_portrait() {
        let p = plan(720, 1280, 10., 50 << 20).unwrap();
        assert_eq!((p.width, p.height), (720, 1280));
        let p = plan(1080, 1920, 120., MB10).unwrap();
        assert!(p.width < p.height && p.width.is_multiple_of(2) && p.height.is_multiple_of(2));
    }

    #[test]
    fn the_encode_fits_the_limit() {
        for secs in [5., 60., 300., 600.] {
            let p = plan(1920, 1080, secs, MB10).unwrap();
            let bytes = (p.video_bps + p.audio_bps) as f64 * secs / 8.;
            assert!(bytes <= MB10 as f64 * HEADROOM + 1., "{secs}s → {bytes}");
        }
    }
}
