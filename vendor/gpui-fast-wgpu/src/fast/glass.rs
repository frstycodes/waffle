//! Waffle patch: draws `gpui::Glass` with wgpu. The frame's pass ends before a run of glass, which copies the parts of
//! the frame it reads, blurs the copies (dual Kawase: `glass_down`, then `glass_up`) and is drawn from both once the
//! pass goes on. The look is the app's; only the drawing is here.
use gpui::{DevicePixels, GlassBackdrop, GlassDraws, GlassUniforms, PaintSurface, size};

use crate::fast::frame::FrameTarget;
use crate::fast::pass_state::PassState;

/// Mirrors `GlassLevel` in glass.wgsl.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Level {
    source_size: [f32; 2],
    step: f32,
    offset: f32,
}

struct Pipelines {
    device: wgpu::Device,
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    present: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(target: &FrameTarget) -> Self {
        let device = target.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_shaders"),
            source: wgpu::ShaderSource::Wgsl(source().into()),
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1),
                texture(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline = |vertex: &str, fragment: &str, over_frame: bool| {
            let clip = over_frame.then_some(&target.bind_group_layouts.fast_rounded_clip.layout);
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(fragment),
                bind_group_layouts: &[None, Some(&layout), None, clip],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target.format,
                        blend: over_frame.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: match over_frame {
                        true => wgpu::PrimitiveTopology::TriangleStrip,
                        false => wgpu::PrimitiveTopology::TriangleList,
                    },
                    ..Default::default()
                },
                depth_stencil: over_frame.then(|| wgpu::DepthStencilState {
                    format: crate::wgpu_renderer::DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            device: device.clone(),
            format: target.format,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("glass_sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            down: pipeline("vs_glass_cover", "glass_down", false),
            up: pipeline("vs_glass_cover", "glass_up", false),
            glass: pipeline("vs_glass", "fs_glass", true),
            present: pipeline("vs_glass_cover", "glass_present", false),
            layout,
        }
    }

    fn bind(&self, buffer: &wgpu::Buffer, offset: u64, size: usize, clear: &wgpu::TextureView, soft: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass_bind_group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset, size: wgpu::BufferSize::new(size as u64) }),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(clear) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(soft) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }
}

/// The renderer's shaders with the glass ones after them, clipped like every other primitive.
fn source() -> String {
    // Storage or not, glass reads no instances.
    crate::fast::rounded_clip::shader(concat!(include_str!("../shaders.wgsl"), "\n", include_str!("../shaders_webgl.wgsl"), "\n", include_str!("glass.wgsl")))
}

/// One halving or doubling of a backdrop: the level it draws, and what it reads.
struct Pass {
    to: usize,
    from: usize,
    step: f32,
    group: wgpu::BindGroup,
}

/// A copy of part of the frame with its blurred levels.
struct Backdrop {
    size: [usize; 2],
    copy: wgpu::Texture,
    levels: Vec<(wgpu::TextureView, [u32; 2])>,
    passes: Vec<Pass>,
    /// One `Level` per pass, `stride` apart.
    uniforms: wgpu::Buffer,
    stride: u64,
    /// One for each shape drawn from this at once.
    looks: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
}

impl Backdrop {
    fn new(pipelines: &Pipelines, width: usize, height: usize, count: u32) -> Self {
        let device = &pipelines.device;
        let made: Vec<_> = (0..=count)
            .map(|level| {
                let side = |length: usize| length.div_ceil(1 << level).max(1) as u32;
                let use_of = if level == 0 { wgpu::TextureUsages::COPY_DST } else { wgpu::TextureUsages::RENDER_ATTACHMENT };
                let texture = texture(device, pipelines.format, side(width), side(height), use_of | wgpu::TextureUsages::TEXTURE_BINDING);
                let view = texture.create_view(&Default::default());
                (texture, view, [side(width), side(height)])
            })
            .collect();
        let copy = made[0].0.clone();
        let levels: Vec<_> = made.into_iter().map(|(_, view, size)| (view, size)).collect();
        let count = count as usize;
        let steps: Vec<_> = (1..=count).map(|to| (to, to - 1, 2.)).chain((1..count).rev().map(|to| (to, to + 1, 0.5))).collect();
        let stride = (size_of::<Level>() as u64).next_multiple_of(device.limits().min_uniform_buffer_offset_alignment as u64);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass_uniforms"),
            size: stride * steps.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let passes = steps
            .into_iter()
            .enumerate()
            .map(|(index, (to, from, step))| {
                let source = &levels[from].0;
                let group = pipelines.bind(&uniforms, stride * index as u64, size_of::<Level>(), source, source);
                Pass { to, from, step, group }
            })
            .collect();
        Self { size: [width, height], copy, levels, passes, uniforms, stride, looks: Vec::new() }
    }

    fn write_look(&mut self, pipelines: &Pipelines, queue: &wgpu::Queue, index: usize, uniforms: &GlassUniforms) {
        if index == self.looks.len() {
            let buffer = pipelines.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glass_look"),
                size: size_of::<GlassUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = pipelines.bind(&buffer, 0, size_of::<GlassUniforms>(), &self.levels[0].0, &self.levels[1].0);
            self.looks.push((buffer, group));
        }
        // SAFETY: `GlassUniforms` is `#[repr(C)]` and all `f32`, so it has no padding.
        let look = unsafe { std::slice::from_raw_parts((&raw const *uniforms).cast::<u8>(), size_of::<GlassUniforms>()) };
        queue.write_buffer(&self.looks[index].0, 0, look);
    }

    fn write_levels(&self, queue: &wgpu::Queue, draw: &GlassBackdrop) {
        for (index, pass) in self.passes.iter().enumerate() {
            let level = Level {
                source_size: self.levels[pass.from].1.map(|side| side as f32),
                step: pass.step,
                offset: if pass.step > 1. { draw.offset } else { draw.offset / 2. },
            };
            queue.write_buffer(&self.uniforms, self.stride * index as u64, bytemuck::bytes_of(&level));
        }
    }
}

/// A texture the size of the frame, for a window whose own can't be copied from.
struct Standin {
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
    size: [u32; 2],
    _uniforms: wgpu::Buffer,
}

#[derive(Default)]
pub(crate) struct Glasses {
    pipelines: Option<Pipelines>,
    /// Taken in the frame's order and kept while the sizes hold.
    backdrops: Vec<Backdrop>,
    used: usize,
    standin: Option<Standin>,
}

impl Glasses {
    fn for_target(&mut self, target: &FrameTarget) {
        let current = |held: &Pipelines| held.device == *target.device && held.format == target.format;
        if !self.pipelines.as_ref().is_some_and(current) {
            *self = Self { pipelines: Some(Pipelines::new(target)), ..Default::default() };
        }
    }

    /// Drops the textures of glass no longer shown.
    pub(crate) fn end_frame(&mut self) {
        self.backdrops.truncate(self.used);
        self.used = 0;
    }

    /// What a frame with glass is drawn into when `frame` can't be copied from (OpenGL windows); `None` when it can.
    pub(crate) fn standin(&mut self, target: &FrameTarget, frame: &wgpu::TextureView) -> Option<wgpu::TextureView> {
        let texture_of = frame.texture();
        if texture_of.usage().contains(wgpu::TextureUsages::COPY_SRC) {
            self.standin = None;
            return None;
        }
        self.for_target(target);
        let size = [texture_of.width(), texture_of.height()];
        if self.standin.as_ref().is_none_or(|held| held.size != size) {
            let pipelines = self.pipelines.as_ref()?;
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING;
            let view = texture(target.device, target.format, size[0], size[1], usage).create_view(&Default::default());
            let uniforms = target.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glass_standin_uniforms"),
                size: size_of::<Level>() as u64,
                usage: wgpu::BufferUsages::UNIFORM,
                mapped_at_creation: false,
            });
            let group = pipelines.bind(&uniforms, 0, size_of::<Level>(), &view, &view);
            self.standin = Some(Standin { view, group, size, _uniforms: uniforms });
        }
        self.standin.as_ref().map(|held| held.view.clone())
    }

    /// Puts what was drawn into the stand-in on the frame itself.
    pub(crate) fn present(&self, encoder: &mut wgpu::CommandEncoder, frame: &wgpu::TextureView) {
        if let (Some(pipelines), Some(standin)) = (&self.pipelines, &self.standin) {
            cover(encoder, frame, &pipelines.present, &standin.group);
        }
    }

    /// Copies and blurs what a run of glass reads from `frame`, between two passes. Returns what `draw` takes: each shape's backdrop
    /// and look.
    pub(crate) fn prepare(
        &mut self,
        target: &FrameTarget,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        viewport: (u32, u32),
        surfaces: &[PaintSurface],
    ) -> Vec<(usize, usize)> {
        self.for_target(target);
        let start = self.used;
        let Some(pipelines) = &self.pipelines else { return Vec::new() };
        let viewport = size(DevicePixels(viewport.0 as i32), DevicePixels(viewport.1 as i32));
        let GlassDraws { backdrops, shapes } = GlassDraws::new(surfaces, viewport);
        for draw in backdrops {
            let [x, y, width, height] = draw.region;
            let fits = |held: &Backdrop| held.size == [width, height] && held.levels.len() == draw.levels as usize + 1;
            if !self.backdrops.get(self.used).is_some_and(fits) {
                let made = Backdrop::new(pipelines, width, height, draw.levels);
                match self.backdrops.get_mut(self.used) {
                    Some(held) => *held = made,
                    None => self.backdrops.push(made),
                }
            }
            let backdrop = &self.backdrops[self.used];
            self.used += 1;
            backdrop.write_levels(target.queue, &draw);
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: frame.texture(),
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: x as u32, y: y as u32, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                backdrop.copy.as_image_copy(),
                wgpu::Extent3d { width: width as u32, height: height as u32, depth_or_array_layers: 1 },
            );
            for pass in &backdrop.passes {
                let pipeline = if pass.step > 1. { &pipelines.down } else { &pipelines.up };
                cover(encoder, &backdrop.levels[pass.to].0, pipeline, &pass.group);
            }
        }
        let mut looks = vec![0; self.used - start];
        shapes
            .iter()
            .map(|(index, uniforms)| {
                let look = looks[*index];
                looks[*index] += 1;
                self.backdrops[start + index].write_look(pipelines, target.queue, look, uniforms);
                (start + index, look)
            })
            .collect()
    }

    /// Draws the glass `prepare` made ready into the frame's pass.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, bound: &mut PassState, ready: &[(usize, usize)]) {
        let Some(pipelines) = &self.pipelines else { return };
        for (backdrop, look) in ready {
            bound.set_pipeline(pass, &pipelines.glass);
            bound.set_bind_group(pass, 1, &self.backdrops[*backdrop].looks[*look].1);
            pass.draw(0..4, 0..1);
        }
    }
}

/// Draws `pipeline` over the whole of `to`.
fn cover(encoder: &mut wgpu::CommandEncoder, to: &wgpu::TextureView, pipeline: &wgpu::RenderPipeline, group: &wgpu::BindGroup) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("glass_pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: to,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            depth_slice: None,
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(1, group, &[]);
    pass.draw(0..3, 0..1);
}

fn texture(device: &wgpu::Device, format: wgpu::TextureFormat, width: u32, height: u32, usage: wgpu::TextureUsages) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        texture_binding_view_dimension: None,
        label: Some("glass_texture"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn glass_shader_validates() {
        let module = naga::front::wgsl::parse_str(&super::source()).expect("glass shader parses");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .expect("glass shader validates");
    }
}
