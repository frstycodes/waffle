// Writes the MP4 through Media Foundation's sink writer, which encodes the pictures as H.264 and takes the sound as it is.
use std::path::Path;

use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::{HSTRING, Result as Done},
};

use super::{
    Plan,
    own::{Format, Output, SoundFormat, reencode},
};

// Media Foundation counts time in tenths of a microsecond.
const TICKS: i64 = 10;
// AAC-LC up to level 2: two channels at 48 kHz.
const AAC_PROFILE: u32 = 0x29;
// How far a busy moment may go over the average, which is what the file's size is planned from.
const PEAK: f64 = 1.5;

/// Writes `range` (start, end in seconds; the whole video when None) of `path` to `out` as planned, calling
/// `progress` with 0..1 as it goes.
pub fn transcode(path: &Path, out: &Path, plan: &Plan, range: Option<(f64, f64)>, progress: impl Fn(f32)) -> Result<(), String> {
    let running = Running::start()?;
    let file = reencode(path, plan, range, progress, |format| Mp4::create(out, format).map_err(|e| failed(&e)))?;
    // SAFETY: a live writer; nothing is written after this.
    let finished = unsafe { file.writer.Finalize() }.map_err(|e| failed(&e));
    drop((file, running));
    finished
}

fn failed(error: &windows::core::Error) -> String {
    format!("Windows couldn't encode it: {}", error.message())
}

// Media Foundation, up for as long as this is held.
struct Running;

impl Running {
    fn start() -> Result<Self, String> {
        // SAFETY: start-up calls, matched in Drop.
        unsafe {
            // An error just means COM is already set up on this thread.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| failed(&e))?;
        }
        Ok(Self)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: matches the start.
        _ = unsafe { MFShutdown() };
    }
}

struct Mp4 {
    writer: IMFSinkWriter,
    video: u32,
    sound: u32,
    lasts: i64,
}

impl Mp4 {
    fn create(path: &Path, format: &Format) -> Done<Self> {
        _ = std::fs::remove_file(path);
        // SAFETY: calls on objects made here, with arguments that live for each.
        unsafe {
            let options = attributes()?;
            // The index at the front, so the video starts playing before all of it has loaded. Moving it there reads
            // the file back, which the write-only stream made from a bare address refuses once it's all encoded.
            options.SetUINT32(&MF_MPEG4SINK_MOOV_BEFORE_MDAT, 1)?;
            options.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            let file = MFCreateFile(MF_ACCESSMODE_READWRITE, MF_OPENMODE_DELETE_IF_EXIST, MF_FILEFLAGS_NONE, &HSTRING::from(path))?;
            let writer = MFCreateSinkWriterFromURL(None, &file, &options)?;

            let encoded = video(MFVideoFormat_H264, format)?;
            encoded.SetUINT32(&MF_MT_AVG_BITRATE, format.video_bps)?;
            encoded.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let video_stream = writer.AddStream(&encoded)?;
            let how = attributes()?;
            how.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32)?;
            how.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, format.video_bps)?;
            how.SetUINT32(&CODECAPI_AVEncCommonMaxBitRate, (f64::from(format.video_bps) * PEAK) as u32)?;
            writer.SetInputMediaType(video_stream, &video(MFVideoFormat_NV12, format)?, &how)?;

            let mut sound_stream = 0;
            if let Some(sound) = &format.sound {
                let aac = sound_type(sound)?;
                sound_stream = writer.AddStream(&aac)?;
                writer.SetInputMediaType(sound_stream, &aac, None)?;
            }
            writer.BeginWriting()?;
            Ok(Self { writer, video: video_stream, sound: sound_stream, lasts: (10_000_000. / format.fps.max(1.)) as i64 })
        }
    }

    fn write(&self, stream: u32, at: i64, lasts: i64, data: &[u8]) -> Result<(), String> {
        // SAFETY: the buffer is locked only while the data, which it was made to hold, is copied in.
        let written = unsafe {
            (|| {
                let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
                let mut into = std::ptr::null_mut();
                buffer.Lock(&mut into, None, None)?;
                std::ptr::copy_nonoverlapping(data.as_ptr(), into, data.len());
                buffer.Unlock()?;
                buffer.SetCurrentLength(data.len() as u32)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(at * TICKS)?;
                sample.SetSampleDuration(lasts)?;
                self.writer.WriteSample(stream, &sample)
            })()
        };
        written.map_err(|e| failed(&e))
    }
}

impl Output for Mp4 {
    fn picture(&mut self, at: i64, nv12: &[u8]) -> Result<(), String> {
        self.write(self.video, at, self.lasts, nv12)
    }

    fn sound(&mut self, at: i64, packet: &[u8]) -> Result<(), String> {
        let lasts = crate::voice::clips::aac::FRAMES as i64 * 10_000_000 / i64::from(crate::playback::SOUND_RATE);
        self.write(self.sound, at, lasts, packet)
    }

    fn end_sound(&mut self) -> Result<(), String> {
        // SAFETY: a live writer and a stream of its own.
        unsafe { self.writer.NotifyEndOfSegment(self.sound) }.map_err(|e| failed(&e))
    }
}

unsafe fn attributes() -> Done<IMFAttributes> {
    let mut made = None;
    // SAFETY: the pointer lives for the call.
    unsafe { MFCreateAttributes(&mut made, 3) }?;
    made.ok_or_else(|| windows::Win32::Foundation::E_FAIL.into())
}

unsafe fn video(subtype: windows::core::GUID, format: &Format) -> Done<IMFMediaType> {
    let pair = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
    let matrix = if format.hd_colour { MFVideoTransferMatrix_BT709 } else { MFVideoTransferMatrix_BT601 };
    // SAFETY: setters on a type made here.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(format.width, format.height))?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pair((format.fps.max(1.) * 1000.).round() as u32, 1000))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        kind.SetUINT32(&MF_MT_YUV_MATRIX, matrix.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(kind)
    }
}

unsafe fn sound_type(sound: &SoundFormat) -> Done<IMFMediaType> {
    // What follows WAVEFORMATEX in HEAACWAVEINFO: raw packets, the profile, and nothing else said; then the AAC set-up.
    let mut set_up = vec![0, 0, AAC_PROFILE as u8, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    set_up.extend(rusty_aac::audio_specific_config_bytes(sound.rate, sound.channels));
    // SAFETY: setters on a type made here.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, sound.rate)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, u32::from(sound.channels))?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, sound.bps / 8)?;
        kind.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 1)?;
        kind.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        kind.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, AAC_PROFILE)?;
        kind.SetBlob(&MF_MT_USER_DATA, &set_up)?;
        Ok(kind)
    }
}
