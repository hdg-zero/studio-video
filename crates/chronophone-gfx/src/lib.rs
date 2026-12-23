//! Renders the scenes' frames ([`chronophone_scene_abi::Frame`]) with wgpu, following three.js r160.
//!
//! The pipeline is the one of the TypeScript runtime: the scene is drawn in a linear HDR target
//! (`Rgba16Float`, MSAA), `UnrealBloomPass` adds its glow there, then `OutputPass` applies ACES
//! filmic tone mapping and the sRGB transfer into an 8-bit image that is read back. Materials,
//! fog, blending and draw order are three's (see `scene.wgsl`); draws arrive sorted.
//!
//! One [`Gpu`] (device and queue) is shared; each worker owns a [`Renderer`] with its resources
//! (geometries, textures, instance buffers keyed by the scene library's ids) and its targets.

// three.js names (d for a draw, m for a material…); pipeline keys mirror its state flags
#![allow(clippy::many_single_char_names, clippy::struct_excessive_bools)]

mod post;
mod resources;

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::Zeroable as _;
use chronophone_scene_abi::{
    Blending, Frame, Light, MaterialData, Primitive, ShaderSource, Shading, Side, UniformValue,
};
use wgpu::util::DeviceExt;

use crate::post::Post;
use crate::resources::{GpuGeometry, GpuInstances, GpuTexture};

/// Errors of the renderer.
#[derive(Debug, thiserror::Error)]
pub enum GfxError {
    /// No adapter matches the request.
    #[error("aucun adaptateur graphique {0}")]
    NoAdapter(&'static str),
    /// The device could not be created.
    #[error("création du périphérique graphique : {0}")]
    Device(String),
    /// wgpu reported an error while rendering.
    #[error("rendu : {0}")]
    Render(String),
}

/// Which adapter to use (`--gpu`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpuChoice {
    /// A hardware adapter if there is one, otherwise a software one.
    #[default]
    Auto,
    /// A hardware adapter only.
    Gpu,
    /// A software adapter only (lavapipe, llvmpipe).
    Cpu,
}

/// The device shared by the workers.
pub struct Gpu {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    info: wgpu::AdapterInfo,
    msaa_4x: bool,
}

/// The adapters wgpu sees (Vulkan and OpenGL ES): description, and whether it is a software
/// rasteriser; for `chronophone doctor`.
pub fn adapters() -> Vec<(String, bool)> {
    let backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    descriptor.backends = backends;
    let instance = wgpu::Instance::new(descriptor);
    pollster::block_on(instance.enumerate_adapters(backends))
        .iter()
        .map(|a| {
            let info = a.get_info();
            (
                format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type),
                info.device_type == wgpu::DeviceType::Cpu,
            )
        })
        .collect()
}

impl Gpu {
    /// Opens an adapter: hardware before software, Vulkan before OpenGL ES.
    pub fn new(choice: GpuChoice) -> Result<Arc<Self>, GfxError> {
        let backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        descriptor.backends = backends;
        let instance = wgpu::Instance::new(descriptor);
        let adapters = pollster::block_on(instance.enumerate_adapters(backends));
        let software = |a: &wgpu::Adapter| a.get_info().device_type == wgpu::DeviceType::Cpu;
        let rank = |a: &wgpu::Adapter| {
            let info = a.get_info();
            let kind = match info.device_type {
                wgpu::DeviceType::DiscreteGpu => 0,
                wgpu::DeviceType::IntegratedGpu => 1,
                wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 2,
                wgpu::DeviceType::Cpu => 3,
            };
            (kind, u8::from(info.backend != wgpu::Backend::Vulkan))
        };
        let mut candidates: Vec<wgpu::Adapter> = adapters
            .into_iter()
            .filter(|a| match choice {
                GpuChoice::Auto => true,
                GpuChoice::Gpu => !software(a),
                GpuChoice::Cpu => software(a),
            })
            .collect();
        candidates.sort_by_key(rank);
        let adapter = candidates.into_iter().next().ok_or(GfxError::NoAdapter(match choice {
            GpuChoice::Auto => "",
            GpuChoice::Gpu => "matériel",
            GpuChoice::Cpu => "logiciel (rasteriseur Vulkan lavapipe ; Arch : sudo pacman -S vulkan-swrast)",
        }))?;
        let info = adapter.get_info();
        let msaa_4x = adapter
            .get_texture_format_features(HDR_FORMAT)
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("chronophone-gfx"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..wgpu::DeviceDescriptor::default()
        }))
        .map_err(|e| GfxError::Device(e.to_string()))?;
        Ok(Arc::new(Self { device, queue, info, msaa_4x }))
    }

    /// Adapter name and backend, for `doctor` and the logs.
    pub fn describe(&self) -> String {
        format!("{} ({:?}, {:?})", self.info.name, self.info.backend, self.info.device_type)
    }

    /// The adapter is a software rasteriser.
    pub fn is_software(&self) -> bool {
        self.info.device_type == wgpu::DeviceType::Cpu
    }
}

/// Size and sampling of the images.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    /// Width in device pixels.
    pub width: u32,
    /// Height in device pixels.
    pub height: u32,
    /// Device pixels per CSS pixel.
    pub pixel_ratio: f32,
    /// MSAA samples asked for (`look.msaa`; 0 or 1: none, otherwise 4).
    pub msaa: u32,
    /// Tone mapping exposure.
    pub exposure: f32,
}

/// An RGBA8 image, rows from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Pixels.
    pub data: Vec<u8>,
}

pub(crate) const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub(crate) const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
const MAX_LIGHTS: usize = 16;
const DRAW_STRIDE: u64 = 512;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LightUniform {
    kind: u32,
    distance: f32,
    decay: f32,
    _pad: f32,
    vector: [f32; 4],
    color: [f32; 4],
    ground: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniform {
    projection: [f32; 16],
    fog_color: [f32; 3],
    fog_density: f32,
    ambient: [f32; 3],
    light_count: u32,
    viewport: [f32; 2],
    point_scale: f32,
    pixel_ratio: f32,
    lights: [LightUniform; MAX_LIGHTS],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DrawUniform {
    model_view: [f32; 16],
    model: [f32; 16],
    normal_matrix: [[f32; 4]; 3],
    map_transform: [[f32; 4]; 3],
    color: [f32; 3],
    opacity: f32,
    emissive: [f32; 3],
    roughness: f32,
    center: [f32; 2],
    size: f32,
    rotation: f32,
    metalness: f32,
    alpha_test: f32,
    flags: u32,
    shading: u32,
}

/// Feature bits of `DrawUniforms.flags` (same values as `scene.wgsl`).
mod flags {
    pub const MAP: u32 = 1;
    pub const VERTEX_COLORS: u32 = 2;
    pub const FOG: u32 = 4;
    pub const FLAT: u32 = 8;
    pub const DOUBLE_SIDED: u32 = 16;
    pub const FLIP_SIDED: u32 = 32;
    pub const INSTANCED: u32 = 64;
    pub const INSTANCE_COLOR: u32 = 128;
    pub const OPAQUE: u32 = 256;
    pub const SIZE_ATTENUATION: u32 = 512;
    pub const COLOR_ALPHA: u32 = 1024;
}

/// What a draw's pipeline depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PipelineKey {
    kind: DrawKind,
    topology: wgpu::PrimitiveTopology,
    blending: Option<Blending>,
    cull: Option<wgpu::Face>,
    front_ccw: bool,
    depth_test: bool,
    depth_write: bool,
    color_alpha: bool,
    /// Attributes the geometry lacks (`ATTR_*`): read with a zero stride from a constant buffer.
    missing: u8,
    /// The custom shader drawing it (`Shading::Custom`).
    custom: Option<u32>,
}

const ATTR_NORMAL: u8 = 1;
const ATTR_UV: u8 = 2;
const ATTR_COLOR: u8 = 4;
const ATTR_INSTANCE: u8 = 8;
const ATTR_INSTANCE_COLOR: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum DrawKind {
    Mesh,
    Points,
    Sprite,
}

/// The size-dependent textures.
struct Targets {
    width: u32,
    height: u32,
    samples: u32,
    msaa: Option<wgpu::TextureView>,
    hdr_view: wgpu::TextureView,
    depth: wgpu::TextureView,
    output: wgpu::Texture,
    output_view: wgpu::TextureView,
    readback: wgpu::Buffer,
    padded_row: u32,
}

/// A draw call as issued: a draw of the frame, or one side of a double-sided transparent one.
struct Pass {
    draw: usize,
    side: Side,
    key: PipelineKey,
}

/// A worker's renderer: its resources and targets on the shared device.
pub struct Renderer {
    gpu: Arc<Gpu>,
    shader: wgpu::ShaderModule,
    draw_layout: wgpu::BindGroupLayout,
    texture_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<PipelineKey, wgpu::RenderPipeline>,
    frame_buffer: wgpu::Buffer,
    frame_group: wgpu::BindGroup,
    draw_buffer: wgpu::Buffer,
    draw_group: wgpu::BindGroup,
    draw_capacity: u64,
    geometries: HashMap<u32, GpuGeometry>,
    textures: HashMap<u32, GpuTexture>,
    instances: HashMap<u32, GpuInstances>,
    white: GpuTexture,
    dummy_zero: wgpu::Buffer,
    dummy_identity: wgpu::Buffer,
    dummy_one: wgpu::Buffer,
    post: Post,
    targets: Option<Targets>,
    warnings: Vec<String>,
    /// Custom shaders: their uniforms and compiled module (`None`: did not compile).
    custom: Vec<CustomShader>,
    custom_layout: wgpu::BindGroupLayout,
    custom_pipeline_layout: wgpu::PipelineLayout,
}

/// A custom shader's uniforms (name, WGSL type) and its module (`None`: did not compile).
type CustomShader = (Vec<(String, String)>, Option<wgpu::ShaderModule>);

/// The WGSL module of a custom shader: the scene shader (vertex stage, varyings), its uniforms
/// as the fields of `u` (one 16-byte slot each), its code, and the fragment entry point.
fn custom_module_source(source: &ShaderSource) -> String {
    use std::fmt::Write as _;
    let mut out = String::from(include_str!("scene.wgsl"));
    out.push_str("\n// --- custom shader ---\n\nstruct CustomUniforms {\n");
    for (name, ty) in &source.uniforms {
        let _ = writeln!(out, "    @align(16) {name}: {ty},");
    }
    if source.uniforms.is_empty() {
        out.push_str("    unused: vec4f,\n");
    }
    out.push_str(
        "}\n@group(3) @binding(0) var<uniform> u: CustomUniforms;\n\n\
         struct ShaderInput {\n    uv: vec2f,\n    view_position: vec3f,\n    view_normal: vec3f,\n    front_facing: bool,\n}\n\n",
    );
    out.push_str(&source.fragment);
    out.push_str(
        "\n\n@fragment\nfn fs_custom(in: Varyings, @builtin(front_facing) front_facing: bool) -> Fragment {\n\
         \x20   var out: Fragment;\n\
         \x20   out.color = fragment(ShaderInput(in.uv, in.view_position, in.view_normal, front_facing));\n\
         \x20   return out;\n}\n",
    );
    out
}

/// The uniform buffer of a custom draw: each declared uniform in its 16-byte slot.
fn custom_uniforms(declared: &[(String, String)], values: &[(String, UniformValue)]) -> Vec<f32> {
    let mut out = vec![0.0; declared.len().max(1) * 4];
    for (i, (name, _)) in declared.iter().enumerate() {
        let slot = &mut out[i * 4..i * 4 + 4];
        match values.iter().find(|(n, _)| n == name).map(|(_, v)| v) {
            Some(UniformValue::Float(v)) => slot[0] = *v,
            Some(UniformValue::Vec2(v)) => slot[..2].copy_from_slice(v),
            Some(UniformValue::Vec3(v)) => slot[..3].copy_from_slice(v),
            Some(UniformValue::Texture(_)) | None => {}
        }
    }
    out
}

impl Renderer {
    /// A renderer on `gpu`.
    pub fn new(gpu: Arc<Gpu>) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("scene.wgsl"));
        let uniform_entry = |binding, dynamic| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: dynamic,
                min_binding_size: None,
            },
            count: None,
        };
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[uniform_entry(0, false)],
        });
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("draw"),
            entries: &[uniform_entry(0, true)],
        });
        let texture_layout = resources::texture_layout(device);
        let custom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("custom uniforms"),
            entries: &[uniform_entry(0, false)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(&frame_layout), Some(&draw_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let custom_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("custom shader"),
            bind_group_layouts: &[Some(&frame_layout), Some(&draw_layout), Some(&texture_layout), Some(&custom_layout)],
            immediate_size: 0,
        });
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame uniforms"),
            size: size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &frame_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: frame_buffer.as_entire_binding() }],
        });
        let (draw_buffer, draw_group) = Self::draw_buffer(device, &draw_layout, 64);
        let init = |label, contents: &[f32]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(contents),
                usage: wgpu::BufferUsages::VERTEX,
            })
        };
        let dummy_zero = init("zero attribute", &[0.0; 16]);
        let dummy_identity = init(
            "identity instance",
            &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        );
        let dummy_one = init("white attribute", &[1.0, 1.0, 1.0, 1.0]);
        let post = Post::new(&gpu);
        let white = GpuTexture::white(&gpu, &texture_layout);
        Self {
            shader,
            draw_layout,
            texture_layout,
            pipeline_layout,
            pipelines: HashMap::new(),
            frame_buffer,
            frame_group,
            draw_buffer,
            draw_group,
            draw_capacity: 64,
            geometries: HashMap::new(),
            textures: HashMap::new(),
            instances: HashMap::new(),
            white,
            dummy_zero,
            dummy_identity,
            dummy_one,
            post,
            targets: None,
            warnings: Vec::new(),
            custom: Vec::new(),
            custom_layout,
            custom_pipeline_layout,
            gpu,
        }
    }

    /// The custom shaders of the scene library (`CapsuleInfo::shaders`), compiled once; one that
    /// does not compile is reported in the warnings and its draws are skipped.
    pub fn set_shaders(&mut self, shaders: &[ShaderSource]) {
        let device = self.gpu.device.clone();
        self.pipelines.retain(|k, _| k.custom.is_none());
        self.custom = shaders
            .iter()
            .enumerate()
            .map(|(i, source)| {
                if let Some((name, _)) =
                    source.uniforms.iter().find(|(_, ty)| !matches!(ty.as_str(), "f32" | "vec2f" | "vec3f"))
                {
                    self.warnings.push(format!(
                        "shader personnalisé {i} : uniforme {name} non pris en charge (f32, vec2f ou vec3f seulement)"
                    ));
                    return (source.uniforms.clone(), None);
                }
                let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
                let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("custom shader"),
                    source: wgpu::ShaderSource::Wgsl(custom_module_source(source).into()),
                });
                let module = match pollster::block_on(scope.pop()) {
                    None => Some(module),
                    Some(e) => {
                        self.warnings.push(format!("shader personnalisé {i} : {e}"));
                        None
                    }
                };
                (source.uniforms.clone(), module)
            })
            .collect();
    }

    fn draw_buffer(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        capacity: u64,
    ) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("draw uniforms"),
            size: capacity * DRAW_STRIDE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("draw"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(size_of::<DrawUniform>() as u64),
                }),
            }],
        });
        (buffer, group)
    }

    /// Warnings collected since the last call (unsupported features met while rendering).
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    fn warn_once(&mut self, message: String) {
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    fn ensure_targets(&mut self, target: &Target) {
        let samples = if target.msaa > 1 && self.gpu.msaa_4x { 4 } else { 1 };
        if let Some(t) = &self.targets
            && t.width == target.width
            && t.height == target.height
            && t.samples == samples
        {
            return;
        }
        if self.targets.as_ref().is_some_and(|t| t.samples != samples) {
            self.pipelines.clear();
        }
        let device = &self.gpu.device;
        let size = wgpu::Extent3d { width: target.width, height: target.height, depth_or_array_layers: 1 };
        let texture = |label, format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let msaa = (samples > 1).then(|| view(&texture("hdr msaa", HDR_FORMAT, samples, attachment)));
        let hdr = texture("hdr", HDR_FORMAT, 1, attachment | wgpu::TextureUsages::TEXTURE_BINDING);
        let depth = view(&texture("depth", DEPTH_FORMAT, samples, attachment));
        let output = texture("output", OUTPUT_FORMAT, 1, attachment | wgpu::TextureUsages::COPY_SRC);
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = (target.width * 4).div_ceil(align) * align;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(padded_row) * u64::from(target.height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let hdr_view = view(&hdr);
        self.post.resize(&self.gpu, &hdr_view, target.width, target.height);
        self.targets = Some(Targets {
            width: target.width,
            height: target.height,
            samples,
            msaa,
            hdr_view,
            depth,
            output_view: view(&output),
            output,
            readback,
            padded_row,
        });
    }

    fn ensure_pipeline(&mut self, key: PipelineKey) {
        if self.pipelines.contains_key(&key) {
            return;
        }
        let samples = self.targets.as_ref().map_or(1, |t| t.samples);
        let (module, layout, fragment) = match key.custom {
            Some(n) => match self.custom.get(n as usize).and_then(|c| c.1.as_ref()) {
                Some(m) => (m, &self.custom_pipeline_layout, "fs_custom"),
                None => return,
            },
            None => (&self.shader, &self.pipeline_layout, "fs_mesh"),
        };
        let pipeline = create_pipeline(&self.gpu.device, module, layout, fragment, key, samples);
        self.pipelines.insert(key, pipeline);
    }

    /// Uploads what changed in `frame`.
    fn upload(&mut self, frame: &Frame) {
        for (id, g) in &frame.geometries {
            self.geometries.insert(*id, GpuGeometry::new(&self.gpu.device, g));
        }
        for (id, t) in &frame.textures {
            self.textures.insert(*id, GpuTexture::new(&self.gpu, &self.texture_layout, &self.post, t));
        }
        for (id, i) in &frame.instances {
            self.instances.insert(*id, GpuInstances::new(&self.gpu.device, i));
        }
    }

    /// Renders `frame` and reads the image back.
    pub fn render(&mut self, frame: &Frame, target: &Target) -> Result<Image, GfxError> {
        let device = self.gpu.device.clone();
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        self.ensure_targets(target);
        self.upload(frame);
        self.write_frame_uniforms(frame, target);
        let passes = self.plan(frame);
        self.write_draw_uniforms(frame, &passes);
        for p in &passes {
            self.ensure_pipeline(p.key);
        }
        let loops: Vec<Option<wgpu::Buffer>> = passes.iter().map(|p| self.loop_indices(frame, p)).collect();
        let customs: Vec<Option<wgpu::BindGroup>> = passes
            .iter()
            .map(|p| {
                let n = p.key.custom? as usize;
                let material = &frame.materials[frame.draws[p.draw].material as usize];
                let data = custom_uniforms(&self.custom[n].0, &material.uniforms);
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("custom uniforms"),
                    contents: bytemuck::cast_slice(&data),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("custom uniforms"),
                    layout: &self.custom_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
                }))
            })
            .collect();

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        let t = self.targets.as_ref().expect("targets are set above");
        {
            let bg = frame.background;
            let (view, resolve_target) = match &t.msaa {
                Some(m) => (m, Some(&t.hdr_view)),
                None => (&t.hdr_view, None),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(bg[0]),
                            g: f64::from(bg[1]),
                            b: f64::from(bg[2]),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.frame_group, &[]);
            for (i, ((p, loop_buffer), custom)) in passes.iter().zip(&loops).zip(&customs).enumerate() {
                let d = &frame.draws[p.draw];
                let material = &frame.materials[d.material as usize];
                let Some(pipeline) = self.pipelines.get(&p.key) else { continue };
                pass.set_pipeline(pipeline);
                if let Some(group) = custom {
                    pass.set_bind_group(3, group, &[]);
                }
                pass.set_bind_group(1, &self.draw_group, &[(i as u64 * DRAW_STRIDE) as u32]);
                let texture = material.map.and_then(|m| self.textures.get(&m)).unwrap_or(&self.white);
                pass.set_bind_group(2, &texture.bind_group, &[]);
                match p.key.kind {
                    DrawKind::Sprite => pass.draw(0..6, 0..1),
                    DrawKind::Points => {
                        let Some(g) = self.geometries.get(&d.geometry) else { continue };
                        pass.set_vertex_buffer(0, g.position.slice(..));
                        pass.set_vertex_buffer(1, g.color.as_ref().unwrap_or(&self.dummy_one).slice(..));
                        pass.draw(0..6, d.start..d.start + d.count);
                    }
                    DrawKind::Mesh => {
                        let Some(g) = self.geometries.get(&d.geometry) else { continue };
                        pass.set_vertex_buffer(0, g.position.slice(..));
                        pass.set_vertex_buffer(1, g.normal.as_ref().unwrap_or(&self.dummy_zero).slice(..));
                        pass.set_vertex_buffer(2, g.uv.as_ref().unwrap_or(&self.dummy_zero).slice(..));
                        pass.set_vertex_buffer(3, g.color.as_ref().unwrap_or(&self.dummy_one).slice(..));
                        let inst = if d.instances > 0 { self.instances.get(&d.object) } else { None };
                        pass.set_vertex_buffer(4, inst.map_or(&self.dummy_identity, |i| &i.matrices).slice(..));
                        let colors = inst.and_then(|i| i.colors.as_ref()).unwrap_or(&self.dummy_one);
                        pass.set_vertex_buffer(5, colors.slice(..));
                        let instances = 0..d.instances.max(1);
                        if let Some(b) = loop_buffer {
                            pass.set_index_buffer(b.slice(..), wgpu::IndexFormat::Uint32);
                            pass.draw_indexed(0..d.count + 1, 0, instances);
                        } else if d.indexed {
                            let index = if material.wireframe { g.wireframe_index.as_ref() } else { g.index.as_ref() };
                            let Some(index) = index else { continue };
                            pass.set_index_buffer(index.slice(..), wgpu::IndexFormat::Uint32);
                            pass.draw_indexed(d.start..d.start + d.count, 0, instances);
                        } else {
                            pass.draw(d.start..d.start + d.count, instances);
                        }
                    }
                }
            }
        }
        self.post.run(&self.gpu, &mut encoder, &t.output_view, frame, target.exposure);
        encoder.copy_texture_to_buffer(
            t.output.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &t.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(t.padded_row),
                    rows_per_image: Some(t.height),
                },
            },
            wgpu::Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 },
        );
        let submission = self.gpu.queue.submit([encoder.finish()]);
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(GfxError::Render(e.to_string()));
        }
        read_back(&self.gpu, t, submission)
    }

    fn write_frame_uniforms(&mut self, frame: &Frame, target: &Target) {
        let mut lights = [LightUniform::zeroed(); MAX_LIGHTS];
        if frame.lights.len() > MAX_LIGHTS {
            self.warn_once(format!("plus de {MAX_LIGHTS} lumières : les suivantes sont ignorées"));
        }
        let v4 = |v: [f32; 3]| [v[0], v[1], v[2], 0.0];
        for (slot, l) in lights.iter_mut().zip(&frame.lights) {
            *slot = match *l {
                Light::Hemisphere { direction, sky, ground } => LightUniform {
                    kind: 0,
                    vector: v4(direction),
                    color: v4(sky),
                    ground: v4(ground),
                    ..LightUniform::zeroed()
                },
                Light::Directional { direction, color } => {
                    LightUniform { kind: 1, vector: v4(direction), color: v4(color), ..LightUniform::zeroed() }
                }
                Light::Point { position, color, distance, decay } => LightUniform {
                    kind: 2,
                    distance,
                    decay,
                    vector: v4(position),
                    color: v4(color),
                    ..LightUniform::zeroed()
                },
            };
        }
        let u = FrameUniform {
            projection: frame.projection,
            fog_color: frame.fog_color,
            fog_density: frame.fog_density,
            ambient: frame.ambient,
            light_count: frame.lights.len().min(MAX_LIGHTS) as u32,
            viewport: [target.width as f32, target.height as f32],
            // PointsMaterial's `scale`: half the CSS height (three's `_height * 0.5`)
            point_scale: target.height as f32 / target.pixel_ratio * 0.5,
            pixel_ratio: target.pixel_ratio,
            lights,
        };
        self.gpu.queue.write_buffer(&self.frame_buffer, 0, bytemuck::bytes_of(&u));
    }

    /// The passes of the frame: a draw, or two for a double-sided transparent material (back
    /// faces then front faces, as three.js does unless `forceSinglePass`).
    fn plan(&mut self, frame: &Frame) -> Vec<Pass> {
        let mut passes = Vec::with_capacity(frame.draws.len());
        for (i, d) in frame.draws.iter().enumerate() {
            let Some(m) = frame.materials.get(d.material as usize) else { continue };
            let custom = match m.shading {
                Shading::Custom(n) if self.custom.get(n as usize).is_some_and(|c| c.1.is_some()) => Some(n),
                Shading::Custom(n) => {
                    self.warn_once(format!("shader personnalisé {n} absent ou invalide : non dessiné"));
                    continue;
                }
                _ => None,
            };
            let kind = match d.primitive {
                Primitive::Points => DrawKind::Points,
                Primitive::Sprite => DrawKind::Sprite,
                _ => DrawKind::Mesh,
            };
            let topology = match d.primitive {
                Primitive::Triangles if m.wireframe => wgpu::PrimitiveTopology::LineList,
                Primitive::Triangles | Primitive::Points | Primitive::Sprite => wgpu::PrimitiveTopology::TriangleList,
                Primitive::Lines => wgpu::PrimitiveTopology::LineList,
                Primitive::LineStrip | Primitive::LineLoop => wgpu::PrimitiveTopology::LineStrip,
            };
            if kind == DrawKind::Points && d.indexed {
                self.warn_once("nuage de points indexé : l'index est ignoré".to_owned());
            }
            let geometry = self.geometries.get(&d.geometry);
            let color_alpha = kind != DrawKind::Sprite && geometry.is_some_and(|g| g.color_alpha);
            let inst = if d.instances > 0 { self.instances.get(&d.object) } else { None };
            let missing = [
                (geometry.is_none_or(|g| g.normal.is_none()), ATTR_NORMAL),
                (geometry.is_none_or(|g| g.uv.is_none()), ATTR_UV),
                (geometry.is_none_or(|g| g.color.is_none()), ATTR_COLOR),
                (inst.is_none(), ATTR_INSTANCE),
                (inst.is_none_or(|i| i.colors.is_none()), ATTR_INSTANCE_COLOR),
            ]
            .iter()
            .filter(|(m, _)| *m)
            .fold(0, |acc, (_, bit)| acc | bit);
            // three.js: no blending for an opaque material in normal blending
            let blending = if m.blending == Blending::None || (m.blending == Blending::Normal && !m.transparent) {
                None
            } else {
                Some(m.blending)
            };
            let triangles = topology == wgpu::PrimitiveTopology::TriangleList && kind == DrawKind::Mesh;
            let base = PipelineKey {
                kind,
                topology,
                blending,
                cull: None,
                front_ccw: determinant3(&d.model) >= 0.0,
                depth_test: m.depth_test,
                depth_write: m.depth_write,
                color_alpha,
                missing,
                custom,
            };
            let sides: &[Side] = if m.transparent && m.side == Side::Double && triangles {
                &[Side::Back, Side::Front]
            } else {
                std::slice::from_ref(&m.side)
            };
            for &side in sides {
                let cull = match side {
                    _ if !triangles => None,
                    Side::Front => Some(wgpu::Face::Back),
                    Side::Back => Some(wgpu::Face::Front),
                    Side::Double => None,
                };
                passes.push(Pass { draw: i, side, key: PipelineKey { cull, ..base } });
            }
        }
        passes
    }

    fn write_draw_uniforms(&mut self, frame: &Frame, passes: &[Pass]) {
        let n = passes.len().max(1) as u64;
        if n > self.draw_capacity {
            let capacity = n.next_power_of_two();
            (self.draw_buffer, self.draw_group) = Self::draw_buffer(&self.gpu.device, &self.draw_layout, capacity);
            self.draw_capacity = capacity;
        }
        let mut bytes = vec![0u8; (n * DRAW_STRIDE) as usize];
        for (i, p) in passes.iter().enumerate() {
            let d = &frame.draws[p.draw];
            let m = &frame.materials[d.material as usize];
            let g = self.geometries.get(&d.geometry);
            let inst = if d.instances > 0 { self.instances.get(&d.object) } else { None };
            let has_map = m.map.is_some_and(|t| self.textures.contains_key(&t));
            let u = draw_uniform(d, m, p.side, g, inst, has_map);
            let at = i * DRAW_STRIDE as usize;
            bytes[at..at + size_of::<DrawUniform>()].copy_from_slice(bytemuck::bytes_of(&u));
        }
        self.gpu.queue.write_buffer(&self.draw_buffer, 0, &bytes);
    }

    /// `LineLoop`: a strip closed by repeating its first vertex.
    fn loop_indices(&self, frame: &Frame, p: &Pass) -> Option<wgpu::Buffer> {
        let d = &frame.draws[p.draw];
        if d.primitive != Primitive::LineLoop || d.count == 0 {
            return None;
        }
        let g = self.geometries.get(&d.geometry)?;
        let mut indices: Vec<u32> = if d.indexed {
            g.index_data.get(d.start as usize..(d.start + d.count) as usize)?.to_vec()
        } else {
            (d.start..d.start + d.count).collect()
        };
        indices.push(indices[0]);
        Some(self.gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("line loop"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        }))
    }
}

fn read_back(gpu: &Gpu, t: &Targets, submission: wgpu::SubmissionIndex) -> Result<Image, GfxError> {
    let slice = t.readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
        .map_err(|e| GfxError::Render(e.to_string()))?;
    rx.recv().map_err(|e| GfxError::Render(e.to_string()))?.map_err(|e| GfxError::Render(e.to_string()))?;
    let mut data = Vec::with_capacity((t.width * t.height * 4) as usize);
    {
        let mapped = slice.get_mapped_range().map_err(|e| GfxError::Render(e.to_string()))?;
        for row in mapped.chunks_exact(t.padded_row as usize) {
            data.extend_from_slice(&row[..(t.width * 4) as usize]);
        }
    }
    t.readback.unmap();
    Ok(Image { width: t.width, height: t.height, data })
}

fn blend_state(b: Blending) -> wgpu::BlendState {
    use wgpu::BlendFactor as F;
    let c =
        |src_factor, dst_factor| wgpu::BlendComponent { src_factor, dst_factor, operation: wgpu::BlendOperation::Add };
    // three.js r160, premultipliedAlpha false
    match b {
        Blending::Normal | Blending::None => {
            wgpu::BlendState { color: c(F::SrcAlpha, F::OneMinusSrcAlpha), alpha: c(F::One, F::OneMinusSrcAlpha) }
        }
        Blending::Additive => wgpu::BlendState { color: c(F::SrcAlpha, F::One), alpha: c(F::SrcAlpha, F::One) },
        Blending::Multiply => wgpu::BlendState { color: c(F::Zero, F::Src), alpha: c(F::Zero, F::Src) },
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    fragment: &str,
    key: PipelineKey,
    samples: u32,
) -> wgpu::RenderPipeline {
    use wgpu::VertexStepMode::{Instance, Vertex};
    const POSITION: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Float32x3];
    const NORMAL: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![1 => Float32x3];
    const UV: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![2 => Float32x2];
    const COLOR3: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![3 => Float32x3];
    const COLOR4: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![3 => Float32x4];
    const MATRIX: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
    const ICOLOR: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![8 => Float32x3];
    let vertex = |step_mode, array_stride, attributes: &'static [wgpu::VertexAttribute]| {
        Some(wgpu::VertexBufferLayout { array_stride, step_mode, attributes })
    };
    let (color, color_stride): (&'static [wgpu::VertexAttribute], u64) =
        if key.color_alpha { (&COLOR4, 16) } else { (&COLOR3, 12) };
    let stride = |bit: u8, s: u64| if key.missing & bit == 0 { s } else { 0 };
    let (entry, buffers) = match key.kind {
        DrawKind::Mesh => (
            "vs_mesh",
            vec![
                vertex(Vertex, 12, &POSITION),
                vertex(Vertex, stride(ATTR_NORMAL, 12), &NORMAL),
                vertex(Vertex, stride(ATTR_UV, 8), &UV),
                vertex(Vertex, stride(ATTR_COLOR, color_stride), color),
                vertex(Instance, stride(ATTR_INSTANCE, 64), &MATRIX),
                vertex(Instance, stride(ATTR_INSTANCE_COLOR, 12), &ICOLOR),
            ],
        ),
        DrawKind::Points => (
            "vs_points",
            vec![vertex(Instance, 12, &POSITION), vertex(Instance, stride(ATTR_COLOR, color_stride), color)],
        ),
        DrawKind::Sprite => ("vs_sprite", vec![]),
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("scene"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: HDR_FORMAT,
                blend: key.blending.map(blend_state),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: key.topology,
            strip_index_format: (key.topology == wgpu::PrimitiveTopology::LineStrip)
                .then_some(wgpu::IndexFormat::Uint32),
            front_face: if key.front_ccw { wgpu::FrontFace::Ccw } else { wgpu::FrontFace::Cw },
            cull_mode: key.cull,
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(key.depth_write),
            depth_compare: Some(if key.depth_test {
                wgpu::CompareFunction::LessEqual
            } else {
                wgpu::CompareFunction::Always
            }),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState { count: samples, ..wgpu::MultisampleState::default() },
        multiview_mask: None,
        cache: None,
    })
}

/// Sign of the model matrix' determinant: a mirrored object has its winding reversed.
fn determinant3(m: &[f32; 16]) -> f32 {
    let (a, b, c) = ([m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]);
    a[0] * (b[1] * c[2] - b[2] * c[1]) - b[0] * (a[1] * c[2] - a[2] * c[1]) + c[0] * (a[1] * b[2] - a[2] * b[1])
}

fn mat3_columns(m: &[f32; 9]) -> [[f32; 4]; 3] {
    [[m[0], m[1], m[2], 0.0], [m[3], m[4], m[5], 0.0], [m[6], m[7], m[8], 0.0]]
}

fn draw_uniform(
    d: &chronophone_scene_abi::Draw,
    m: &MaterialData,
    side: Side,
    g: Option<&GpuGeometry>,
    inst: Option<&GpuInstances>,
    has_map: bool,
) -> DrawUniform {
    let points_or_sprite = matches!(d.primitive, Primitive::Points | Primitive::Sprite);
    let vertex_colors = m.vertex_colors && d.primitive != Primitive::Sprite && g.is_some_and(|g| g.color.is_some());
    let bits = [
        (has_map, flags::MAP),
        (vertex_colors, flags::VERTEX_COLORS),
        (vertex_colors && g.is_some_and(|g| g.color_alpha), flags::COLOR_ALPHA),
        (m.fog, flags::FOG),
        (m.flat_shading, flags::FLAT),
        (side == Side::Double, flags::DOUBLE_SIDED),
        (side == Side::Back, flags::FLIP_SIDED),
        (inst.is_some(), flags::INSTANCED),
        (inst.is_some_and(|i| i.colors.is_some()), flags::INSTANCE_COLOR),
        (!m.transparent && m.blending == Blending::Normal, flags::OPAQUE),
        (m.size_attenuation, flags::SIZE_ATTENUATION),
    ];
    let shading = match m.shading {
        Shading::Lambert if !points_or_sprite => 1,
        Shading::Standard if !points_or_sprite => 2,
        _ => 0,
    };
    DrawUniform {
        model_view: d.model_view,
        model: d.model,
        normal_matrix: mat3_columns(&d.normal_matrix),
        map_transform: mat3_columns(&m.map_transform),
        color: m.color,
        opacity: m.opacity,
        emissive: m.emissive,
        roughness: m.roughness,
        center: d.center,
        size: m.size,
        rotation: m.rotation,
        metalness: m.metalness,
        alpha_test: m.alpha_test,
        flags: bits.iter().filter(|(on, _)| *on).fold(0, |f, (_, b)| f | b),
        shading,
    }
}
