// Re-encoding a video to a planned size and bitrate (and optionally a clip of it) with AVFoundation: a reader
// decodes, a writer encodes H.264 and AAC into an MP4. Blocking: call from a background task.
// GAP: macOS only. Windows needs the same over Media Foundation's source reader and sink writer; until then a
// video over the limit there keeps the too-big error.
#![allow(deprecated)] // the synchronous track, duration and finish calls: this runs on its own thread anyway

use std::{path::Path, thread, time::Duration};

use objc2::{rc::Retained, runtime::AnyObject};
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVAssetWriter, AVAssetWriterInput, AVAssetWriterStatus, AVFileTypeMPEG4, AVMediaTypeAudio,
    AVMediaTypeVideo, AVURLAsset, AVVideoAverageBitRateKey, AVVideoCodecKey, AVVideoCodecTypeH264, AVVideoCompressionPropertiesKey, AVVideoHeightKey, AVVideoScalingModeKey,
    AVVideoScalingModeResizeAspectFill, AVVideoWidthKey,
};
use objc2_core_media::{CMTime, CMTimeRange};
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use super::watch::Plan;

// kAudioFormatLinearPCM and kAudioFormatMPEG4AAC, as AudioToolbox spells them.
const LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
const AAC: u32 = u32::from_be_bytes(*b"aac ");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Probe {
    pub width: u32,
    pub height: u32,
    pub secs: f64,
    // The source's own video bitrate: re-encoding above it only wastes bytes.
    pub video_bps: u32,
}

pub fn probe(path: &Path) -> Result<Probe, String> {
    let asset = open(path);
    let track = video_track(&asset)?;
    let size = unsafe { track.naturalSize() };
    let secs = unsafe { asset.duration().seconds() };
    if !secs.is_finite() || secs <= 0. {
        return Err("its length can't be read".into());
    }
    Ok(Probe { width: size.width.abs() as u32, height: size.height.abs() as u32, secs, video_bps: unsafe { track.estimatedDataRate() } as u32 })
}

/// Writes `range` (start, end in seconds; the whole video when None) of `path` to `out` as planned, calling
/// `progress` with 0..1 as it goes.
pub fn transcode(path: &Path, out: &Path, plan: &Plan, range: Option<(f64, f64)>, progress: impl Fn(f32)) -> Result<(), String> {
    let asset = open(path);
    let video = video_track(&asset)?;
    let audio = unsafe { asset.tracksWithMediaType(AVMediaTypeAudio.expect("AVFoundation defines the audio media type")) }.firstObject();
    let total = unsafe { asset.duration().seconds() };
    let (start, end) = range.unwrap_or((0., total));
    let reader = unsafe { AVAssetReader::assetReaderWithAsset_error(&asset) }.map_err(|e| e.localizedDescription().to_string())?;
    unsafe { reader.setTimeRange(CMTimeRange { start: secs(start), duration: secs(end - start) }) };
    let _ = std::fs::remove_file(out);
    let url = NSURL::fileURLWithPath(&NSString::from_str(&out.to_string_lossy()));
    let writer = unsafe { AVAssetWriter::assetWriterWithURL_fileType_error(&url, AVFileTypeMPEG4.expect("AVFoundation defines the MP4 file type")) }
        .map_err(|e| e.localizedDescription().to_string())?;
    unsafe { writer.setShouldOptimizeForNetworkUse(true) };

    let source_bps = unsafe { video.estimatedDataRate() } as u32;
    let video_bps = if source_bps > 0 { plan.video_bps.min(source_bps) } else { plan.video_bps };
    let mut lanes = vec![lane(&reader, &writer, &video, decoded_video(), encoded_video(plan, video_bps))?];
    unsafe { lanes[0].1.setTransform(video.preferredTransform()) };
    if let Some(audio) = &audio {
        lanes.push(lane(&reader, &writer, audio, decoded_audio(), encoded_audio(plan.audio_bps))?);
    }
    if !unsafe { reader.startReading() } || !unsafe { writer.startWriting() } {
        return Err(failure(&reader, &writer));
    }
    unsafe { writer.startSessionAtSourceTime(secs(start)) };
    if pump(&lanes, |at| progress((((at - start) / (end - start)) as f32).clamp(0., 1.))).is_err() {
        unsafe { reader.cancelReading() };
        return Err(failure(&reader, &writer));
    }
    if unsafe { reader.status() } == AVAssetReaderStatus::Failed {
        unsafe { writer.cancelWriting() };
        return Err(failure(&reader, &writer));
    }
    if !unsafe { writer.finishWriting() } || unsafe { writer.status() } != AVAssetWriterStatus::Completed {
        return Err(failure(&reader, &writer));
    }
    Ok(())
}

/// `n` frames spread across the video, each `height` pixels tall and turned upright, as BGRA for gpui.
pub fn frames(path: &Path, n: usize, height: u32) -> Vec<image::RgbaImage> {
    let asset = open(path);
    let Ok(track) = video_track(&asset) else {
        return Vec::new();
    };
    let total = unsafe { asset.duration().seconds() };
    let turn = unsafe { track.preferredTransform() };
    (0..n)
        .filter_map(|i| frame_at(&asset, &track, total * (i as f64 + 0.5) / n as f64))
        .map(|f| upright(f, turn.b, turn.a))
        .map(|f| {
            let width = (f.width() as f64 * height as f64 / f.height().max(1) as f64).round().max(1.) as u32;
            image::imageops::thumbnail(&f, width, height)
        })
        .collect()
}

/// The frame at `at` seconds, `height` pixels tall and upright: the clip dialog's preview of a handle.
pub fn still(path: &Path, at: f64, height: u32) -> Option<image::RgbaImage> {
    let asset = open(path);
    let track = video_track(&asset).ok()?;
    let turn = unsafe { track.preferredTransform() };
    let f = upright(frame_at(&asset, &track, at)?, turn.b, turn.a);
    let width = (f.width() as f64 * height as f64 / f.height().max(1) as f64).round().max(1.) as u32;
    Some(image::imageops::thumbnail(&f, width, height))
}

// The first frame at or after `at`, read through its own short-lived reader.
fn frame_at(asset: &AVURLAsset, track: &AVAssetTrack, at: f64) -> Option<image::RgbaImage> {
    let reader = unsafe { AVAssetReader::assetReaderWithAsset_error(asset) }.ok()?;
    unsafe { reader.setTimeRange(CMTimeRange { start: secs(at), duration: secs(1.) }) };
    let key: &NSString = unsafe { &*(kCVPixelBufferPixelFormatTypeKey as *const _ as *const NSString) };
    let settings = dict(&[(key, &NSNumber::new_u32(kCVPixelFormatType_32BGRA))]);
    let output = unsafe { AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(track, Some(&settings)) };
    if !unsafe { reader.canAddOutput(&output) } {
        return None;
    }
    unsafe { reader.addOutput(&output) };
    if !unsafe { reader.startReading() } {
        return None;
    }
    let sample = unsafe { output.copyNextSampleBuffer() }?;
    unsafe { reader.cancelReading() };
    // SAFETY: the image buffer is retained for this block, and read only while it's locked.
    unsafe {
        let image = sample.image_buffer()?;
        if CVPixelBufferLockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return None;
        }
        let (width, height, stride) = (CVPixelBufferGetWidth(&image), CVPixelBufferGetHeight(&image), CVPixelBufferGetBytesPerRow(&image));
        let base = CVPixelBufferGetBaseAddress(&image).cast::<u8>();
        let frame = (!base.is_null()).then(|| {
            let pixels = std::slice::from_raw_parts(base, stride * height);
            let rows: Vec<u8> = pixels.chunks(stride).flat_map(|row| &row[..width * 4]).copied().collect();
            image::RgbaImage::from_raw(width as u32, height as u32, rows)
        });
        CVPixelBufferUnlockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly);
        frame.flatten()
    }
}

// Phone video is stored sideways with a rotation to apply: `b` and `a` of its transform say which.
fn upright(frame: image::RgbaImage, b: f64, a: f64) -> image::RgbaImage {
    match (b.round() as i32, a.round() as i32) {
        (1, _) => image::imageops::rotate90(&frame),
        (-1, _) => image::imageops::rotate270(&frame),
        (_, -1) => image::imageops::rotate180(&frame),
        _ => frame,
    }
}

type Lane = (Retained<AVAssetReaderTrackOutput>, Retained<AVAssetWriterInput>, bool);

// Moves samples from each reader output to its writer input, round robin, until every lane is drained. The
// writer interleaves tracks, so it stops taking video until audio catches up: a lane that isn't ready waits.
// Err when the writer refuses a sample: its own error says why.
fn pump(lanes: &[Lane], progress: impl Fn(f64)) -> Result<(), ()> {
    let mut done = vec![false; lanes.len()];
    while done.iter().any(|d| !d) {
        let mut moved = false;
        for (i, (output, input, is_video)) in lanes.iter().enumerate() {
            while !done[i] && unsafe { input.isReadyForMoreMediaData() } {
                let Some(sample) = (unsafe { output.copyNextSampleBuffer() }) else {
                    unsafe { input.markAsFinished() };
                    done[i] = true;
                    break;
                };
                if !unsafe { input.appendSampleBuffer(&sample) } {
                    return Err(());
                }
                if *is_video {
                    progress(unsafe { sample.presentation_time_stamp().seconds() });
                }
                moved = true;
            }
        }
        if !moved {
            thread::sleep(Duration::from_millis(5));
        }
    }
    Ok(())
}

fn lane(
    reader: &AVAssetReader,
    writer: &AVAssetWriter,
    track: &AVAssetTrack,
    decoded: Retained<NSDictionary<NSString, AnyObject>>,
    encoded: Retained<NSDictionary<NSString, AnyObject>>,
) -> Result<Lane, String> {
    let output = unsafe { AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(track, Some(&decoded)) };
    unsafe { output.setAlwaysCopiesSampleData(false) };
    let media = unsafe { track.mediaType() };
    let input = unsafe { AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(&media, Some(&encoded)) };
    unsafe { input.setExpectsMediaDataInRealTime(false) };
    if !unsafe { reader.canAddOutput(&output) } || !unsafe { writer.canAddInput(&input) } {
        return Err("this video's format can't be re-encoded".into());
    }
    unsafe {
        reader.addOutput(&output);
        writer.addInput(&input);
    }
    let is_video = Some(&*media) == unsafe { AVMediaTypeVideo };
    Ok((output, input, is_video))
}

fn open(path: &Path) -> Retained<AVURLAsset> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) }
}

fn video_track(asset: &AVURLAsset) -> Result<Retained<AVAssetTrack>, String> {
    unsafe { asset.tracksWithMediaType(AVMediaTypeVideo.expect("AVFoundation defines the video media type")) }
        .firstObject()
        .ok_or_else(|| "it has no video".to_owned())
}

fn decoded_video() -> Retained<NSDictionary<NSString, AnyObject>> {
    let key: &NSString = unsafe { &*(kCVPixelBufferPixelFormatTypeKey as *const _ as *const NSString) };
    dict(&[(key, &NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange))])
}

fn encoded_video(plan: &Plan, video_bps: u32) -> Retained<NSDictionary<NSString, AnyObject>> {
    let key = |k: Option<&'static NSString>| k.expect("AVFoundation defines its video settings keys");
    let compression = dict(&[(key(unsafe { AVVideoAverageBitRateKey }), &NSNumber::new_u32(video_bps))]);
    unsafe {
        dict(&[
            (key(AVVideoCodecKey), AVVideoCodecTypeH264.expect("AVFoundation defines H.264")),
            (key(AVVideoWidthKey), &NSNumber::new_u32(plan.width)),
            (key(AVVideoHeightKey), &NSNumber::new_u32(plan.height)),
            (key(AVVideoScalingModeKey), key(AVVideoScalingModeResizeAspectFill)),
            (key(AVVideoCompressionPropertiesKey), &compression),
        ])
    }
}

// AVFAudio's settings keys are strings equal to their names; this crate doesn't bind them.
fn decoded_audio() -> Retained<NSDictionary<NSString, AnyObject>> {
    dict(&[(&NSString::from_str("AVFormatIDKey"), &NSNumber::new_u32(LINEAR_PCM))])
}

// AAC has a floor per channel and rate: stereo at 44.1 kHz refuses 32 kbps, so low rates go mono and lower.
fn encoded_audio(bps: u32) -> Retained<NSDictionary<NSString, AnyObject>> {
    dict(&[
        (&NSString::from_str("AVFormatIDKey"), &NSNumber::new_u32(AAC)),
        (&NSString::from_str("AVNumberOfChannelsKey"), &NSNumber::new_u32(if bps < 96_000 { 1 } else { 2 })),
        (&NSString::from_str("AVSampleRateKey"), &NSNumber::new_f64(if bps <= 32_000 { 22_050. } else { 44_100. })),
        (&NSString::from_str("AVEncoderBitRateKey"), &NSNumber::new_u32(bps)),
    ])
}

fn dict(pairs: &[(&NSString, &dyn AsRef<AnyObject>)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<&NSString> = pairs.iter().map(|(k, _)| *k).collect();
    let values: Vec<&AnyObject> = pairs.iter().map(|(_, v)| v.as_ref()).collect();
    NSDictionary::from_slices(&keys, &values)
}

fn secs(s: f64) -> CMTime {
    unsafe { CMTime::with_seconds(s, 600) }
}

fn failure(reader: &AVAssetReader, writer: &AVAssetWriter) -> String {
    let error = unsafe { writer.error().or_else(|| reader.error()) };
    error.map_or_else(|| "it couldn't be re-encoded".into(), |e| e.localizedDescription().to_string())
}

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
            let Some(plan) = super::super::watch::plan(p.width, p.height, secs, limit) else { continue };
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
