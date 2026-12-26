// Camera capture through a Media Foundation source reader with video processing on: Windows decodes and
// converts whatever the device sends to RGB32 and copes with padded rows and fractional frame rates
// (29.97 fps), the cases nokhwa drops formats or frames over. The device's largest mode within the
// stream size wins, then its highest frame rate.
use std::{
    sync::mpsc::{self, Sender, TryRecvError},
    thread,
};

use windows::{
    Win32::{
        Media::MediaFoundation::{
            IMF2DBuffer, IMFMediaType, IMFSample, IMFSourceReader, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
            MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_VERSION,
            MFCreateAttributes, MFCreateDeviceSource, MFCreateMediaType, MFCreateSourceReaderFromMediaSource, MFMediaType_Video, MFSTARTUP_LITE, MFShutdown, MFStartup,
            MFVideoFormat_RGB32,
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::{HSTRING, PCWSTR},
};

use super::{super::video::VideoFrame, OnEnd, OnFrame, STOPPED, fit};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

// Capture runs while this is held; dropping it ends the read loop after its current frame.
pub struct Running(#[allow(dead_code)] Sender<()>);

// Opens the device whose symbolic link is `link` and reads frames on a thread of its own.
pub fn start(link: &str, max: (u32, u32), on_frame: OnFrame, on_end: OnEnd) -> Result<Running, String> {
    let (stop, stopped) = mpsc::channel::<()>();
    let (ready_tx, ready_rx) = mpsc::channel();
    let link = link.to_owned();
    thread::Builder::new()
        .name("waffle-camera".into())
        .spawn(move || {
            let mut died = false;
            // SAFETY: COM and Media Foundation are set up for this thread, and shut down after the reader is dropped.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                    return drop(ready_tx.send(Err(format!("MFStartup: {e}"))));
                }
                match open(&link, max) {
                    Ok((reader, size)) => {
                        let _ = ready_tx.send(Ok(()));
                        died = !read_loop(&reader, size, max, &on_frame, &stopped);
                    }
                    Err(e) => drop(ready_tx.send(Err(e))),
                }
                let _ = MFShutdown();
            }
            if died && matches!(stopped.try_recv(), Err(TryRecvError::Empty)) {
                on_end(STOPPED.to_owned());
            }
        })
        .map_err(|e| e.to_string())?;
    ready_rx.recv().map_err(|e| e.to_string())??;
    Ok(Running(stop))
}

// Frame width and height, and the stride from the output type (negative when rows run bottom-up).
#[derive(Clone, Copy)]
struct Size {
    width: u32,
    height: u32,
    stride: i32,
}

unsafe fn open(link: &str, max: (u32, u32)) -> Result<(IMFSourceReader, Size), String> {
    fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
        move |e| format!("{what}: {e}")
    }
    // SAFETY: Media Foundation calls on objects this function owns, with arguments of the declared types.
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 2).map_err(err("attributes"))?;
        let attributes = attributes.ok_or("no attributes")?;
        attributes.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).map_err(err("source type"))?;
        let link = HSTRING::from(link);
        attributes.SetString(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, PCWSTR(link.as_ptr())).map_err(err("symbolic link"))?;
        let source = MFCreateDeviceSource(&attributes).map_err(err("open camera"))?;

        let mut options = None;
        MFCreateAttributes(&mut options, 1).map_err(err("attributes"))?;
        let options = options.ok_or("no attributes")?;
        options.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(err("video processing"))?;
        let reader = MFCreateSourceReaderFromMediaSource(&source, &options).map_err(err("source reader"))?;

        if let Some(native) = best_native_type(&reader, max) {
            reader.SetCurrentMediaType(STREAM, None, &native).map_err(err("camera mode"))?;
        }
        let rgb = MFCreateMediaType().map_err(err("media type"))?;
        rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(err("media type"))?;
        rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(err("media type"))?;
        reader.SetCurrentMediaType(STREAM, None, &rgb).map_err(err("RGB32 output"))?;

        let current = reader.GetCurrentMediaType(STREAM).map_err(err("output type"))?;
        let (width, height) = pair(current.GetUINT64(&MF_MT_FRAME_SIZE).map_err(err("frame size"))?);
        // Media Foundation's RGB default without the attribute is bottom-up.
        let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(-(width as i32 * 4));
        Ok((reader, Size { width, height, stride }))
    }
}

// The device's own mode with the most pixels that still fit `max`, then the highest frame rate.
unsafe fn best_native_type(reader: &IMFSourceReader, (max_w, max_h): (u32, u32)) -> Option<IMFMediaType> {
    let mut best: Option<((u64, u64), IMFMediaType)> = None;
    // SAFETY: reads attributes of the types the reader lists.
    unsafe {
        for i in 0.. {
            let Ok(kind) = reader.GetNativeMediaType(STREAM, i) else { break };
            let Ok(size) = kind.GetUINT64(&MF_MT_FRAME_SIZE) else { continue };
            let (w, h) = pair(size);
            let (num, den) = kind.GetUINT64(&MF_MT_FRAME_RATE).map(pair).unwrap_or((0, 1));
            let fits = u64::from(w <= max_w && h <= max_h);
            // Modes past the stream size rank below every one that fits, smallest first.
            let area = if fits == 1 { u64::from(w) * u64::from(h) } else { u64::MAX - u64::from(w) * u64::from(h) };
            let rank = ((fits << 63) | (area >> 1), u64::from(num) * 1000 / u64::from(den.max(1)));
            if best.as_ref().is_none_or(|(r, _)| rank > *r) {
                best = Some((rank, kind));
            }
        }
    }
    best.map(|(_, kind)| kind)
}

// Media Foundation packs two u32s (width and height, numerator and denominator) high word first.
fn pair(packed: u64) -> (u32, u32) {
    ((packed >> 32) as u32, packed as u32)
}

// Reads until asked to stop (true), or until the device stops by itself, as an unplugged one does (false).
unsafe fn read_loop(reader: &IMFSourceReader, size: Size, max: (u32, u32), on_frame: &OnFrame, stopped: &mpsc::Receiver<()>) -> bool {
    // A device that never yields a usable frame would otherwise fail without a word.
    let mut reported = false;
    while matches!(stopped.try_recv(), Err(TryRecvError::Empty)) {
        let (mut flags, mut sample): (u32, Option<IMFSample>) = (0, None);
        // SAFETY: ReadSample fills the two out-pointers, which outlive the call.
        if let Err(e) = unsafe { reader.ReadSample(STREAM, 0, None, Some(&mut flags), None, Some(&mut sample)) } {
            eprintln!("camera: {e}");
            return false;
        }
        if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
            eprintln!("camera: the device stopped (flags {flags:#x})");
            return false;
        }
        let Some(sample) = sample else { continue };
        // SAFETY: the sample is held for the call.
        match unsafe { frame(&sample, size, max) } {
            Ok(frame) => on_frame(frame),
            Err(e) if !reported => {
                reported = true;
                eprintln!("camera: {e}");
            }
            Err(_) => {}
        }
    }
    true
}

// The sample's pixels, first row first whichever way the buffer runs, scaled to fit `max`.
unsafe fn frame(sample: &IMFSample, size: Size, max: (u32, u32)) -> Result<VideoFrame, String> {
    // SAFETY: the buffer's memory is read only between its Lock and Unlock.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer().map_err(|e| e.to_string())?;
        let row_bytes = size.width as usize * 4;
        let read = |first: *const u8, pitch: isize, len: usize| {
            let rows = size.height as usize;
            let in_bounds = |y: usize| {
                let start = y as isize * pitch;
                let end = start + row_bytes as isize;
                // A pitch from the reader that runs past the buffer reads as black rather than out of bounds.
                let base_offset = if pitch < 0 { (rows as isize - 1) * -pitch } else { 0 };
                (base_offset + start >= 0 && (base_offset + end) as usize <= len).then(|| std::slice::from_raw_parts(first.offset(start), row_bytes))
            };
            fit(size.width, size.height, max, false, |y| in_bounds(y).unwrap_or(&[]))
        };
        if let Ok(two_d) = windows::core::Interface::cast::<IMF2DBuffer>(&buffer) {
            let (mut first, mut pitch) = (std::ptr::null_mut(), 0i32);
            two_d.Lock2D(&mut first, &mut pitch).map_err(|e| e.to_string())?;
            let len = (size.height as usize).saturating_mul(pitch.unsigned_abs() as usize);
            let frame = read(first, pitch as isize, len);
            let _ = two_d.Unlock2D();
            return Ok(frame);
        }
        let (mut base, mut len) = (std::ptr::null_mut(), 0u32);
        buffer.Lock(&mut base, None, Some(&mut len)).map_err(|e| e.to_string())?;
        let pitch = size.stride as isize;
        let first = if pitch < 0 { base.offset((size.height as isize - 1) * -pitch) } else { base };
        let frame = read(first, pitch, len as usize);
        let _ = buffer.Unlock();
        Ok(frame)
    }
}
