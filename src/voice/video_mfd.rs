// Hardware H.264 decoding on Windows: Microsoft's own decoder (a Media Foundation transform every Windows but the
// N editions carries) running on the graphics card through Direct3D 11. video.rs falls back to OpenH264 when that
// can't be opened or fails, and stays the judge of which units may be decoded at all.
//
// The decoder leaves NV12 textures. Each is copied on the card into one this side may read, and only turned into
// pixels (yuv.rs, so the colours are OpenH264's) when it's to be shown.

use std::{
    mem::ManuallyDrop,
    sync::{Arc, Mutex, Weak},
};

use windows::{
    Win32::{
        Foundation::{E_FAIL, HMODULE},
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::Common::*},
        Media::MediaFoundation::*,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    },
    core::Interface,
};

use super::video::VideoFrame;

const HNS_PER_FRAME: i64 = 10_000_000 / 30;
// Units in a row that may leave without their own picture. Past it the decoder is broken or holding pictures back,
// and a call can't be shown late.
const LATE_LIMIT: u32 = 10;

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    // This unit can't be decoded, nor can those after it until a keyframe.
    Unit(i32),
    // The graphics device is gone, as after a driver update: another can be made at a keyframe.
    Session(i32),
}

// The graphics device every decoder shares, kept while any of them is open.
struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    manager: IMFDXGIDeviceManager,
}

// SAFETY: a D3D11 device and the DXGI device manager are free-threaded, and `Gpu::open` turns on the lock that makes
// the context so.
unsafe impl Send for Gpu {}
// SAFETY: as above.
unsafe impl Sync for Gpu {}

static SHARED: Mutex<Weak<Gpu>> = Mutex::new(Weak::new());

impl Gpu {
    fn shared() -> Result<Arc<Self>, String> {
        let mut shared = SHARED.lock().map_err(|e| e.to_string())?;
        if let Some(gpu) = shared.upgrade().filter(|gpu| gpu.lost().is_none()) {
            return Ok(gpu);
        }
        let gpu = Arc::new(Self::open()?);
        *shared = Arc::downgrade(&gpu);
        Ok(gpu)
    }

    fn open() -> Result<Self, String> {
        let (mut device, mut context, mut manager, mut token) = (None, None, None, 0);
        // SAFETY: plain creation calls; every pointer passed in lives for its call.
        unsafe {
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_VIDEO_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))
                .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
            let (device, context): (ID3D11Device, ID3D11DeviceContext) = device.zip(context).ok_or("no D3D11 device")?;
            let _ = context.cast::<ID3D11Multithread>().map_err(|e| format!("ID3D11Multithread: {e}"))?.SetMultithreadProtected(true);
            MFCreateDXGIDeviceManager(&mut token, &mut manager).map_err(|e| format!("MFCreateDXGIDeviceManager: {e}"))?;
            let manager = manager.ok_or("no DXGI device manager")?;
            manager.ResetDevice(&device, token).map_err(|e| format!("ResetDevice: {e}"))?;
            Ok(Self { device, context, manager })
        }
    }

    // Why the device can't be used any more, if it can't.
    fn lost(&self) -> Option<i32> {
        // SAFETY: a call on a live device.
        unsafe { self.device.GetDeviceRemovedReason() }.err().map(|e| e.code().0)
    }
}

// One decoded picture, in a texture the CPU may read.
pub struct Picture {
    gpu: Arc<Gpu>,
    texture: ID3D11Texture2D,
    crop: Crop,
}

// The part of a texture the picture takes up: the decoder works in whole 16x16 blocks, so 1080 rows come as 1088.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Crop {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

impl Crop {
    fn fits(self, width: usize, height: usize) -> bool {
        self.width > 0 && self.height > 0 && self.x + self.width <= width && self.y + self.height <= height
    }
}

pub struct MfDecoder {
    transform: IMFTransform,
    gpu: Arc<Gpu>,
    crop: Crop,
    // The last picture's copy, reused while the size stays.
    readable: Option<ID3D11Texture2D>,
    // Units given so far, which numbers each one's picture.
    units: i64,
    late: u32,
    #[cfg(test)]
    ended: bool,
}

// SAFETY: the transform and textures are free-threaded, and `&mut self` lets one thread at them at a time.
unsafe impl Send for MfDecoder {}
// SAFETY: as above; a picture is only read, through the context's own lock.
unsafe impl Send for Picture {}

impl MfDecoder {
    // A decoder for any stream; it reads the parameter sets from the stream itself.
    pub fn new(_keyframe: &[u8]) -> Result<Self, String> {
        // SAFETY: COM and Media Foundation start-up on this thread, matched in Drop or here on failure.
        unsafe {
            // S_FALSE / RPC_E_CHANGED_MODE just mean COM is already set up on this thread.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| format!("MFStartup: {e}"))?;
            Self::open().inspect_err(|_| _ = MFShutdown())
        }
    }

    unsafe fn open() -> Result<Self, String> {
        let err = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
        let gpu = Gpu::shared()?;
        // SAFETY: calls on objects made here; each pointer lives for its call.
        unsafe {
            let transform: IMFTransform = CoCreateInstance(&CMSH264DecoderMFT, None, CLSCTX_INPROC_SERVER).map_err(err("H.264 decoder"))?;
            let attributes = transform.GetAttributes().map_err(err("GetAttributes"))?;
            if attributes.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
                return Err("the decoder doesn't take a D3D11 device".into());
            }
            let _ = attributes.SetUINT32(&CODECAPI_AVDecVideoAcceleration_H264, 1);
            // Each picture out as its unit goes in. Without it the decoder holds several back.
            attributes.SetUINT32(&CODECAPI_AVLowLatencyMode, 1).map_err(err("low latency"))?;
            // The device goes in before any media type, which is what decides where it decodes.
            transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, gpu.manager.as_raw() as usize).map_err(err("SET_D3D_MANAGER"))?;
            let input = MFCreateMediaType().map_err(err("input type"))?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(err("input type"))?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).map_err(err("input type"))?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_MixedInterlaceOrProgressive.0 as u32).map_err(err("input type"))?;
            transform.SetInputType(0, &input, 0).map_err(err("SetInputType"))?;
            let crop = choose_nv12(&transform).map_err(err("SetOutputType"))?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0).map_err(err("begin streaming"))?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0).map_err(err("start of stream"))?;
            Ok(Self {
                transform,
                gpu,
                crop,
                readable: None,
                units: 0,
                late: 0,
                #[cfg(test)]
                ended: false,
            })
        }
    }

    // The decoder follows new parameter sets by itself.
    pub fn follows(&mut self, _unit: &[u8]) -> bool {
        true
    }

    // The unit's picture, or None when the decoder gave none.
    pub fn decode(&mut self, unit: &[u8]) -> Result<Option<Picture>, Failure> {
        #[cfg(test)]
        if self.ended {
            return Err(Failure::Session(0));
        }
        let time = self.units * HNS_PER_FRAME;
        self.units += 1;
        // SAFETY: COM calls on objects this struct owns.
        let decoded = unsafe { self.decode_at(unit, time) };
        let (picture, on_time) = decoded.map_err(|e| match self.gpu.lost() {
            Some(reason) => Failure::Session(reason),
            None => Failure::Unit(e.code().0),
        })?;
        self.late = if on_time { 0 } else { self.late + 1 };
        if self.late >= LATE_LIMIT {
            return Err(Failure::Session(MF_E_TRANSFORM_NEED_MORE_INPUT.0));
        }
        Ok(picture)
    }

    #[cfg(test)]
    pub fn end(&mut self) {
        self.ended = true;
    }

    // The newest picture the unit brought out, and whether it's the unit's own.
    unsafe fn decode_at(&mut self, unit: &[u8], time: i64) -> windows::core::Result<(Option<Picture>, bool)> {
        // SAFETY: the buffer is locked only while the unit, which it was made to hold, is copied in.
        unsafe {
            let sample = MFCreateSample()?;
            let buffer = MFCreateMemoryBuffer(unit.len() as u32)?;
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None)?;
            std::ptr::copy_nonoverlapping(unit.as_ptr(), data, unit.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(unit.len() as u32)?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(HNS_PER_FRAME)?;
            // Never refused for want of room: every unit's output is taken before the next goes in.
            self.transform.ProcessInput(0, &sample, 0)?;
        }
        let mut newest = None;
        // SAFETY: as this function's caller promises.
        while let Some(sample) = unsafe { self.take_output() }? {
            newest = Some(sample);
        }
        let Some(sample) = newest else { return Ok((None, false)) };
        // SAFETY: reads on a live sample, then a copy between textures of one device.
        unsafe {
            if sample.GetUINT32(&MFSampleExtension_FrameCorruption).unwrap_or(0) != 0 {
                return Err(MF_E_INVALID_STREAM_DATA.into());
            }
            Ok((Some(self.readable_copy(&sample)?), sample.GetSampleTime()? == time))
        }
    }

    // The next decoded sample, or None once the decoder wants more input.
    unsafe fn take_output(&mut self) -> windows::core::Result<Option<IMFSample>> {
        loop {
            // SAFETY: one output buffer, whose sample and events are taken back below whatever the call says.
            let (result, sample) = unsafe {
                let info = self.transform.GetOutputStreamInfo(0)?;
                let provides = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
                // The decoder brings its own samples when it decodes on the card. Otherwise it's a software
                // decoder with nothing over OpenH264.
                if !provides {
                    return Err(E_FAIL.into());
                }
                let mut buffers = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: ManuallyDrop::new(None), dwStatus: 0, pEvents: ManuallyDrop::new(None) }];
                let result = self.transform.ProcessOutput(0, &mut buffers, &mut 0);
                let [buffer] = buffers;
                drop(ManuallyDrop::into_inner(buffer.pEvents));
                (result, ManuallyDrop::into_inner(buffer.pSample))
            };
            match result {
                Ok(()) => return Ok(sample),
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                // The first picture's real size, or a new one mid-stream.
                // SAFETY: a call on our own transform.
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.crop = unsafe { choose_nv12(&self.transform) }?,
                Err(e) => return Err(e),
            }
        }
    }

    // The decoder's textures are its own, reused for later pictures and out of the CPU's reach.
    unsafe fn readable_copy(&mut self, sample: &IMFSample) -> windows::core::Result<Picture> {
        // SAFETY: the resource is asked for by its own interface; the copy is between live textures alike in size
        // and format, the target having been made from the source's description.
        unsafe {
            // Fails for a picture in system memory, which is the decoder's software path.
            let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
            let mut source: Option<ID3D11Texture2D> = None;
            buffer.GetResource(&ID3D11Texture2D::IID, (&raw mut source).cast())?;
            let source = source.ok_or(E_FAIL)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            source.GetDesc(&mut desc);
            // A picture that couldn't be read back fails here, where OpenH264 can still take over.
            if !self.crop.fits(desc.Width as usize, desc.Height as usize) {
                return Err(MF_E_INVALIDMEDIATYPE.into());
            }
            let reusable = self.readable.as_ref().is_some_and(|readable| {
                let mut held = D3D11_TEXTURE2D_DESC::default();
                readable.GetDesc(&mut held);
                (held.Width, held.Height) == (desc.Width, desc.Height)
            });
            let texture = match self.readable.take().filter(|_| reusable) {
                Some(texture) => texture,
                None => {
                    let staging = D3D11_TEXTURE2D_DESC {
                        Width: desc.Width,
                        Height: desc.Height,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_NV12,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Usage: D3D11_USAGE_STAGING,
                        BindFlags: 0,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        MiscFlags: 0,
                    };
                    let mut texture = None;
                    self.gpu.device.CreateTexture2D(&staging, None, Some(&mut texture))?;
                    texture.ok_or(E_FAIL)?
                }
            };
            self.gpu.context.CopySubresourceRegion(&texture, 0, 0, 0, 0, &source, buffer.GetSubresourceIndex()?, None);
            self.readable = Some(texture.clone());
            Ok(Picture { gpu: self.gpu.clone(), texture, crop: self.crop })
        }
    }
}

impl Drop for MfDecoder {
    fn drop(&mut self) {
        // SAFETY: matches the MFStartup in `new`; the transform is released with this struct.
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, 0);
            let _ = MFShutdown();
        }
    }
}

impl Picture {
    pub fn to_frame(&self) -> Option<VideoFrame> {
        let Crop { x, y, width, height } = self.crop;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the texture was made for the CPU to read. While it's mapped its rows lie `RowPitch` apart, the
        // luma's and then half as many of chroma, and the slice is gone before it's unmapped.
        unsafe {
            self.texture.GetDesc(&mut desc);
            self.gpu.context.Map(&self.texture, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).ok()?;
            let (pitch, rows) = (mapped.RowPitch as usize, desc.Height as usize);
            let bgra = (!mapped.pData.is_null()).then(|| {
                let (luma, chroma) = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * (rows + rows / 2)).split_at(pitch * rows);
                super::yuv::nv12_to_bgra(&luma[y * pitch + x..], &chroma[y / 2 * pitch + x / 2 * 2..], pitch, (width, height))
            });
            self.gpu.context.Unmap(&self.texture, 0);
            Some(VideoFrame { width: width as u32, height: height as u32, bgra: bgra? })
        }
    }
}

// Has the decoder write NV12 at the size it now knows, and says which part of that is picture.
unsafe fn choose_nv12(transform: &IMFTransform) -> windows::core::Result<Crop> {
    for index in 0.. {
        // SAFETY: calls on a live transform and the type it hands back. Past the last type it fails, ending the loop.
        unsafe {
            let kind = transform.GetOutputAvailableType(0, index)?;
            if kind.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                transform.SetOutputType(0, &kind, 0)?;
                return Ok(crop_of(&kind));
            }
        }
    }
    Err(E_FAIL.into())
}

unsafe fn crop_of(kind: &IMFMediaType) -> Crop {
    // An MFVideoArea: both offsets as a fraction and a whole number of 16 bits each, then the size.
    let mut area = [0u8; 16];
    // SAFETY: reads into a buffer of the size the attribute has.
    let (named, size) = unsafe { (kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None), kind.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0)) };
    let whole = |at: usize| usize::from(u16::from_le_bytes([area[at], area[at + 1]]));
    let long = |at: usize| u32::from_le_bytes([area[at], area[at + 1], area[at + 2], area[at + 3]]) as usize;
    match named {
        Ok(()) => Crop { x: whole(2), y: whole(6), width: long(8), height: long(12) },
        Err(_) => Crop { x: 0, y: 0, width: (size >> 32) as usize, height: size as u32 as usize },
    }
}
