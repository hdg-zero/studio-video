//! Post-processing: `UnrealBloomPass` and `OutputPass` of three.js r160, plus mip generation.

use std::cell::RefCell;
use std::collections::HashMap;

use chronophone_scene_abi::Frame;

use crate::{Gpu, HDR_FORMAT, OUTPUT_FORMAT};

const MIPS: usize = 5;
const KERNELS: [u32; MIPS] = [3, 5, 7, 9, 11];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    a: [f32; 4],
    b: [f32; 4],
    kernel: [u32; 4],
    coefficients: [[f32; 4]; 3],
}

/// A step of the chain: its uniforms and inputs.
struct Step {
    params: wgpu::Buffer,
    group: wgpu::BindGroup,
}

/// The bloom chain's targets and steps, for one size.
struct Chain {
    hdr: wgpu::TextureView,
    bright: wgpu::TextureView,
    horizontal: Vec<wgpu::TextureView>,
    vertical: Vec<wgpu::TextureView>,
    highpass: Step,
    blur_h: Vec<Step>,
    blur_v: Vec<Step>,
    composite: Step,
    add: Step,
    output: Step,
}

pub(crate) struct Post {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    dummy: wgpu::TextureView,
    highpass: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    add: wgpu::RenderPipeline,
    output: wgpu::RenderPipeline,
    shader: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    copies: RefCell<HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>>,
    chain: Option<Chain>,
}

fn gaussian_coefficients(kernel_radius: u32) -> [[f32; 4]; 3] {
    let mut c = [[0.0; 4]; 3];
    let r = f64::from(kernel_radius);
    for i in 0..kernel_radius as usize {
        let x = i as f64;
        c[i / 4][i % 4] = (0.39894 * (-0.5 * x * x / (r * r)).exp() / r) as f32;
    }
    c
}

/// `Math.round` of a positive number.
fn js_round_half(v: u32) -> u32 {
    (f64::from(v) / 2.0 + 0.5).floor() as u32
}

impl Post {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("post.wgsl"));
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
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
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(2),
                texture_entry(3),
                texture_entry(4),
                texture_entry(5),
                texture_entry(6),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // render targets of three.js: linear filtering, clamped
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let dummy = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("post dummy"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let make =
            |entry: &str, format, blend| fullscreen_pipeline(device, &shader, &pipeline_layout, entry, format, blend);
        let additive = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        Self {
            highpass: make("fs_highpass", HDR_FORMAT, None),
            blur: make("fs_blur", HDR_FORMAT, None),
            composite: make("fs_composite", HDR_FORMAT, None),
            // the bloom is added over the scene with three's AdditiveBlending (SRC_ALPHA, ONE)
            add: make("fs_copy", HDR_FORMAT, Some(wgpu::BlendState { color: additive, alpha: additive })),
            output: make("fs_output", OUTPUT_FORMAT, None),
            layout,
            sampler,
            dummy,
            shader,
            pipeline_layout,
            copies: RefCell::new(HashMap::new()),
            chain: None,
        }
    }

    fn step(&self, device: &wgpu::Device, inputs: &[&wgpu::TextureView], params: Params) -> Step {
        use wgpu::util::DeviceExt;
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("post params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let mut entries = vec![
            wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
        ];
        for i in 0..5 {
            let view = inputs.get(i).copied().unwrap_or(&self.dummy);
            entries.push(wgpu::BindGroupEntry {
                binding: 2 + i as u32,
                resource: wgpu::BindingResource::TextureView(view),
            });
        }
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post"),
            layout: &self.layout,
            entries: &entries,
        });
        Step { params: buffer, group }
    }

    /// (Re)creates the bloom chain for a `width` × `height` scene read from `hdr`.
    pub fn resize(&mut self, gpu: &Gpu, hdr: &wgpu::TextureView, width: u32, height: u32) {
        let device = &gpu.device;
        let target = |w: u32, h: u32| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("bloom"),
                    size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: HDR_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        // UnrealBloomPass.setSize: half resolution, then halved per mip (Math.round)
        let (mut rx, mut ry) = (js_round_half(width), js_round_half(height));
        let bright = target(rx, ry);
        let mut sizes = Vec::new();
        let (mut horizontal, mut vertical) = (Vec::new(), Vec::new());
        for _ in 0..MIPS {
            sizes.push((rx.max(1), ry.max(1)));
            horizontal.push(target(rx, ry));
            vertical.push(target(rx, ry));
            rx = js_round_half(rx);
            ry = js_round_half(ry);
        }
        let zero = Params { a: [0.0; 4], b: [0.0; 4], kernel: [0; 4], coefficients: [[0.0; 4]; 3] };
        let blur = |i: usize, dir: [f32; 2]| {
            let (w, h) = sizes[i];
            Params {
                a: [dir[0] / w as f32, dir[1] / h as f32, 0.0, 0.0],
                kernel: [KERNELS[i], 0, 0, 0],
                coefficients: gaussian_coefficients(KERNELS[i]),
                ..zero
            }
        };
        let mut blur_h = Vec::new();
        let mut blur_v = Vec::new();
        for i in 0..MIPS {
            let input = if i == 0 { &bright } else { &vertical[i - 1] };
            blur_h.push(self.step(device, &[input], blur(i, [1.0, 0.0])));
            blur_v.push(self.step(device, &[&horizontal[i]], blur(i, [0.0, 1.0])));
        }
        let verticals: Vec<&wgpu::TextureView> = vertical.iter().collect();
        self.chain = Some(Chain {
            highpass: self.step(device, &[hdr], zero),
            composite: self.step(device, &verticals, zero),
            add: self.step(device, &[&horizontal[0]], zero),
            output: self.step(device, &[hdr], zero),
            blur_h,
            blur_v,
            hdr: hdr.clone(),
            bright,
            horizontal,
            vertical,
        });
    }

    fn pass(
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        step: &Step,
        target: &wgpu::TextureView,
        clear: bool,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("post"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load },
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &step.group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Bloom over the HDR scene, then tone mapping into `output`.
    pub fn run(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        frame: &Frame,
        exposure: f32,
    ) {
        let chain = self.chain.as_ref().expect("Post::resize before Post::run");
        let write = |step: &Step, a: [f32; 4], b: [f32; 4]| {
            let p = Params { a, b, kernel: [0; 4], coefficients: [[0.0; 4]; 3] };
            gpu.queue.write_buffer(&step.params, 0, bytemuck::bytes_of(&p));
        };
        // a zero strength adds nothing: the passes are skipped
        if frame.bloom_strength > 0.0 {
            write(&chain.highpass, [0.0; 4], [frame.bloom_threshold, 0.01, 0.0, 0.0]);
            write(&chain.composite, [0.0; 4], [frame.bloom_strength, frame.bloom_radius, 0.0, 0.0]);
            Self::pass(encoder, &self.highpass, &chain.highpass, &chain.bright, true);
            for i in 0..MIPS {
                Self::pass(encoder, &self.blur, &chain.blur_h[i], &chain.horizontal[i], true);
                Self::pass(encoder, &self.blur, &chain.blur_v[i], &chain.vertical[i], true);
            }
            Self::pass(encoder, &self.composite, &chain.composite, &chain.horizontal[0], true);
            Self::pass(encoder, &self.add, &chain.add, &chain.hdr, false);
        }
        write(&chain.output, [exposure, 0.0, 0.0, 0.0], [0.0; 4]);
        Self::pass(encoder, &self.output, &chain.output, output, true);
    }

    /// Fills mip levels 1… of `texture` from level 0 (box filter, like `glGenerateMipmap`).
    pub fn generate_mipmaps(&self, gpu: &Gpu, texture: &wgpu::Texture, format: wgpu::TextureFormat, levels: u32) {
        let device = &gpu.device;
        let mut copies = self.copies.borrow_mut();
        let pipeline = copies.entry(format).or_insert_with(|| {
            fullscreen_pipeline(device, &self.shader, &self.pipeline_layout, "fs_copy", format, None)
        });
        let zero = Params { a: [0.0; 4], b: [0.0; 4], kernel: [0; 4], coefficients: [[0.0; 4]; 3] };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("mipmaps") });
        let level = |l: u32| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: l,
                mip_level_count: Some(1),
                ..wgpu::TextureViewDescriptor::default()
            })
        };
        for l in 1..levels {
            let src = level(l - 1);
            let dst = level(l);
            let step = self.step(device, &[&src], zero);
            Self::pass(&mut encoder, pipeline, &step, &dst, true);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}

fn fullscreen_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    entry: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_fullscreen"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}
