//! Waffle patch: draws `gpui::Glass` with Direct3D 11. A piece of glass copies the part of the render target it reads,
//! blurs the copy (dual Kawase: `glass_down_fragment`, then `glass_up_fragment`) and is drawn over the target from both.
//! The look is the app's; only the drawing is here.
use std::slice;

use anyhow::{Context as _, Result};
use gpui::{DevicePixels, GlassBackdrop, GlassDraws, GlassUniforms, PaintSurface, glass_run, size};
use windows::{
    Win32::Graphics::{
        Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP},
        Direct3D11::*,
        Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC},
    },
    core::Interface as _,
};

use crate::directx_renderer::{
    create_constant_buffer, create_depth_stencil_state, create_fragment_shader, create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};
use crate::fast::frame::Target;

/// The slots glass uses, past the ones the other primitives keep bound.
const LOOK_SLOT: u32 = 3;
const LEVEL_SLOT: u32 = 4;
const TEXTURE_SLOT: u32 = 4;
const SAMPLER_SLOT: u32 = 1;

/// Mirrors `GlassLevel` in shaders.hlsl.
#[repr(C)]
struct Level {
    source_size: [f32; 2],
    step: f32,
    offset: f32,
}

struct Shaders {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
}

impl Shaders {
    fn new(device: &ID3D11Device, module: ShaderModule) -> Result<Self> {
        Ok(Self {
            vertex: create_vertex_shader(device, shader_bytes(module, ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, shader_bytes(module, ShaderStage::Fragment)?)?,
        })
    }

    fn bind(&self, context: &ID3D11DeviceContext) {
        // SAFETY: Both shaders belong to the context's device.
        unsafe {
            context.VSSetShader(&self.vertex, None);
            context.PSSetShader(&self.fragment, None);
        }
    }
}

struct Pipelines {
    device: ID3D11Device,
    down: Shaders,
    up: Shaders,
    glass: Shaders,
    blend: ID3D11BlendState,
    depth: ID3D11DepthStencilState,
    sampler: Option<ID3D11SamplerState>,
    look: Option<ID3D11Buffer>,
    level: Option<ID3D11Buffer>,
}

impl Pipelines {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let mut blend = D3D11_BLEND_DESC::default();
        blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let sampler = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: D3D11_FLOAT32_MAX,
            ..Default::default()
        };
        let (mut blend_state, mut sampler_state) = (None, None);
        // SAFETY: Both descriptions are complete and outlive the calls.
        unsafe {
            device.CreateBlendState(&blend, Some(&mut blend_state))?;
            device.CreateSamplerState(&sampler, Some(&mut sampler_state))?;
        }
        Ok(Self {
            device: device.clone(),
            down: Shaders::new(device, ShaderModule::GlassDown)?,
            up: Shaders::new(device, ShaderModule::GlassUp)?,
            glass: Shaders::new(device, ShaderModule::Glass)?,
            blend: blend_state.context("glass blend state")?,
            depth: create_depth_stencil_state(device, D3D11_DEPTH_WRITE_MASK_ZERO)?,
            sampler: sampler_state,
            look: create_constant_buffer::<GlassUniforms>(device)?,
            level: create_constant_buffer::<Level>(device)?,
        })
    }
}

/// A copy, or one of its blurred levels.
#[derive(Clone)]
struct Texture {
    texture: ID3D11Texture2D,
    shown: Option<ID3D11ShaderResourceView>,
    drawn: Option<ID3D11RenderTargetView>,
    width: u32,
    height: u32,
}

impl Texture {
    fn new(device: &ID3D11Device, format: DXGI_FORMAT, width: usize, height: usize) -> Result<Self> {
        let (width, height) = (u32::try_from(width.max(1))?, u32::try_from(height.max(1))?);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let (mut texture, mut shown, mut drawn) = (None, None, None);
        // SAFETY: The description is complete, and the views are of the texture just made with both bind flags.
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture: ID3D11Texture2D = texture.context("allocating a glass texture")?;
            device.CreateShaderResourceView(&texture, None, Some(&mut shown))?;
            device.CreateRenderTargetView(&texture, None, Some(&mut drawn))?;
            Ok(Self { texture, shown, drawn, width, height })
        }
    }
}

#[derive(Default)]
pub(crate) struct Glasses {
    pipelines: Option<Pipelines>,
    /// The copies and their blurred levels, taken in the frame's order and kept while the sizes hold.
    targets: Vec<(DXGI_FORMAT, Vec<Texture>)>,
    used: usize,
}

impl Glasses {
    /// Drops the textures of glass no longer shown.
    pub(crate) fn end_frame(&mut self) {
        self.targets.truncate(self.used);
        self.used = 0;
    }

    fn for_device(&mut self, device: &ID3D11Device) -> Result<()> {
        if self.pipelines.as_ref().is_none_or(|held| held.device != *device) {
            *self = Self { pipelines: Some(Pipelines::new(device)?), ..Default::default() };
        }
        Ok(())
    }

    fn take(&mut self, device: &ID3D11Device, format: DXGI_FORMAT, width: usize, height: usize, levels: u32) -> Result<Vec<Texture>> {
        let index = self.used;
        self.used += 1;
        if let Some((held_format, held)) = self.targets.get(index)
            && *held_format == format
            && held.len() == levels as usize + 1
            && (held[0].width as usize, held[0].height as usize) == (width, height)
        {
            return Ok(held.clone());
        }
        let made = (0..=levels)
            .map(|level| Texture::new(device, format, width.div_ceil(1 << level), height.div_ceil(1 << level)))
            .collect::<Result<Vec<_>>>()?;
        match self.targets.get_mut(index) {
            Some(held) => *held = (format, made.clone()),
            None => self.targets.push((format, made.clone())),
        }
        Ok(made)
    }
}

/// Draws a batch of surfaces into the bound render target, in order. Shaders, blending and topology are left changed;
/// the caller's `DrawState` has to forget what was bound.
pub(crate) fn draw(target: &Target<'_>, glasses: &mut Glasses, surfaces: &[PaintSurface]) -> Result<()> {
    glasses.for_device(target.device)?;
    let mut start = 0;
    while start < surfaces.len() {
        let end = start + glass_run(&surfaces[start..]);
        if surfaces[start].glass().is_some() {
            draw_run(target, glasses, &surfaces[start..end])?;
        }
        start = end;
    }
    Ok(())
}

fn draw_run(target: &Target<'_>, glasses: &mut Glasses, surfaces: &[PaintSurface]) -> Result<()> {
    let context = target.device_context;
    let mut views = [None];
    let mut depth_view = None;
    let mut viewport = [D3D11_VIEWPORT::default()];
    let mut count = 1;
    // SAFETY: Each output has room for the one value asked for.
    unsafe {
        context.OMGetRenderTargets(Some(&mut views), Some(&mut depth_view));
        context.RSGetViewports(&mut count, Some(viewport.as_mut_ptr()));
    }
    let frame: ID3D11Texture2D = {
        let view = views[0].as_ref().context("no render target bound")?;
        // SAFETY: The view is live.
        unsafe { view.GetResource() }?.cast()?
    };
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: The texture is live and the description is written whole.
    unsafe { frame.GetDesc(&mut desc) };

    let viewport_size = size(DevicePixels(viewport[0].Width as i32), DevicePixels(viewport[0].Height as i32));
    let GlassDraws { backdrops, shapes } = GlassDraws::new(surfaces, viewport_size);
    let mut ready = Vec::with_capacity(backdrops.len());
    for backdrop in backdrops {
        let targets = glasses.take(target.device, desc.Format, backdrop.region[2], backdrop.region[3], backdrop.levels)?;
        ready.push((backdrop, targets));
    }
    let pipelines = glasses.pipelines.as_ref().context("glass pipelines")?;
    if ready.is_empty() {
        return Ok(());
    }

    let blurred = blur_backdrops(context, pipelines, &frame, &ready);
    // The frame goes on in its own target even if the blur failed.
    // SAFETY: These are the views and viewport that were bound above, and the slots are glass's own.
    unsafe {
        context.OMSetRenderTargets(Some(&views), depth_view.as_ref());
        context.RSSetViewports(Some(&viewport));
    }
    blurred?;

    pipelines.glass.bind(context);
    let look = pipelines.look.as_ref().context("glass look buffer")?;
    // SAFETY: Every object belongs to the context's device, and the quad has four corners.
    unsafe {
        context.OMSetBlendState(&pipelines.blend, None, u32::MAX);
        context.OMSetDepthStencilState(&pipelines.depth, 0);
        context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        context.VSSetConstantBuffers(LOOK_SLOT, Some(slice::from_ref(&pipelines.look)));
        context.PSSetConstantBuffers(LOOK_SLOT, Some(slice::from_ref(&pipelines.look)));
        for (index, uniforms) in &shapes {
            let targets = &ready[*index].1;
            update_buffer(context, look, slice::from_ref(uniforms))?;
            context.PSSetShaderResources(TEXTURE_SLOT, Some(&[targets[0].shown.clone(), targets[1].shown.clone()]));
            context.Draw(4, 0);
        }
        context.PSSetShaderResources(TEXTURE_SLOT, Some(&[None, None]));
    }
    Ok(())
}

fn blur_backdrops(context: &ID3D11DeviceContext, pipelines: &Pipelines, frame: &ID3D11Texture2D, ready: &[(GlassBackdrop, Vec<Texture>)]) -> Result<()> {
    // SAFETY: The region was cut to the frame, whose format the copy shares, and the copy is of its size. Nothing is
    // bound for both reading and drawing: the frame leaves the output first, and each pass unbinds what it read.
    unsafe {
        context.OMSetRenderTargets(None, None);
        for (backdrop, targets) in ready {
            let [x, y, width, height] = backdrop.region.map(|v| v as u32);
            let from = D3D11_BOX { left: x, top: y, front: 0, right: x + width, bottom: y + height, back: 1 };
            context.CopySubresourceRegion(&targets[0].texture, 0, 0, 0, 0, frame, 0, Some(&from));
        }
        context.OMSetBlendState(None, None, u32::MAX);
        context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        context.PSSetConstantBuffers(LEVEL_SLOT, Some(slice::from_ref(&pipelines.level)));
        context.PSSetSamplers(SAMPLER_SLOT, Some(slice::from_ref(&pipelines.sampler)));
    }
    for (backdrop, targets) in ready {
        let last = targets.len() - 1;
        pipelines.down.bind(context);
        for to in 1..=last {
            blur_pass(context, pipelines, &targets[to - 1], &targets[to], 2., backdrop.offset)?;
        }
        pipelines.up.bind(context);
        for to in (1..last).rev() {
            blur_pass(context, pipelines, &targets[to + 1], &targets[to], 0.5, backdrop.offset / 2.)?;
        }
    }
    Ok(())
}

fn blur_pass(context: &ID3D11DeviceContext, pipelines: &Pipelines, from: &Texture, to: &Texture, step: f32, offset: f32) -> Result<()> {
    let level = Level { source_size: [from.width as f32, from.height as f32], step, offset };
    update_buffer(context, pipelines.level.as_ref().context("glass level buffer")?, slice::from_ref(&level))?;
    let viewport = D3D11_VIEWPORT { Width: to.width as f32, Height: to.height as f32, MaxDepth: 1., ..Default::default() };
    // SAFETY: The two textures are different ones, and one triangle covers the target.
    unsafe {
        context.OMSetRenderTargets(Some(slice::from_ref(&to.drawn)), None);
        context.RSSetViewports(Some(slice::from_ref(&viewport)));
        context.PSSetShaderResources(TEXTURE_SLOT, Some(slice::from_ref(&from.shown)));
        context.Draw(3, 0);
        context.PSSetShaderResources(TEXTURE_SLOT, Some(&[None]));
    }
    Ok(())
}
