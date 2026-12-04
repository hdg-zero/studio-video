//! GPU copies of the scene library's geometries, textures and instance buffers.

use chronophone_scene_abi::{Filter, GeometryData, InstanceData, TextureData, Wrap};
use wgpu::util::DeviceExt;

use crate::Gpu;
use crate::post::Post;

/// A geometry's buffers.
pub(crate) struct GpuGeometry {
    pub position: wgpu::Buffer,
    pub normal: Option<wgpu::Buffer>,
    pub uv: Option<wgpu::Buffer>,
    pub color: Option<wgpu::Buffer>,
    /// The colour attribute has 4 components.
    pub color_alpha: bool,
    pub index: Option<wgpu::Buffer>,
    /// Kept for `LineLoop`, whose closing index is added on the CPU.
    pub index_data: Vec<u32>,
    pub wireframe_index: Option<wgpu::Buffer>,
}

fn vertex_buffer(device: &wgpu::Device, label: &str, data: &[f32]) -> wgpu::Buffer {
    // an empty buffer cannot be bound: keep one zeroed vertex
    let fallback = [0.0f32; 4];
    let data = if data.is_empty() { &fallback[..] } else { data };
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(data),
        usage: wgpu::BufferUsages::VERTEX,
    })
}

fn index_buffer(device: &wgpu::Device, label: &str, data: &[u32]) -> wgpu::Buffer {
    let fallback = [0u32];
    let data = if data.is_empty() { &fallback[..] } else { data };
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(data),
        usage: wgpu::BufferUsages::INDEX,
    })
}

impl GpuGeometry {
    pub fn new(device: &wgpu::Device, g: &GeometryData) -> Self {
        let color_alpha = g.color.as_ref().is_some_and(|c| c.item_size == 4);
        Self {
            position: vertex_buffer(device, "position", &g.position.array),
            normal: g.normal.as_ref().map(|a| vertex_buffer(device, "normal", &a.array)),
            uv: g.uv.as_ref().map(|a| vertex_buffer(device, "uv", &a.array)),
            color: g.color.as_ref().map(|a| vertex_buffer(device, "color", &a.array)),
            color_alpha,
            index: g.index.as_ref().map(|i| index_buffer(device, "index", i)),
            index_data: g.index.clone().unwrap_or_default(),
            wireframe_index: g.wireframe_index.as_ref().map(|i| index_buffer(device, "wireframe index", i)),
        }
    }
}

/// An instanced mesh's per-instance buffers.
pub(crate) struct GpuInstances {
    pub matrices: wgpu::Buffer,
    pub colors: Option<wgpu::Buffer>,
}

impl GpuInstances {
    pub fn new(device: &wgpu::Device, i: &InstanceData) -> Self {
        Self {
            matrices: vertex_buffer(device, "instance matrices", &i.matrices),
            colors: i.colors.as_ref().map(|c| vertex_buffer(device, "instance colors", c)),
        }
    }
}

/// The layout of a material's map: texture and sampler.
pub(crate) fn texture_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("map"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// A texture, its sampler and its bind group.
pub(crate) struct GpuTexture {
    pub bind_group: wgpu::BindGroup,
}

fn address(w: Wrap) -> wgpu::AddressMode {
    match w {
        Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
        Wrap::Repeat => wgpu::AddressMode::Repeat,
        Wrap::Mirror => wgpu::AddressMode::MirrorRepeat,
    }
}

fn filter(f: Filter) -> wgpu::FilterMode {
    match f {
        Filter::Nearest => wgpu::FilterMode::Nearest,
        Filter::Linear | Filter::LinearMipmapLinear => wgpu::FilterMode::Linear,
    }
}

impl GpuTexture {
    pub fn new(gpu: &Gpu, layout: &wgpu::BindGroupLayout, post: &Post, t: &TextureData) -> Self {
        let (width, height) = (t.width.max(1), t.height.max(1));
        // three.js builds mip levels only for a mipmapped minification filter
        let mipmapped = t.mipmaps && t.min_filter == Filter::LinearMipmapLinear;
        let levels = if mipmapped { 32 - width.max(height).leading_zeros() } else { 1 };
        let format = if t.srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("map"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let row = (width * 4) as usize;
        let mut pixels = t.pixels.clone();
        pixels.resize(row * height as usize, 0);
        if t.flip_y {
            // flipY: the bottom row is uploaded first, so v = 0 is the bottom of the image
            pixels = pixels.chunks_exact(row).rev().flatten().copied().collect();
        }
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        if levels > 1 {
            post.generate_mipmaps(gpu, &texture, format, levels);
        }
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("map"),
            address_mode_u: address(t.wrap_s),
            address_mode_v: address(t.wrap_t),
            mag_filter: filter(t.mag_filter),
            min_filter: filter(t.min_filter),
            mipmap_filter: if mipmapped { wgpu::MipmapFilterMode::Linear } else { wgpu::MipmapFilterMode::Nearest },
            ..wgpu::SamplerDescriptor::default()
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        Self { bind_group }
    }

    /// A 1×1 white texture, bound when a material has no map.
    pub fn white(gpu: &Gpu, layout: &wgpu::BindGroupLayout) -> Self {
        let data = TextureData {
            width: 1,
            height: 1,
            pixels: vec![255; 4],
            min_filter: Filter::Linear,
            ..TextureData::default()
        };
        let texture = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("white"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &data.pixels,
        );
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor::default());
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("white"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        Self { bind_group }
    }
}
