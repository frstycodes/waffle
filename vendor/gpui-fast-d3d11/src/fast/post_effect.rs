//! Waffle patch: draws `gpui::PostEffect` with Direct3D 11. The finished frame is copied, then drawn back over itself
//! by `post_effect_fragment`, pushed about by the ripple and with the edge light added. The look is the app's; only the
//! drawing is here. Partial redraws keep their own canvas, so the next frame starts from one without the effect.
use std::slice;

use anyhow::{Context as _, Result};
use gpui::{EdgeField, PostEffect};
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
    Direct3D11::*,
};

use crate::directx_renderer::{
    create_constant_buffer, create_fragment_shader, create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};

/// The slots the pass uses, past the ones the other primitives and glass keep bound.
const UNIFORMS_SLOT: u32 = 5;
const FRAME_SLOT: u32 = 6;
const SAMPLER_SLOT: u32 = 2;

/// Mirrors `PostEffectUniforms` in shaders.hlsl (and the Metal renderer's), every row a float4.
#[repr(C)]
#[derive(Default)]
struct Uniforms {
    // width, height, corner radius, level (0 = no edge light)
    viewport: [f32; 4],
    // origin x, origin y, time, amplitude (0 = no ripple)
    ripple: [f32; 4],
    // frequency, decay, speed, light
    ripple_shape: [f32; 4],
    // line, line blur, glow, glow blur
    rim_bands: [f32; 4],
    // bloom, bloom blur, wash, wash blur
    pool_bands: [f32; 4],
    // bloom opacity, wash opacity, rim turn, pools turn
    mix: [f32; 4],
    // origin x, origin y, radius (< 0 = everywhere), softness
    reveal: [f32; 4],
    // rim stops, pool stops
    counts: [f32; 4],
    rim_colors: [[f32; 4]; EdgeField::MAX_STOPS],
    rim_at: [f32; EdgeField::MAX_STOPS],
    pool_colors: [[f32; 4]; EdgeField::MAX_STOPS],
    pool_at: [f32; EdgeField::MAX_STOPS],
}

impl Uniforms {
    fn new(effect: &PostEffect, width: f32, height: f32) -> Self {
        let mut uniforms = Self { viewport: [width, height, 0., 0.], reveal: [0., 0., -1., 1.], ..Self::default() };
        if let Some(ripple) = &effect.ripple {
            uniforms.ripple = [ripple.origin.x.0, ripple.origin.y.0, ripple.time, ripple.amplitude];
            uniforms.ripple_shape = [ripple.frequency, ripple.decay, ripple.speed.max(1.), ripple.light];
        }
        if let Some(light) = &effect.edge_light {
            uniforms.viewport[2] = light.corner_radius;
            uniforms.viewport[3] = light.level;
            uniforms.rim_bands = [light.line, light.line_blur, light.glow, light.glow_blur];
            uniforms.pool_bands = [light.bloom, light.bloom_blur, light.wash, light.wash_blur];
            uniforms.mix = [light.bloom_opacity, light.wash_opacity, light.rim.turn, light.pools.turn];
            if let Some(reveal) = &light.reveal {
                uniforms.reveal = [reveal.origin.x.0, reveal.origin.y.0, reveal.radius, reveal.softness.max(1.)];
            }
            let rim = fill_field(&light.rim, &mut uniforms.rim_colors, &mut uniforms.rim_at);
            let pools = fill_field(&light.pools, &mut uniforms.pool_colors, &mut uniforms.pool_at);
            uniforms.counts = [rim as f32, pools as f32, 0., 0.];
        }
        uniforms
    }
}

/// A field's stops into the uniforms' rows, straight RGB with the strength in alpha; how many fit.
fn fill_field(field: &EdgeField, colors: &mut [[f32; 4]], at: &mut [f32]) -> usize {
    let stops = field.stops.iter().take(EdgeField::MAX_STOPS);
    for (k, stop) in stops.clone().enumerate() {
        let rgb = stop.color.to_rgb();
        colors[k] = [rgb.r, rgb.g, rgb.b, stop.strength * stop.color.a];
        at[k] = stop.at;
    }
    stops.count()
}

struct Pipeline {
    device: ID3D11Device,
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    sampler: Option<ID3D11SamplerState>,
    uniforms: Option<ID3D11Buffer>,
}

impl Pipeline {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: D3D11_FLOAT32_MAX,
            ..Default::default()
        };
        let mut sampler = None;
        // SAFETY: The description is complete and outlives the call.
        unsafe { device.CreateSamplerState(&desc, Some(&mut sampler))? };
        Ok(Self {
            device: device.clone(),
            vertex: create_vertex_shader(device, shader_bytes(ShaderModule::PostEffect, ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, shader_bytes(ShaderModule::PostEffect, ShaderStage::Fragment)?)?,
            sampler,
            uniforms: create_constant_buffer::<Uniforms>(device)?,
        })
    }
}

/// The frame as it was drawn, which the pass reads.
struct Snapshot {
    texture: ID3D11Texture2D,
    view: Option<ID3D11ShaderResourceView>,
    size: (u32, u32),
}

impl Snapshot {
    fn new(device: &ID3D11Device, frame: &D3D11_TEXTURE2D_DESC) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
            ..*frame
        };
        let (mut texture, mut view) = (None, None);
        // SAFETY: The description is complete, and the view is of the texture just made with its bind flag.
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture: ID3D11Texture2D = texture.context("allocating the post effect's snapshot")?;
            device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            Ok(Self { texture, view, size: (frame.Width, frame.Height) })
        }
    }
}

/// Kept while an effect runs and dropped with it.
#[derive(Default)]
pub(crate) struct PostEffects {
    pipeline: Option<Pipeline>,
    snapshot: Option<Snapshot>,
}

/// Runs `effect` over the frame in the window's render target, the last thing before it's presented.
pub(crate) fn draw(renderer: &mut crate::D3D11Renderer, effect: Option<&PostEffect>) -> Result<()> {
    let Some(effect) = effect else {
        renderer.fast_post_effect = PostEffects::default();
        return Ok(());
    };
    let devices = renderer.devices.as_ref().context("devices missing")?;
    let (device, context) = (&devices.device, &devices.device_context);
    let resources = renderer.resources.as_ref().context("resources missing")?;
    let frame = resources.render_target.as_ref().context("render target missing")?;

    let held = &mut renderer.fast_post_effect;
    if held.pipeline.as_ref().is_none_or(|pipeline| pipeline.device != *device) {
        *held = PostEffects { pipeline: Some(Pipeline::new(device)?), snapshot: None };
    }
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: The texture is live and the description is written whole.
    unsafe { frame.GetDesc(&mut desc) };
    if held.snapshot.as_ref().is_none_or(|snapshot| snapshot.size != (desc.Width, desc.Height)) {
        held.snapshot = Some(Snapshot::new(device, &desc)?);
    }
    let pipeline = held.pipeline.as_ref().context("post effect pipeline")?;
    let snapshot = held.snapshot.as_ref().context("post effect snapshot")?;

    let (width, height) = (desc.Width as f32, desc.Height as f32);
    let uniforms = Uniforms::new(effect, width, height);
    update_buffer(context, pipeline.uniforms.as_ref().context("post effect uniforms")?, slice::from_ref(&uniforms))?;
    let viewport = D3D11_VIEWPORT { Width: width, Height: height, MaxDepth: 1., ..Default::default() };
    // SAFETY: Every object belongs to the context's device. The copy has the frame's size and format, the frame leaves
    // the output while it's copied, and the pass reads only the copy. One triangle covers the target. The next frame
    // sets its own state (`pre_draw`, `DrawState::forget`).
    unsafe {
        context.OMSetRenderTargets(None, None);
        context.CopyResource(&snapshot.texture, frame);
        context.OMSetRenderTargets(Some(slice::from_ref(&resources.render_target_view)), None);
        context.RSSetViewports(Some(slice::from_ref(&viewport)));
        context.OMSetBlendState(None, None, u32::MAX);
        context.OMSetDepthStencilState(None, 0);
        context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        context.VSSetShader(&pipeline.vertex, None);
        context.PSSetShader(&pipeline.fragment, None);
        context.PSSetConstantBuffers(UNIFORMS_SLOT, Some(slice::from_ref(&pipeline.uniforms)));
        context.PSSetSamplers(SAMPLER_SLOT, Some(slice::from_ref(&pipeline.sampler)));
        context.PSSetShaderResources(FRAME_SLOT, Some(slice::from_ref(&snapshot.view)));
        context.Draw(3, 0);
        context.PSSetShaderResources(FRAME_SLOT, Some(&[None]));
    }
    Ok(())
}
