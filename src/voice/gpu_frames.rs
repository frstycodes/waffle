// Go Live frames kept on the GPU (Windows). The D3D11 video processor scales the captured texture
// and converts it, so the CPU never reads a full-size frame:
// - to NV12 in a texture from a Media Foundation sample pool, which the hardware encoder reads in
//   place (`Surface`), with a small BGRA copy now and then for the self-view;
// - to BGRA at a given size, read back for OpenH264 when the encoder can't take textures, and for
//   thumbnails.
// A 4K screen to 1080p costs about 0.3 ms of CPU a frame this way, against about 36 ms reading it
// back and shrinking it on the CPU (measured with a spike on an AMD card).

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::Interface,
};

use super::video::VideoFrame;

// Samples the pool may hand out at once: the one being drawn, the three queued for the encoder, the
// send loop's last frame (repeated on a still screen) and what the encoder still holds.
const POOL_SIZE: u32 = 8;
// The self-view is a thumbnail: at most this big, this often.
const PREVIEW_SIZE: (u32, u32) = (960, 540);
const PREVIEW_INTERVAL: Duration = Duration::from_millis(66);

// One encoded-to-be frame in GPU memory, with what the encoder needs to open on the same device.
pub struct Surface {
    pub sample: IMFSample,
    pub manager: IMFDXGIDeviceManager,
    pub adapter_luid: u64,
    pub width: u32,
    pub height: u32,
    pub preview: Option<Arc<VideoFrame>>,
    fallback: Arc<AtomicBool>,
}

// SAFETY: Media Foundation samples and the DXGI device manager are free-threaded, and the device
// under them is multithread-protected (`Scaler::new`).
unsafe impl Send for Surface {}
// SAFETY: as above; the encoder only reads the sample.
unsafe impl Sync for Surface {}

impl Surface {
    // The encoder can't take textures: the capture sends pixels from the next frame on.
    pub fn give_up(&self) {
        self.fallback.store(true, Ordering::Relaxed);
    }
}

pub struct Scaler {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video_device: ID3D11VideoDevice,
    video: ID3D11VideoContext1,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    source: (u32, u32),
    // Set once the capture texture can't be bound directly; frames are copied here first.
    copy: Option<ID3D11Texture2D>,
    // lint-allow(unbounded-growth): keyed by capture texture, cleared past a handful (the frame pool reuses two or three)
    inputs: HashMap<usize, ID3D11VideoProcessorInputView>,
    nv12: Option<Nv12Pool>,
    // lint-allow(unbounded-growth): one entry per output size asked for: the stream size and the preview size
    readbacks: HashMap<(u32, u32), Readback>,
    last_preview: Option<Instant>,
}

struct Nv12Pool {
    allocator: IMFVideoSampleAllocatorEx,
    manager: IMFDXGIDeviceManager,
    adapter_luid: u64,
    size: (u32, u32),
    // lint-allow(unbounded-growth): one view per pooled texture, POOL_SIZE at most
    views: HashMap<(usize, u32), ID3D11VideoProcessorOutputView>,
}

struct Readback {
    target: ID3D11Texture2D,
    view: ID3D11VideoProcessorOutputView,
    staging: ID3D11Texture2D,
}

impl Scaler {
    // For frames `source` big on the capture device; fails where the driver has no video processor.
    pub fn new(device: &ID3D11Device, context: &ID3D11DeviceContext, source: (u32, u32), output: (u32, u32), fps: u32) -> Result<Self, String> {
        // SAFETY: COM calls on interfaces this function holds; every pointer passed lives for the call.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(text("MFStartup"))?;
            // The hardware encoder uses the device from its own threads.
            let _ = context.cast::<ID3D11Multithread>().map_err(text("ID3D11Multithread"))?.SetMultithreadProtected(true);
            let video_device: ID3D11VideoDevice = device.cast().map_err(text("ID3D11VideoDevice"))?;
            let video: ID3D11VideoContext1 = context.cast().map_err(text("ID3D11VideoContext1"))?;
            let rate = DXGI_RATIONAL { Numerator: fps.max(1), Denominator: 1 };
            // Sizes here are hints for picking the processor; each blit sets its own rectangles.
            let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: source.0,
                InputHeight: source.1,
                OutputFrameRate: rate,
                OutputWidth: output.0,
                OutputHeight: output.1,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            };
            let enumerator = video_device.CreateVideoProcessorEnumerator(&content).map_err(text("CreateVideoProcessorEnumerator"))?;
            let processor = video_device.CreateVideoProcessor(&enumerator, 0).map_err(text("CreateVideoProcessor"))?;
            video.VideoProcessorSetStreamColorSpace1(&processor, 0, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
            video.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            Ok(Self {
                device: device.clone(),
                context: context.clone(),
                video_device,
                video,
                enumerator,
                processor,
                source,
                copy: None,
                inputs: HashMap::new(),
                nv12: None,
                readbacks: HashMap::new(),
                last_preview: None,
            })
        }
    }

    pub fn source(&self) -> (u32, u32) {
        self.source
    }

    // The frame as NV12 at `size` for the hardware encoder, with a self-view thumbnail when one is due.
    // None when every pooled texture is still in use (the frame is skipped).
    pub fn surface(&mut self, frame: &ID3D11Texture2D, size: (u32, u32), fallback: &Arc<AtomicBool>) -> Result<Option<Surface>, String> {
        let input = self.input(frame)?;
        let pool = match &mut self.nv12 {
            Some(pool) if pool.size == size => pool,
            _ => self.nv12.insert(Nv12Pool::new(&self.device, size)?),
        };
        // SAFETY: COM calls on interfaces this scaler owns, on the capture thread.
        let sample = match unsafe { pool.allocator.AllocateSample() } {
            Ok(sample) => sample,
            Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(None),
            Err(e) => return Err(format!("AllocateSample: {e}")),
        };
        let view = pool.view(&self.video_device, &self.enumerator, &sample)?;
        let (manager, adapter_luid) = (pool.manager.clone(), pool.adapter_luid);
        self.blit(&input, &view, size, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601)?;
        let preview = match self.last_preview.is_none_or(|at| at.elapsed() >= PREVIEW_INTERVAL) {
            true => {
                self.last_preview = Some(Instant::now());
                let (width, height) = super::capture::fit(self.source.0, self.source.1, PREVIEW_SIZE.0, PREVIEW_SIZE.1);
                Some(Arc::new(self.read(&input, (width, height))?))
            }
            false => None,
        };
        Ok(Some(Surface { sample, manager, adapter_luid, width: size.0, height: size.1, preview, fallback: fallback.clone() }))
    }

    // The frame as BGRA pixels at `size`.
    pub fn pixels(&mut self, frame: &ID3D11Texture2D, size: (u32, u32)) -> Result<VideoFrame, String> {
        let input = self.input(frame)?;
        self.read(&input, size)
    }

    fn read(&mut self, input: &ID3D11VideoProcessorInputView, size: (u32, u32)) -> Result<VideoFrame, String> {
        let readback = match self.readbacks.get(&size) {
            Some(readback) => readback.view.clone(),
            None => {
                let made = Readback::new(&self.device, &self.video_device, &self.enumerator, size)?;
                self.readbacks.entry(size).or_insert(made).view.clone()
            }
        };
        self.blit(input, &readback, size, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)?;
        let readback = self.readbacks.get(&size).ok_or("readback texture missing")?;
        // SAFETY: the staging texture is CPU-readable and mapped only for the copy below.
        unsafe {
            self.context.CopyResource(&readback.staging, &readback.target);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&readback.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map_err(text("Map"))?;
            let (row, pitch) = (size.0 as usize * 4, mapped.RowPitch as usize);
            let bytes = std::slice::from_raw_parts(mapped.pData as *const u8, pitch * size.1 as usize);
            let bgra = bytes.chunks(pitch).flat_map(|line| &line[..row]).copied().collect();
            self.context.Unmap(&readback.staging, 0);
            Ok(VideoFrame { width: size.0, height: size.1, bgra })
        }
    }

    // A processor input for this capture texture: bound directly where the driver allows it,
    // otherwise copied into a texture of ours first.
    fn input(&mut self, frame: &ID3D11Texture2D) -> Result<ID3D11VideoProcessorInputView, String> {
        let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } },
        };
        if let Some(copy) = &self.copy {
            // SAFETY: both textures are BGRA at the source size on this device.
            unsafe { self.context.CopyResource(copy, frame) };
            return self.inputs.values().next().cloned().ok_or_else(|| "copy input view missing".into());
        }
        let key = frame.as_raw() as usize;
        if let Some(view) = self.inputs.get(&key) {
            return Ok(view.clone());
        }
        if self.inputs.len() >= 8 {
            self.inputs.clear();
        }
        let mut view = None;
        // SAFETY: a COM call with a descriptor and out-param that live for the call.
        let direct = unsafe { self.video_device.CreateVideoProcessorInputView(frame, &self.enumerator, &desc, Some(&mut view)) };
        if let (Ok(()), Some(view)) = (direct, view) {
            self.inputs.insert(key, view.clone());
            return Ok(view);
        }
        let copy = texture(&self.device, self.source, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0, D3D11_USAGE_DEFAULT, 0)?;
        let mut view = None;
        // SAFETY: as above, on a texture this scaler owns.
        unsafe { self.video_device.CreateVideoProcessorInputView(&copy, &self.enumerator, &desc, Some(&mut view)) }.map_err(text("CreateVideoProcessorInputView"))?;
        let view = view.ok_or("no input view")?;
        self.inputs.clear();
        self.inputs.insert(0, view);
        self.copy = Some(copy);
        self.input(frame)
    }

    fn blit(&self, input: &ID3D11VideoProcessorInputView, output: &ID3D11VideoProcessorOutputView, size: (u32, u32), color_space: DXGI_COLOR_SPACE_TYPE) -> Result<(), String> {
        let source = RECT { left: 0, top: 0, right: self.source.0 as i32, bottom: self.source.1 as i32 };
        let target = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
        // SAFETY: COM calls on this scaler's processor; the stream's input reference is released below.
        unsafe {
            self.video.VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&source));
            self.video.VideoProcessorSetStreamDestRect(&self.processor, 0, true, Some(&target));
            self.video.VideoProcessorSetOutputTargetRect(&self.processor, true, Some(&target));
            self.video.VideoProcessorSetOutputColorSpace1(&self.processor, color_space);
            let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: std::mem::ManuallyDrop::new(Some(input.clone())), ..Default::default() }];
            let blt = self.video.VideoProcessorBlt(&self.processor, output, 0, &streams);
            std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
            blt.map_err(text("VideoProcessorBlt"))
        }
    }
}

impl Drop for Scaler {
    fn drop(&mut self) {
        self.nv12 = None;
        // SAFETY: matches the MFStartup in `new`, after the sample pool is gone.
        let _ = unsafe { MFShutdown() };
    }
}

impl Nv12Pool {
    fn new(device: &ID3D11Device, size: (u32, u32)) -> Result<Self, String> {
        // SAFETY: COM calls on new interfaces; every pointer passed lives for the call.
        unsafe {
            let mut token = 0u32;
            let mut manager = None;
            MFCreateDXGIDeviceManager(&mut token, &mut manager).map_err(text("MFCreateDXGIDeviceManager"))?;
            let manager = manager.ok_or("no DXGI device manager")?;
            manager.ResetDevice(device, token).map_err(text("ResetDevice"))?;
            let mut raw = std::ptr::null_mut();
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut raw).map_err(text("MFCreateVideoSampleAllocatorEx"))?;
            let allocator = IMFVideoSampleAllocatorEx::from_raw(raw);
            allocator.SetDirectXManager(&manager).map_err(text("SetDirectXManager"))?;
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 2).map_err(text("MFCreateAttributes"))?;
            let attributes = attributes.ok_or("no attributes")?;
            attributes.SetUINT32(&MF_SA_D3D11_BINDFLAGS, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32).map_err(text("bind flags"))?;
            attributes.SetUINT32(&MF_SA_D3D11_USAGE, D3D11_USAGE_DEFAULT.0 as u32).map_err(text("usage"))?;
            let kind = MFCreateMediaType().map_err(text("MFCreateMediaType"))?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(text("major type"))?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(text("subtype"))?;
            kind.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(size.0) << 32) | u64::from(size.1)).map_err(text("frame size"))?;
            allocator.InitializeSampleAllocatorEx(2, POOL_SIZE, &attributes, &kind).map_err(text("InitializeSampleAllocatorEx"))?;
            Ok(Self { allocator, manager, adapter_luid: adapter_luid(device)?, size, views: HashMap::new() })
        }
    }

    // The processor output for the pooled texture behind `sample`, made on its first use.
    fn view(&mut self, video_device: &ID3D11VideoDevice, enumerator: &ID3D11VideoProcessorEnumerator, sample: &IMFSample) -> Result<ID3D11VideoProcessorOutputView, String> {
        // SAFETY: COM calls on the sample's own buffer; the texture lives as long as the pool.
        unsafe {
            let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0).and_then(|b| b.cast()).map_err(text("IMFDXGIBuffer"))?;
            let mut resource: Option<ID3D11Texture2D> = None;
            buffer.GetResource(&ID3D11Texture2D::IID, &mut resource as *mut _ as *mut _).map_err(text("GetResource"))?;
            let texture = resource.ok_or("no pooled texture")?;
            let slice = buffer.GetSubresourceIndex().map_err(text("GetSubresourceIndex"))?;
            let key = (texture.as_raw() as usize, slice);
            if let Some(view) = self.views.get(&key) {
                return Ok(view.clone());
            }
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            let view_desc = match desc.ArraySize > 1 {
                true => D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2DARRAY,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2DArray: D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 } },
                },
                false => D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
                },
            };
            let mut view = None;
            video_device.CreateVideoProcessorOutputView(&texture, enumerator, &view_desc, Some(&mut view)).map_err(text("CreateVideoProcessorOutputView"))?;
            let view = view.ok_or("no output view")?;
            self.views.insert(key, view.clone());
            Ok(view)
        }
    }
}

impl Readback {
    fn new(device: &ID3D11Device, video_device: &ID3D11VideoDevice, enumerator: &ID3D11VideoProcessorEnumerator, size: (u32, u32)) -> Result<Self, String> {
        let target = texture(device, size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET.0, D3D11_USAGE_DEFAULT, 0)?;
        let staging = texture(device, size, DXGI_FORMAT_B8G8R8A8_UNORM, 0, D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ.0)?;
        let desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        let mut view = None;
        // SAFETY: a COM call with a descriptor and out-param that live for the call.
        unsafe { video_device.CreateVideoProcessorOutputView(&target, enumerator, &desc, Some(&mut view)) }.map_err(text("CreateVideoProcessorOutputView"))?;
        Ok(Self { target, view: view.ok_or("no output view")?, staging })
    }
}

fn texture(device: &ID3D11Device, size: (u32, u32), format: DXGI_FORMAT, bind: i32, usage: D3D11_USAGE, cpu_access: i32) -> Result<ID3D11Texture2D, String> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: usage,
        BindFlags: bind as u32,
        CPUAccessFlags: cpu_access as u32,
        MiscFlags: 0,
    };
    let mut texture = None;
    // SAFETY: a COM call with a descriptor and out-param that live for the call.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }.map_err(text("CreateTexture2D"))?;
    texture.ok_or_else(|| "no texture".into())
}

// The device's adapter, packed the way MFT_ENUM_ADAPTER_LUID wants it.
fn adapter_luid(device: &ID3D11Device) -> Result<u64, String> {
    let dxgi: IDXGIDevice = device.cast().map_err(text("IDXGIDevice"))?;
    // SAFETY: COM calls on the device's own adapter.
    let desc = unsafe { dxgi.GetAdapter().and_then(|a| a.GetDesc()) }.map_err(text("adapter"))?;
    Ok((u64::from(desc.AdapterLuid.HighPart as u32) << 32) | u64::from(desc.AdapterLuid.LowPart))
}

fn text(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{what}: {e}")
}
