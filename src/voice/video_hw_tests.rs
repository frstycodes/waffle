// What video.rs promises of whichever hardware decoder the platform has (video_mfd.rs, video_vtd.rs), held against
// OpenH264. Each test passes without looking where there is none.
use openh264::{
    encoder::Encoder,
    formats::{RgbSliceU8, YUVBuffer},
};

use super::video::{Content, Decoded as Shown, VideoDecoder, VideoEncoder, VideoFrame};

const BARS: [[u8; 3]; 8] = [[255; 3], [255, 255, 0], [0, 255, 255], [0, 192, 0], [255, 0, 255], [192, 0, 0], [0, 0, 255], [16; 3]];

// Colour bars (RGB) whose brightness steps with `i`, so every frame of a clip differs.
fn bars(w: usize, h: usize, i: usize) -> Vec<u8> {
    let dim = |c: u8| (usize::from(c) * (100 - i * 3 % 40) / 100) as u8;
    (0..w * h).flat_map(|p| BARS[p % w * BARS.len() / w].map(dim)).collect()
}

// OpenH264's encoder: a keyframe, then frames that refer to the one before, with no colour matrix named.
fn untagged_clip(w: usize, h: usize, frames: usize) -> Vec<Vec<u8>> {
    let mut encoder = Encoder::new().unwrap();
    (0..frames).map(|i| encoder.encode(&YUVBuffer::from_rgb8_source(RgbSliceU8::new(&bars(w, h, i), (w, h)))).unwrap().to_vec()).collect()
}

fn own_clip(w: usize, h: usize, frames: usize) -> Vec<Vec<u8>> {
    let mut encoder = VideoEncoder::new(30, 4_000_000, Content::Camera).unwrap();
    let frame = |i| VideoFrame { width: w as u32, height: h as u32, bgra: bars(w, h, i).as_chunks().0.iter().flat_map(|&[r, g, b]| [b, g, r, 255]).collect() };
    (0..frames).filter_map(|i| encoder.encode(&frame(i))).collect()
}

// The colour in the middle of each bar.
fn picked(frame: &VideoFrame) -> Vec<[u8; 3]> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let pixel = |bar: usize| (h / 2 * w + (bar * 2 + 1) * w / (BARS.len() * 2)) * 4;
    (0..BARS.len()).map(|bar| frame.bgra[pixel(bar)..][..3].try_into().unwrap()).collect()
}

// Whether this computer decodes the clip in hardware: a decoder that opens may still turn out to have none.
fn hardware(keyframe: &[u8]) -> bool {
    let mut decoder = VideoDecoder::new().unwrap();
    let found = decoder.show(keyframe).is_some() && decoder.is_hardware();
    if !found {
        eprintln!("skipped: no hardware decoder");
    }
    found
}

fn assert_matches_openh264(clip: &[Vec<u8>]) {
    let (mut ours, mut reference) = (VideoDecoder::new().unwrap(), VideoDecoder::software());
    for (i, unit) in clip.iter().enumerate() {
        let (a, b) = (ours.show(unit).expect("a picture"), reference.show(unit).expect("a picture"));
        assert_eq!((a.width, a.height, a.bgra.len()), (b.width, b.height, b.bgra.len()));
        for (a, b) in picked(&a).iter().zip(picked(&b)) {
            assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3), "frame {i}: {a:?}, {b:?} from OpenH264");
        }
    }
    assert!(ours.is_hardware());
}

#[test]
fn our_own_clip_decodes_with_openh264s_colours() {
    for (w, h) in [(320, 240), (1280, 720)] {
        let clip = own_clip(w, h, 6);
        if hardware(&clip[0]) {
            assert_matches_openh264(&clip);
        }
    }
}

#[test]
fn a_stream_that_names_no_matrix_is_read_as_bt601() {
    for (w, h) in [(640, 360), (1280, 720), (1920, 1080)] {
        let clip = untagged_clip(w, h, 3);
        if hardware(&clip[0]) {
            assert_matches_openh264(&clip);
        }
    }
}

#[test]
fn a_lost_reference_shows_nothing_until_a_keyframe() {
    let clip = untagged_clip(320, 240, 5);
    if !hardware(&clip[0]) {
        return;
    }
    let mut decoder = VideoDecoder::new().unwrap();
    assert!(decoder.show(&clip[0]).is_some() && decoder.show(&clip[1]).is_some());
    // Unit 2 never came.
    decoder.frame_lost();
    assert!(decoder.show(&clip[3]).is_none() && decoder.awaiting_keyframe());
    assert!(decoder.show(&clip[0]).is_some() && !decoder.awaiting_keyframe());
    // A damaged unit, which only the decoder notices.
    assert!(decoder.show(&[0, 0, 0, 1, 0x41, 0xff, 0x13, 0x37]).is_none());
    assert!(decoder.awaiting_keyframe() && decoder.is_hardware(), "a bad unit isn't the hardware's fault");
    assert!(decoder.show(&clip[1]).is_none() && decoder.show(&clip[0]).is_some());
}

#[test]
fn a_new_size_mid_stream_is_followed() {
    let clips = [untagged_clip(640, 360, 2), untagged_clip(1280, 720, 2), untagged_clip(320, 240, 2)];
    if !hardware(&clips[0][0]) {
        return;
    }
    let mut decoder = VideoDecoder::new().unwrap();
    for (clip, size) in clips.iter().zip([(640, 360), (1280, 720), (320, 240)]) {
        for unit in clip {
            let frame = decoder.show(unit).expect("a picture");
            assert_eq!((frame.width, frame.height), size);
        }
    }
    assert!(decoder.is_hardware());
}

#[test]
fn a_session_lost_to_sleep_comes_back_once_then_openh264_takes_over() {
    let clip = untagged_clip(320, 240, 3);
    if !hardware(&clip[0]) {
        return;
    }
    let mut decoder = VideoDecoder::new().unwrap();
    assert!(decoder.show(&clip[0]).is_some());
    decoder.end_session();
    assert!(decoder.show(&clip[1]).is_none() && decoder.awaiting_keyframe(), "a new session needs a keyframe");
    assert!(decoder.show(&clip[0]).is_some() && decoder.show(&clip[1]).is_some());
    decoder.end_session();
    assert!(decoder.show(&clip[0]).is_some() && decoder.is_hardware(), "at a keyframe nothing is missed");
    // Lost, and lost again before the next session showed a picture.
    decoder.end_session();
    assert!(decoder.show(&clip[1]).is_none());
    decoder.open_ended_session(&clip[0]);
    assert!(decoder.show(&clip[0]).is_some() && !decoder.is_hardware());
}

#[test]
fn a_picture_held_back_can_be_shown_later() {
    let clip = untagged_clip(320, 240, 3);
    for (mut decoder, mut reference) in [(VideoDecoder::new().unwrap(), VideoDecoder::software()), (VideoDecoder::software(), VideoDecoder::software())] {
        assert!(matches!(decoder.decode(&clip[0], false), Shown::Held) && matches!(decoder.decode(&clip[1], false), Shown::Held));
        reference.show(&clip[0]);
        let (held, expected) = (decoder.held().expect("the newest"), reference.show(&clip[1]).unwrap());
        assert!(picked(&held).iter().flatten().zip(picked(&expected).iter().flatten()).all(|(a, b)| a.abs_diff(*b) <= 3));
        assert!(decoder.held().is_none(), "once");
        assert!(decoder.show(&clip[2]).is_some() && decoder.held().is_none(), "the pictures after it still have their reference");
    }
}

// `cargo test --release --bin waffle -- --ignored bench_decode --nocapture`
#[test]
#[ignore]
fn bench_decode() {
    for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
        let clip = own_clip(w, h, 60);
        for (name, mut decoder) in [("hardware", VideoDecoder::new().unwrap()), ("OpenH264", VideoDecoder::software())] {
            decoder.show(&clip[0]);
            for (shown, what) in [(true, "shown"), (false, "held back")] {
                decoder.decode(&clip[0], shown);
                let mut took: Vec<_> = clip[1..].iter().map(|unit| {
                    let started = std::time::Instant::now();
                    decoder.decode(unit, shown);
                    started.elapsed()
                }).collect();
                took.sort_unstable();
                eprintln!("BENCH {name} {w}x{h} {what}: best {:?}, median {:?}", took[0], took[took.len() / 2]);
            }
        }
    }
}
