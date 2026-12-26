// Windows's own decoders, Media Foundation: H.264 on every Windows but the N editions, others where the machine has them.
// They run on the graphics card where they can; any that fails gives way to the software decoder.
use std::{
    collections::BTreeSet,
    mem::ManuallyDrop,
    sync::{Arc, Mutex, Weak},
};

use windows::{
    Win32::{
        Foundation::{E_FAIL, HMODULE},
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::Common::*},
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree},
    },
    core::{Error, GUID, Interface, Result as Done},
};

use super::{
    decoder::{Decoder, Image, Owned, Picture, Stream},
    demux::{Micros, Packet, SECOND, VideoCodec},
    nal::{Framing, start_codes, units},
};

// Added to every time on its way in: a decoder may drop pictures from before zero.
const HOUR: Micros = 3600 * SECOND;

// The graphics device the decoders share, kept while any of them is open.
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
    fn shared() -> Option<Arc<Self>> {
        let mut shared = SHARED.lock().ok()?;
        // SAFETY: a call on a live device.
        if let Some(gpu) = shared
            .upgrade()
            .filter(|gpu| unsafe { gpu.device.GetDeviceRemovedReason() }.is_ok())
        {
            return Some(gpu);
        }
        let gpu = Arc::new(Self::open().ok()?);
        *shared = Arc::downgrade(&gpu);
        Some(gpu)
    }

    fn open() -> Done<Self> {
        let (mut device, mut context, mut manager, mut token) = (None, None, None, 0);
        // SAFETY: plain creation calls; every pointer passed in lives for its call.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let (device, context): (ID3D11Device, ID3D11DeviceContext) =
                device.zip(context).ok_or(E_FAIL)?;
            let _ = context
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.ok_or(E_FAIL)?;
            manager.ResetDevice(&device, token)?;
            Ok(Self {
                device,
                context,
                manager,
            })
        }
    }
}

// How the decoder writes its pictures.
#[derive(Clone, Copy)]
struct Layout {
    ten: bool,
    // The whole buffer, and the part of it that's picture: decoders work in blocks, so 1080 rows come as 1088.
    stride: usize,
    rows: usize,
    left: usize,
    top: usize,
    width: usize,
    height: usize,
}

pub struct MediaFoundation {
    transform: IMFTransform,
    gpu: Option<Arc<Gpu>>,
    layout: Layout,
    // The last picture's copy that the CPU may read, reused while the size stays.
    readable: Option<ID3D11Texture2D>,
    framing: Option<Framing>,
    sets: Vec<Vec<u8>>,
    fresh: bool,
    // Times of the pictures under way, for files whose times count them as they're stored.
    stored: Option<BTreeSet<Micros>>,
}

// SAFETY: the transform and textures are free-threaded, and `&mut self` lets one thread at them at a time.
unsafe impl Send for MediaFoundation {}

fn kind(codec: &VideoCodec) -> Option<GUID> {
    Some(match codec {
        VideoCodec::H264 => MFVideoFormat_H264,
        VideoCodec::Hevc => MFVideoFormat_HEVC,
        VideoCodec::Vp9 => MFVideoFormat_VP90,
        VideoCodec::Av1 => MFVideoFormat_AV1,
        VideoCodec::Mpeg4 => MFVideoFormat_MP4V,
        VideoCodec::Mpeg2 => MFVideoFormat_MPEG2,
        VideoCodec::Vp8 | VideoCodec::Mjpeg | VideoCodec::ProRes(_) | VideoCodec::Other(_) => {
            return None;
        }
    })
}

impl MediaFoundation {
    pub fn new(stream: &Stream) -> Result<Self, String> {
        let codec = kind(&stream.video.codec).ok_or("not one Media Foundation knows")?;
        if stream.sequence.as_ref().is_some_and(|s| {
            s.chroma != 1 || (stream.video.codec == VideoCodec::H264 && s.depth > 8)
        }) {
            return Err("more colour than Media Foundation takes".into());
        }
        // SAFETY: COM and Media Foundation start-up on this thread, matched in Drop or here on failure.
        unsafe {
            // An error just means COM is already set up on this thread.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| e.to_string())?;
            Self::open(stream, codec)
                .map_err(|e| e.to_string())
                .inspect_err(|_| _ = MFShutdown())
        }
    }

    unsafe fn open(stream: &Stream, codec: GUID) -> Done<Self> {
        // SAFETY: calls on objects made here; each pointer lives for its call.
        unsafe {
            let transform = find(codec)?;
            // The device goes in before any media type, which is what decides where it decodes.
            let gpu = Gpu::shared().filter(|gpu| {
                let aware = transform
                    .GetAttributes()
                    .and_then(|all| all.GetUINT32(&MF_SA_D3D11_AWARE))
                    .unwrap_or(0)
                    != 0;
                aware
                    && transform
                        .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, gpu.manager.as_raw() as usize)
                        .is_ok()
            });
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &codec)?;
            input.SetUINT64(
                &MF_MT_FRAME_SIZE,
                u64::from(stream.video.width) << 32 | u64::from(stream.video.height),
            )?;
            input.SetUINT32(
                &MF_MT_INTERLACE_MODE,
                MFVideoInterlace_MixedInterlaceOrProgressive.0 as u32,
            )?;
            if stream.family.is_none()
                && !stream.video.setup.is_empty()
                && matches!(stream.video.codec, VideoCodec::Mpeg4 | VideoCodec::Mpeg2)
            {
                input.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &stream.video.setup)?;
            }
            transform.SetInputType(0, &input, 0)?;
            let layout = choose(&transform)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self {
                transform,
                gpu,
                layout,
                readable: None,
                framing: stream.family.map(|_| stream.framing),
                sets: stream.sets.0.clone(),
                fresh: true,
                stored: stream.video.stored_order.then(BTreeSet::new),
            })
        }
    }

    unsafe fn put(&mut self, data: &[u8], pts: Micros, out: &mut Vec<Picture>) -> Done<()> {
        // SAFETY: the buffer is locked only while the data, which it was made to hold, is copied in.
        let sample = unsafe {
            let sample = MFCreateSample()?;
            let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut into = std::ptr::null_mut();
            buffer.Lock(&mut into, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), into, data.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(data.len() as u32)?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime((pts + HOUR) * 10)?;
            sample
        };
        // SAFETY: calls on our own transform.
        unsafe {
            if let Err(e) = self.transform.ProcessInput(0, &sample, 0) {
                if e.code() != MF_E_NOTACCEPTING {
                    return Err(e);
                }
                self.take(out)?;
                self.transform.ProcessInput(0, &sample, 0)?;
            }
            self.take(out)
        }
    }

    // Every picture that's ready.
    unsafe fn take(&mut self, out: &mut Vec<Picture>) -> Done<()> {
        loop {
            // SAFETY: one output buffer, whose sample and events are taken back below whatever the call says.
            let (result, sample) = unsafe {
                let info = self.transform.GetOutputStreamInfo(0)?;
                let provides = info.dwFlags
                    & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0
                        | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32
                    != 0;
                let ours = match provides {
                    true => None,
                    false => {
                        let sample = MFCreateSample()?;
                        sample.AddBuffer(&MFCreateMemoryBuffer(info.cbSize)?)?;
                        Some(sample)
                    }
                };
                let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(ours),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let result = self.transform.ProcessOutput(0, &mut buffers, &mut 0);
                let [buffer] = buffers;
                drop(ManuallyDrop::into_inner(buffer.pEvents));
                (result, ManuallyDrop::into_inner(buffer.pSample))
            };
            match (result, sample) {
                (Ok(()), Some(sample)) => {
                    // SAFETY: a live sample.
                    let (time, image) =
                        unsafe { (sample.GetSampleTime()? / 10 - HOUR, self.read(&sample)?) };
                    let pts = self
                        .stored
                        .as_mut()
                        .and_then(BTreeSet::pop_first)
                        .unwrap_or(time);
                    out.push(Picture {
                        pts,
                        image: Image::Planes(Box::new(image)),
                    });
                }
                (Ok(()), None) => {}
                (Err(e), _) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                // The first picture's real size, or a new one mid-stream.
                // SAFETY: a call on our own transform.
                (Err(e), _) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    self.layout = unsafe { choose(&self.transform) }?
                }
                (Err(e), _) => return Err(e),
            }
        }
    }

    unsafe fn read(&mut self, sample: &IMFSample) -> Done<Owned> {
        // SAFETY: each resource is asked for by its own interface. A mapped texture's rows lie `RowPitch` apart, the
        // luma's and then half as many of chroma; a plain buffer is as long as it says. Neither is used past its unmap.
        unsafe {
            let buffer = sample.GetBufferByIndex(0)?;
            if let Some(gpu) = self.gpu.clone()
                && let Ok(shared) = buffer.cast::<IMFDXGIBuffer>()
            {
                let mut source: Option<ID3D11Texture2D> = None;
                shared.GetResource(&ID3D11Texture2D::IID, (&raw mut source).cast())?;
                let source = source.ok_or(E_FAIL)?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                source.GetDesc(&mut desc);
                let texture = self.readable(&gpu, &desc)?;
                gpu.context.CopySubresourceRegion(
                    &texture,
                    0,
                    0,
                    0,
                    0,
                    &source,
                    shared.GetSubresourceIndex()?,
                    None,
                );
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                gpu.context
                    .Map(&texture, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                let (stride, rows) = (mapped.RowPitch as usize, desc.Height as usize);
                let owned = (!mapped.pData.is_null()).then(|| {
                    let all = std::slice::from_raw_parts(
                        mapped.pData.cast::<u8>(),
                        stride * (rows + rows / 2),
                    );
                    planes(
                        all,
                        Layout {
                            stride,
                            rows,
                            ten: desc.Format == DXGI_FORMAT_P010,
                            ..self.layout
                        },
                    )
                });
                gpu.context.Unmap(&texture, 0);
                return owned
                    .flatten()
                    .ok_or_else(|| Error::from(MF_E_INVALIDMEDIATYPE));
            }
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut length))?;
            let owned = (!data.is_null()).then(|| {
                planes(
                    std::slice::from_raw_parts(data, length as usize),
                    self.layout,
                )
            });
            buffer.Unlock()?;
            owned
                .flatten()
                .ok_or_else(|| Error::from(MF_E_INVALIDMEDIATYPE))
        }
    }

    // The decoder's textures are its own, reused for later pictures and out of the CPU's reach; this is one alike that isn't.
    unsafe fn readable(&mut self, gpu: &Gpu, like: &D3D11_TEXTURE2D_DESC) -> Done<ID3D11Texture2D> {
        // SAFETY: calls on live textures and a live device.
        unsafe {
            if let Some(texture) = &self.readable {
                let mut held = D3D11_TEXTURE2D_DESC::default();
                texture.GetDesc(&mut held);
                if (held.Width, held.Height, held.Format) == (like.Width, like.Height, like.Format)
                {
                    return Ok(texture.clone());
                }
            }
            let staging = D3D11_TEXTURE2D_DESC {
                Width: like.Width,
                Height: like.Height,
                MipLevels: 1,
                ArraySize: 1,
                Format: like.Format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut texture = None;
            gpu.device
                .CreateTexture2D(&staging, None, Some(&mut texture))?;
            self.readable = texture.clone();
            texture.ok_or_else(|| E_FAIL.into())
        }
    }
}

impl Decoder for MediaFoundation {
    fn decode(&mut self, packet: &Packet, out: &mut Vec<Picture>) -> Result<(), String> {
        let fresh = std::mem::take(&mut self.fresh);
        let framed = self.framing.map(|framing| {
            start_codes(
                if fresh { &self.sets } else { &[] },
                &units(&packet.data, framing),
            )
        });
        let data = framed.as_deref().unwrap_or(&packet.data);
        if data.is_empty() {
            return Ok(());
        }
        if let Some(stored) = &mut self.stored {
            stored.insert(packet.pts);
        }
        // SAFETY: COM calls on objects this struct owns.
        unsafe { self.put(data, packet.pts, out) }.map_err(|e| e.to_string())
    }

    fn finish(&mut self, out: &mut Vec<Picture>) {
        // SAFETY: calls on our own transform.
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            if self
                .transform
                .ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)
                .is_ok()
            {
                let _ = self.take(out);
            }
        }
    }

    fn reset(&mut self) -> Result<(), String> {
        self.fresh = true;
        self.stored.iter_mut().for_each(BTreeSet::clear);
        // SAFETY: calls on our own transform.
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)
                .map_err(|e| e.to_string())?;
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .map_err(|e| e.to_string())
        }
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        // SAFETY: matches the MFStartup in `new`; the transform is released with this struct.
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            if self.gpu.is_some() {
                let _ = self
                    .transform
                    .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, 0);
            }
            let _ = MFShutdown();
        }
    }
}

// The best decoder this machine has for a codec.
unsafe fn find(codec: GUID) -> Done<IMFTransform> {
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: codec,
    };
    let (mut found, mut count) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
    // SAFETY: the call leaves an array of `count` references, which are ours to release and to free.
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_DECODER,
            MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&input),
            None,
            &mut found,
            &mut count,
        )?;
        if found.is_null() {
            return Err(MF_E_TOPO_CODEC_NOT_FOUND.into());
        }
        let all: Vec<Option<IMFActivate>> =
            (0..count as usize).map(|i| found.add(i).read()).collect();
        CoTaskMemFree(Some(found.cast_const().cast()));
        all.into_iter()
            .flatten()
            .find_map(|activate| activate.ActivateObject::<IMFTransform>().ok())
            .ok_or_else(|| MF_E_TOPO_CODEC_NOT_FOUND.into())
    }
}

// Has the decoder write NV12, or its ten-bit form, at the size it now knows.
unsafe fn choose(transform: &IMFTransform) -> Done<Layout> {
    for index in 0.. {
        // SAFETY: calls on a live transform and the type it hands back. Past the last type it fails, ending the loop.
        unsafe {
            let kind = transform.GetOutputAvailableType(0, index)?;
            let format = kind.GetGUID(&MF_MT_SUBTYPE)?;
            if format == MFVideoFormat_NV12 || format == MFVideoFormat_P010 {
                transform.SetOutputType(0, &kind, 0)?;
                return Ok(layout(&kind, format == MFVideoFormat_P010));
            }
        }
    }
    Err(E_FAIL.into())
}

unsafe fn layout(kind: &IMFMediaType, ten: bool) -> Layout {
    // An MFVideoArea: both offsets as a fraction and a whole number of 16 bits each, then the size.
    let mut area = [0u8; 16];
    // SAFETY: reads into a buffer of the size the attribute has.
    let (named, size, stride) = unsafe {
        let named = kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None);
        (
            named,
            kind.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0),
            kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(0) as i32,
        )
    };
    let whole = |at: usize| usize::from(u16::from_le_bytes([area[at], area[at + 1]]));
    let long = |at: usize| {
        u32::from_le_bytes([area[at], area[at + 1], area[at + 2], area[at + 3]]) as usize
    };
    let (columns, rows) = ((size >> 32) as usize, size as u32 as usize);
    let stride = usize::try_from(stride)
        .ok()
        .filter(|stride| *stride > 0)
        .unwrap_or(columns * if ten { 2 } else { 1 });
    match named {
        Ok(()) => Layout {
            ten,
            stride,
            rows,
            left: whole(2),
            top: whole(6),
            width: long(8),
            height: long(12),
        },
        Err(_) => Layout {
            ten,
            stride,
            rows,
            left: 0,
            top: 0,
            width: columns,
            height: rows,
        },
    }
}

// The picture's part of a buffer, out of the decoder's hands; None when it isn't all there.
fn planes(all: &[u8], layout: Layout) -> Option<Owned> {
    let Layout {
        ten,
        stride,
        rows,
        left,
        top,
        width,
        height,
    } = layout;
    let bytes = if ten { 2 } else { 1 };
    if width == 0 || height == 0 || (left + width) * bytes > stride || top + height > rows {
        return None;
    }
    let (left, top) = (left / 2 * 2, top / 2 * 2);
    let from = |start: usize, rows: usize| {
        all.get(start..start + stride * (rows - 1) + width.next_multiple_of(2) * bytes)
            .map(<[u8]>::to_vec)
    };
    let luma = all.get(top * stride + left * bytes..stride * rows)?;
    let luma = luma.get(..(stride * height).min(luma.len()))?.to_vec();
    let chroma = from(
        stride * rows + top / 2 * stride + left * bytes,
        height.div_ceil(2),
    )?;
    let (depth, shift) = if ten { (10, 6) } else { (8, 0) };
    Some(Owned {
        width,
        height,
        depth,
        shift,
        halved: (true, true),
        interleaved: true,
        planes: [luma, chroma, Vec::new()],
        strides: (stride, stride),
        color: None,
    })
}
