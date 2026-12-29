// AAC from macOS's own encoder.
use std::{ffi::c_void, ptr::NonNull};

use objc2_audio_toolbox::{AudioConverterDispose, AudioConverterFillComplexBuffer, AudioConverterNew, AudioConverterRef, AudioConverterSetProperty, kAudioConverterEncodeBitRate};
use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioStreamBasicDescription, AudioStreamPacketDescription, kAudioFormatLinearPCM, kAudioFormatMPEG4AAC, kLinearPCMFormatFlagIsPacked, kLinearPCMFormatFlagIsSignedInteger};

use super::{AAC_BITRATE, AAC_FRAMES};
use crate::voice::audio::SAMPLE_RATE;

// The encoder's lead-in, in packets: silence it puts before the first sample. The 64 samples left over are 1 ms.
const AAC_LEAD: usize = 2;
const PACKET_BYTES: usize = 1536;

struct Converter(AudioConverterRef);

impl Drop for Converter {
    fn drop(&mut self) {
        // SAFETY: made by `AudioConverterNew` and disposed of once, here.
        unsafe { AudioConverterDispose(self.0) };
    }
}

// What the converter reads from: the samples, and how many of them it has had.
struct Source<'a> {
    pcm: &'a [i16],
    at: usize,
}

unsafe extern "C-unwind" fn feed(_: AudioConverterRef, frames: NonNull<u32>, data: NonNull<AudioBufferList>, _: *mut *mut AudioStreamPacketDescription, source: *mut c_void) -> i32 {
    // SAFETY: the converter calls this only inside `AudioConverterFillComplexBuffer`, with the `Source` handed to it
    // there and a list of one buffer; the samples outlive the call.
    unsafe {
        let source = &mut *source.cast::<Source>();
        let left = (source.pcm.len() - source.at) / 2;
        let given = left.min(frames.read() as usize);
        let buffer = &mut (*data.as_ptr()).mBuffers[0];
        buffer.mNumberChannels = 2;
        buffer.mDataByteSize = (given * 4) as u32;
        buffer.mData = source.pcm.as_ptr().add(source.at).cast_mut().cast();
        source.at += given * 2;
        // None given ends the stream.
        frames.write(given as u32);
    }
    0
}

pub(super) fn encode_aac(pcm: &[i16]) -> Result<Vec<Vec<u8>>, String> {
    let mut from = AudioStreamBasicDescription {
        mSampleRate: f64::from(SAMPLE_RATE),
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kLinearPCMFormatFlagIsSignedInteger | kLinearPCMFormatFlagIsPacked,
        mBytesPerPacket: 4,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4,
        mChannelsPerFrame: 2,
        mBitsPerChannel: 16,
        mReserved: 0,
    };
    let mut to = AudioStreamBasicDescription {
        mSampleRate: f64::from(SAMPLE_RATE),
        mFormatID: kAudioFormatMPEG4AAC,
        mFormatFlags: 0,
        mBytesPerPacket: 0,
        mFramesPerPacket: AAC_FRAMES as u32,
        mBytesPerFrame: 0,
        mChannelsPerFrame: 2,
        mBitsPerChannel: 0,
        mReserved: 0,
    };
    let mut made: AudioConverterRef = std::ptr::null_mut();
    // SAFETY: the pointers live for the call.
    let status = unsafe { AudioConverterNew(NonNull::from(&mut from), NonNull::from(&mut to), NonNull::from(&mut made)) };
    if status != 0 {
        return Err(format!("no AAC encoder ({status})"));
    }
    let converter = Converter(made);
    let mut bitrate = AAC_BITRATE;
    // SAFETY: the property takes a u32. A refusal leaves the encoder's own rate, which is fine too.
    unsafe { AudioConverterSetProperty(converter.0, kAudioConverterEncodeBitRate, size_of::<u32>() as u32, NonNull::from(&mut bitrate).cast()) };
    let mut source = Source { pcm, at: 0 };
    let mut packets = Vec::with_capacity(pcm.len() / 2 / AAC_FRAMES + AAC_LEAD);
    let mut bytes = [0u8; PACKET_BYTES];
    loop {
        let mut wanted = 1u32;
        let mut described = AudioStreamPacketDescription { mStartOffset: 0, mVariableFramesInPacket: 0, mDataByteSize: 0 };
        let mut list = AudioBufferList { mNumberBuffers: 1, mBuffers: [AudioBuffer { mNumberChannels: 2, mDataByteSize: PACKET_BYTES as u32, mData: bytes.as_mut_ptr().cast() }] };
        // SAFETY: `source`, `bytes` and the rest outlive the call, which fills at most the one packet asked for.
        let status = unsafe { AudioConverterFillComplexBuffer(converter.0, Some(feed), (&raw mut source).cast(), NonNull::from(&mut wanted), NonNull::from(&mut list), &raw mut described) };
        if status != 0 {
            return Err(format!("the sound couldn't be encoded ({status})"));
        }
        if wanted == 0 {
            break;
        }
        packets.push(bytes[..described.mDataByteSize as usize].to_vec());
    }
    packets.drain(..AAC_LEAD.min(packets.len()));
    Ok(packets)
}
