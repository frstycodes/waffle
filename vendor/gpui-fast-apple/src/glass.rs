//! Waffle patch: draws `gpui::Glass` with Metal. A piece of glass ends the render pass, copies the part of the frame it
//! reads, blurs the copy (dual Kawase: `glass_down_fragment`, then `glass_up_fragment`), and the pass goes on with the
//! glass drawn from both. The look is the app's; only the drawing is here.
use std::{mem, ptr::NonNull};

use anyhow::{Context as _, Result};
use gpui::{DevicePixels, GlassBackdrop, GlassDraws, PaintSurface, Size, glass_run};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVMetalTexture;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLDevice,
    MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder,
    MTLRenderPassDescriptor, MTLRenderPipelineState, MTLSize, MTLStorageMode, MTLStoreAction,
    MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};

use crate::fast::rounded_clip::Clip;
use crate::metal_renderer::{InstanceBindings, MetalRenderer, build_pipeline_state, new_command_encoder_for_texture};

/// The render pass a frame draws in, which glass ends and begins again.
pub(crate) struct Pass<'a> {
    pub(crate) encoder: Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>,
    pub(crate) command_buffer: &'a ProtocolObject<dyn MTLCommandBuffer>,
    pub(crate) texture: &'a ProtocolObject<dyn MTLTexture>,
    pub(crate) viewport_size: Size<DevicePixels>,
}

pub(crate) struct GlassPipelines {
    down: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    up: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    glass: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    /// The copies and their blurred levels, taken in the frame's order and kept while the sizes hold.
    targets: Vec<Vec<Retained<ProtocolObject<dyn MTLTexture>>>>,
    used: usize,
}

impl GlassPipelines {
    pub(crate) fn new(device: &ProtocolObject<dyn MTLDevice>, library: &ProtocolObject<dyn MTLLibrary>) -> Result<Self> {
        let pipeline = |label, fragment, blending| {
            build_pipeline_state(device, library, label, if blending { "glass_vertex" } else { "post_effect_vertex" }, fragment, MTLPixelFormat::BGRA8Unorm, blending)
        };
        Ok(Self {
            down: pipeline("glass_down", "glass_down_fragment", false)?,
            up: pipeline("glass_up", "glass_up_fragment", false)?,
            glass: pipeline("glass", "glass_fragment", true)?,
            targets: Vec::new(),
            used: 0,
        })
    }

    pub(crate) fn begin_frame(&mut self) {
        self.used = 0;
    }

    /// Drops the textures of glass no longer shown.
    pub(crate) fn end_frame(&mut self) {
        self.targets.truncate(self.used);
    }

    fn targets(&mut self, device: &ProtocolObject<dyn MTLDevice>, size: (usize, usize), levels: u32) -> Result<Vec<Retained<ProtocolObject<dyn MTLTexture>>>> {
        let index = self.used;
        self.used += 1;
        if let Some(held) = self.targets.get(index)
            && held.len() == levels as usize + 1
            && (held[0].width(), held[0].height()) == size
        {
            return Ok(held.clone());
        }
        let made = (0..=levels)
            .map(|level| texture(device, size.0.div_ceil(1 << level), size.1.div_ceil(1 << level)))
            .collect::<Result<Vec<_>>>()?;
        match self.targets.get_mut(index) {
            Some(held) => *held = made.clone(),
            None => self.targets.push(made.clone()),
        }
        Ok(made)
    }
}

fn texture(device: &ProtocolObject<dyn MTLDevice>, width: usize, height: usize) -> Result<Retained<ProtocolObject<dyn MTLTexture>>> {
    let descriptor = MTLTextureDescriptor::new();
    // SAFETY: The size is positive and this describes a 2D texture.
    unsafe {
        descriptor.setWidth(width.max(1));
        descriptor.setHeight(height.max(1));
    }
    descriptor.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    descriptor.setStorageMode(MTLStorageMode::Private);
    descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
    device.newTextureWithDescriptor(&descriptor).context("allocating a glass texture")
}

fn bytes<T>(encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>, value: &T) {
    // SAFETY: Metal copies the live value, whose layout matches what the bound shaders read at buffer 0.
    unsafe {
        encoder.setVertexBytes_length_atIndex(NonNull::from(value).cast(), mem::size_of::<T>(), 0);
        encoder.setFragmentBytes_length_atIndex(NonNull::from(value).cast(), mem::size_of::<T>(), 0);
    }
}

impl MetalRenderer {
    /// Draws a batch of surfaces in order: video in the pass as it is, glass between two passes. Returns whether the
    /// pass was begun again, which leaves its state to be set afresh.
    pub(crate) fn draw_surfaces_and_glass(
        &mut self,
        surfaces: &[PaintSurface],
        first: usize,
        bindings: &InstanceBindings,
        pass: &mut Pass,
        clips: &[Clip],
        depth: f64,
        surface_textures: &mut Vec<CFRetained<CVMetalTexture>>,
    ) -> Result<bool> {
        let mut start = 0;
        let mut restarted = false;
        while start < surfaces.len() {
            let is_glass = surfaces[start].glass().is_some();
            let end = start + glass_run(&surfaces[start..]);
            if is_glass {
                self.draw_glass(&surfaces[start..end], pass, clips, depth)?;
                restarted = true;
            } else {
                if restarted {
                    self.resume_state(pass, clips, depth)?;
                }
                let encoder = pass.encoder.clone();
                self.draw_surfaces(&surfaces[start..end], first + start, bindings, &encoder, surface_textures)?;
            }
            start = end;
        }
        Ok(restarted)
    }

    fn draw_glass(&mut self, surfaces: &[PaintSurface], pass: &mut Pass, clips: &[Clip], depth: f64) -> Result<()> {
        let GlassDraws { backdrops, shapes } = GlassDraws::new(surfaces, pass.viewport_size);
        let mut ready = Vec::with_capacity(backdrops.len());
        for backdrop in backdrops {
            let targets = self.glass.targets(&self.device, (backdrop.region[2], backdrop.region[3]), backdrop.levels)?;
            ready.push((backdrop, targets));
        }
        // A drawable handed out before the layer allowed reading it back can't be copied from.
        if ready.is_empty() || pass.texture.isFramebufferOnly() {
            return Ok(());
        }

        pass.encoder.endEncoding();
        let blurred = self.blur_backdrops(&ready, pass);
        // The pass goes on even if the blur failed, so that the caller always has a live encoder to end.
        let depth_texture = self.depth_texture_matching(pass.texture)?;
        pass.encoder = new_command_encoder_for_texture(pass.command_buffer, pass.texture, &depth_texture, pass.viewport_size, None)?;
        self.resume_state(pass, clips, depth)?;
        blurred?;

        let encoder = &pass.encoder;
        encoder.setRenderPipelineState(&self.glass.glass);
        for (index, uniforms) in &shapes {
            let targets = &ready[*index].1;
            bytes(encoder, uniforms);
            // SAFETY: Both textures go to the slots the glass shader reads, and the quad has four corners.
            unsafe {
                encoder.setFragmentTexture_atIndex(Some(&targets[0]), 0);
                encoder.setFragmentTexture_atIndex(Some(&targets[1]), 1);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
            }
        }
        self.resume_state(pass, clips, depth)
    }

    fn blur_backdrops(&self, ready: &[(GlassBackdrop, Vec<Retained<ProtocolObject<dyn MTLTexture>>>)], pass: &Pass) -> Result<()> {
        let blit = pass.command_buffer.blitCommandEncoder().context("creating a glass copy encoder")?;
        for (GlassBackdrop { region: [x, y, width, height], .. }, targets) in ready {
            // SAFETY: The region was cut to the frame, whose format the copy shares, and the copy is of its size.
            unsafe {
                blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    pass.texture, 0, 0, MTLOrigin { x: *x, y: *y, z: 0 }, MTLSize { width: *width, height: *height, depth: 1 },
                    &targets[0], 0, 0, MTLOrigin { x: 0, y: 0, z: 0 },
                );
            }
        }
        blit.endEncoding();
        for (GlassBackdrop { offset, .. }, targets) in ready {
            let last = targets.len() - 1;
            for to in 1..=last {
                self.blur_pass(&self.glass.down, &targets[to - 1], &targets[to], 2., *offset, pass)?;
            }
            for to in (1..last).rev() {
                self.blur_pass(&self.glass.up, &targets[to + 1], &targets[to], 0.5, *offset / 2., pass)?;
            }
        }
        Ok(())
    }

    fn blur_pass(&self, pipeline: &ProtocolObject<dyn MTLRenderPipelineState>, from: &ProtocolObject<dyn MTLTexture>, to: &ProtocolObject<dyn MTLTexture>, step: f32, offset: f32, pass: &Pass) -> Result<()> {
        let descriptor = MTLRenderPassDescriptor::new();
        // SAFETY: Index zero is within the render pass's color attachment array.
        let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
        attachment.setTexture(Some(to));
        attachment.setLoadAction(MTLLoadAction::DontCare);
        attachment.setStoreAction(MTLStoreAction::Store);
        let encoder = pass.command_buffer.renderCommandEncoderWithDescriptor(&descriptor).context("creating a glass blur encoder")?;
        encoder.setRenderPipelineState(pipeline);
        bytes(&encoder, &[from.width() as f32, from.height() as f32, step, offset]);
        // SAFETY: The source goes to the slot the blur shaders read, and one triangle covers the target.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(from), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
        Ok(())
    }

    /// Lets the layer's drawables be read back while there is glass; Metal draws a little faster into ones that can't be.
    pub(crate) fn allow_reading(layer: &objc2_quartz_core::CAMetalLayer, glass: bool) {
        if layer.framebufferOnly() == glass {
            layer.setFramebufferOnly(!glass);
        }
    }
}
