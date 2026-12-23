//! The boundary between the studio and a project's scene library (a `cdylib`).
//!
//! The Rust ABI is not stable between compiler versions, so the two sides only share:
//!
//! - three C entry points ([`ffi`]), checked by [`ABI_VERSION`];
//! - a small binary format ([`codec`]) for what crosses them: the capsule's configuration on the
//!   way in, and on the way out a [`Frame`] per image — the render list, plus the geometries,
//!   textures and instance buffers that changed since the previous image.
//!
//! Everything else (the scene graph, three.js' algorithms) is compiled into the library.

pub mod canvas;
pub mod codec;
pub mod color_names;
pub mod ffi;

pub use codec::{Decode, Encode, Reader};

/// Version of the boundary. A library built for another version is refused (`chronophone build`).
pub const ABI_VERSION: u32 = 3;

/// A segment of the timeline, as the scenes see it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Segment {
    /// Id (a scene of the same id draws it).
    pub id: String,
    /// Mood of the music.
    pub mood: String,
    /// Label.
    pub label: String,
    /// Headline (HTML).
    pub key: String,
    /// What the voice says.
    pub text: String,
    /// Voice duration (s).
    pub dur: f64,
    /// Start (s).
    pub t0: f64,
    /// Voice start (s), if any.
    pub voice: Option<f64>,
    /// End (s).
    pub t1: f64,
}

/// What a segment shows besides (or instead of) a scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VisualKind {
    /// Nothing: the scene, or the fallback camera drift.
    #[default]
    None,
    /// A ready-made shot that covers the frame (an image, a video).
    Opaque,
    /// A ready-made shot drawn over the 3-D (a title, a chart…): the backdrop shows through.
    Overlay,
}

/// The capsule's look (`look` of the boot configuration).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    /// Background colour (sRGB hex).
    pub background: u32,
    /// Accent colour (sRGB hex).
    pub accent: u32,
    /// Fog density.
    pub fog_density: f64,
    /// Bloom strength.
    pub bloom: f64,
    /// Tone mapping exposure.
    pub exposure: f64,
}

/// What the studio gives a library to build a capsule.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    /// Segments, sorted and contiguous.
    pub segments: Vec<Segment>,
    /// Duration of the capsule (s).
    pub duration: f64,
    /// CSS layout width (px).
    pub width: u32,
    /// CSS layout height (px).
    pub height: u32,
    /// Ready-made shot of each segment (same order as `segments`).
    pub visuals: Vec<VisualKind>,
    /// The look.
    pub look: Look,
    /// The scenes' global time starts over with each segment (`timing.clock`).
    pub segment_clock: bool,
}

/// What a library tells the studio about its capsule once built.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CapsuleInfo {
    /// Version of the SDK the library was built with.
    pub sdk_version: String,
    /// Scene ids, in definition order.
    pub scenes: Vec<String>,
    /// Font faces the scenes asked for.
    pub fonts: Vec<String>,
    /// Scene replayed under the credits, if any.
    pub credits_scene: Option<String>,
    /// Warnings (segments without a scene…).
    pub warnings: Vec<String>,
    /// The custom shaders (`ShaderMaterial`), numbered as `Shading::Custom` numbers them.
    pub shaders: Vec<ShaderSource>,
}

/// A custom shader: its WGSL fragment code and its uniforms.
///
/// The code defines `fn fragment(in: ShaderInput) -> vec4f`; `ShaderInput` has `uv`,
/// `view_position` and `view_normal` (three.js' `vUv`, `vViewPosition`, `vNormal`) and
/// `front_facing`; the uniforms are the fields of `u` (`u.uTime`). The colour it returns is
/// linear, before bloom and tone mapping, as `gl_FragColor` in a three.js `ShaderMaterial`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShaderSource {
    /// WGSL code.
    pub fragment: String,
    /// Uniforms in declaration order: name and WGSL type (`f32`, `vec2f`, `vec3f`, `vec4f`).
    pub uniforms: Vec<(String, String)>,
}

/// How a draw's vertices are assembled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Primitive {
    /// Triangles (`Mesh`).
    #[default]
    Triangles,
    /// Separate segments (`LineSegments`, wireframes).
    Lines,
    /// A strip (`Line`).
    LineStrip,
    /// A closed strip (`LineLoop`).
    LineLoop,
    /// Points (`Points`).
    Points,
    /// A camera-facing quad (`Sprite`).
    Sprite,
}

/// The shader of a material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Shading {
    /// `MeshBasicMaterial`.
    #[default]
    Basic,
    /// `MeshLambertMaterial`.
    Lambert,
    /// `MeshStandardMaterial`.
    Standard,
    /// `LineBasicMaterial`.
    Line,
    /// `PointsMaterial`.
    Points,
    /// `SpriteMaterial`.
    Sprite,
    /// A custom WGSL shader of the library, by number.
    Custom(u32),
}

/// `blending`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Blending {
    /// None.
    None,
    /// Normal.
    #[default]
    Normal,
    /// Additive.
    Additive,
    /// Multiply.
    Multiply,
}

/// `side`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Side {
    /// Front.
    #[default]
    Front,
    /// Back.
    Back,
    /// Double.
    Double,
}

/// A custom shader's uniform value.
#[derive(Debug, Clone, PartialEq)]
pub enum UniformValue {
    /// `f32`.
    Float(f32),
    /// `vec2<f32>`.
    Vec2([f32; 2]),
    /// `vec3<f32>`.
    Vec3([f32; 3]),
    /// A texture, by id.
    Texture(u32),
}

/// A material's parameters, as the shaders use them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MaterialData {
    /// Shader.
    pub shading: Shading,
    /// Diffuse colour (linear).
    pub color: [f32; 3],
    /// Opacity.
    pub opacity: f32,
    /// In the transparent list.
    pub transparent: bool,
    /// Blending.
    pub blending: Blending,
    /// Side.
    pub side: Side,
    /// Depth test.
    pub depth_test: bool,
    /// Depth write.
    pub depth_write: bool,
    /// Alpha test.
    pub alpha_test: f32,
    /// Map (texture id).
    pub map: Option<u32>,
    /// `uvTransform` of the map (3×3, column-major).
    pub map_transform: [f32; 9],
    /// Vertex colours.
    pub vertex_colors: bool,
    /// Fogged.
    pub fog: bool,
    /// Wireframe.
    pub wireframe: bool,
    /// Tone mapped (ignored when rendering to the HDR target, as in three.js).
    pub tone_mapped: bool,
    /// Point size.
    pub size: f32,
    /// Size attenuation.
    pub size_attenuation: bool,
    /// Sprite rotation.
    pub rotation: f32,
    /// Emissive × intensity (linear).
    pub emissive: [f32; 3],
    /// Roughness.
    pub roughness: f32,
    /// Metalness.
    pub metalness: f32,
    /// Flat shading.
    pub flat_shading: bool,
    /// Custom uniforms, by name.
    pub uniforms: Vec<(String, UniformValue)>,
}

/// A vertex attribute.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AttributeData {
    /// Floats per vertex.
    pub item_size: u32,
    /// Values.
    pub array: Vec<f32>,
}

/// A geometry's buffers (sent when it changes).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GeometryData {
    /// Positions (3 per vertex).
    pub position: AttributeData,
    /// Normals.
    pub normal: Option<AttributeData>,
    /// Texture coordinates.
    pub uv: Option<AttributeData>,
    /// Vertex colours (3 or 4 per vertex).
    pub color: Option<AttributeData>,
    /// Triangle (or segment) indices.
    pub index: Option<Vec<u32>>,
    /// Segment indices for wireframes (3 edges per triangle), when a wireframe material uses it.
    pub wireframe_index: Option<Vec<u32>>,
}

/// Texture wrapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Wrap {
    /// Clamp.
    #[default]
    Clamp,
    /// Repeat.
    Repeat,
    /// Mirror.
    Mirror,
}

/// Texture filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// Nearest.
    Nearest,
    /// Linear.
    #[default]
    Linear,
    /// Linear between mip levels.
    LinearMipmapLinear,
}

/// A texture's pixels and sampling (sent when it changes).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextureData {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// RGBA8, rows from the top, not premultiplied.
    pub pixels: Vec<u8>,
    /// Upload bottom row first (`flipY`).
    pub flip_y: bool,
    /// The pixels are sRGB-encoded colours (decoded when sampled).
    pub srgb: bool,
    /// Wrap along u.
    pub wrap_s: Wrap,
    /// Wrap along v.
    pub wrap_t: Wrap,
    /// Magnification filter.
    pub mag_filter: Filter,
    /// Minification filter.
    pub min_filter: Filter,
    /// Build mip levels.
    pub mipmaps: bool,
}

/// An instanced mesh's per-instance data (sent when it changes).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InstanceData {
    /// 16 floats per instance (column-major matrices).
    pub matrices: Vec<f32>,
    /// 3 floats per instance, if `setColorAt` was used.
    pub colors: Option<Vec<f32>>,
}

/// A light, in view space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Light {
    /// `HemisphereLight`.
    Hemisphere {
        /// Direction towards the sky, view space.
        direction: [f32; 3],
        /// Sky colour × intensity.
        sky: [f32; 3],
        /// Ground colour × intensity.
        ground: [f32; 3],
    },
    /// `DirectionalLight`.
    Directional {
        /// Direction towards the light, view space.
        direction: [f32; 3],
        /// Colour × intensity.
        color: [f32; 3],
    },
    /// `PointLight`.
    Point {
        /// Position, view space.
        position: [f32; 3],
        /// Colour × intensity.
        color: [f32; 3],
        /// Cut-off distance (0: none).
        distance: f32,
        /// Decay exponent.
        decay: f32,
    },
}

/// One draw call, in drawing order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Draw {
    /// Object (its instance data, if instanced, is keyed by it).
    pub object: u32,
    /// Primitive.
    pub primitive: Primitive,
    /// Geometry id (unused by sprites).
    pub geometry: u32,
    /// Material id.
    pub material: u32,
    /// `modelViewMatrix`.
    pub model_view: [f32; 16],
    /// `normalMatrix` (3×3, column-major).
    pub normal_matrix: [f32; 9],
    /// `modelMatrix` (world).
    pub model: [f32; 16],
    /// First index (or vertex).
    pub start: u32,
    /// Number of indices (or vertices).
    pub count: u32,
    /// Instances drawn (0: not instanced).
    pub instances: u32,
    /// The draw reads its indices (or the wireframe's).
    pub indexed: bool,
    /// Sprite centre.
    pub center: [f32; 2],
}

/// Everything the renderer needs for one image.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Frame {
    /// `projectionMatrix`.
    pub projection: [f32; 16],
    /// `viewMatrix` (`camera.matrixWorldInverse`).
    pub view: [f32; 16],
    /// Camera position (world).
    pub camera_position: [f32; 3],
    /// Background colour (linear).
    pub background: [f32; 3],
    /// Fog colour (linear).
    pub fog_color: [f32; 3],
    /// Fog density (`FogExp2`).
    pub fog_density: f32,
    /// Bloom strength.
    pub bloom_strength: f32,
    /// Bloom radius.
    pub bloom_radius: f32,
    /// Bloom threshold.
    pub bloom_threshold: f32,
    /// Sum of the ambient lights (linear).
    pub ambient: [f32; 3],
    /// Other lights.
    pub lights: Vec<Light>,
    /// Every material (indexed by id).
    pub materials: Vec<MaterialData>,
    /// Geometries that changed, by id.
    pub geometries: Vec<(u32, GeometryData)>,
    /// Textures that changed, by id.
    pub textures: Vec<(u32, TextureData)>,
    /// Instance data that changed, by object.
    pub instances: Vec<(u32, InstanceData)>,
    /// Draws, opaque then transparent, in three.js' order.
    pub draws: Vec<Draw>,
}

macro_rules! codec_struct {
    ($t:ty { $($f:ident),* $(,)? }) => {
        impl Encode for $t {
            fn encode(&self, out: &mut Vec<u8>) {
                $(self.$f.encode(out);)*
            }
        }
        impl Decode for $t {
            fn decode(r: &mut Reader<'_>) -> Result<Self, codec::Error> {
                Ok(Self { $($f: Decode::decode(r)?),* })
            }
        }
    };
}

macro_rules! codec_unit_enum {
    ($t:ident { $($v:ident = $n:literal),* $(,)? }) => {
        impl Encode for $t {
            fn encode(&self, out: &mut Vec<u8>) {
                let n: u8 = match self { $(Self::$v => $n),* };
                n.encode(out);
            }
        }
        impl Decode for $t {
            fn decode(r: &mut Reader<'_>) -> Result<Self, codec::Error> {
                match u8::decode(r)? {
                    $($n => Ok(Self::$v),)*
                    n => Err(codec::Error::BadTag(stringify!($t), n)),
                }
            }
        }
    };
}

codec_struct!(Segment { id, mood, label, key, text, dur, t0, voice, t1 });
codec_unit_enum!(VisualKind { None = 0, Opaque = 1, Overlay = 2 });
codec_struct!(Look { background, accent, fog_density, bloom, exposure });
codec_struct!(Config { segments, duration, width, height, visuals, look, segment_clock });
codec_struct!(ShaderSource { fragment, uniforms });
codec_struct!(CapsuleInfo { sdk_version, scenes, fonts, credits_scene, warnings, shaders });
codec_unit_enum!(Primitive { Triangles = 0, Lines = 1, LineStrip = 2, LineLoop = 3, Points = 4, Sprite = 5 });
codec_unit_enum!(Blending { None = 0, Normal = 1, Additive = 2, Multiply = 3 });
codec_unit_enum!(Side { Front = 0, Back = 1, Double = 2 });
codec_unit_enum!(Wrap { Clamp = 0, Repeat = 1, Mirror = 2 });
codec_unit_enum!(Filter { Nearest = 0, Linear = 1, LinearMipmapLinear = 2 });
codec_struct!(MaterialData {
    shading,
    color,
    opacity,
    transparent,
    blending,
    side,
    depth_test,
    depth_write,
    alpha_test,
    map,
    map_transform,
    vertex_colors,
    fog,
    wireframe,
    tone_mapped,
    size,
    size_attenuation,
    rotation,
    emissive,
    roughness,
    metalness,
    flat_shading,
    uniforms,
});
codec_struct!(AttributeData { item_size, array });
codec_struct!(GeometryData { position, normal, uv, color, index, wireframe_index });
codec_struct!(TextureData { width, height, pixels, flip_y, srgb, wrap_s, wrap_t, mag_filter, min_filter, mipmaps });
codec_struct!(InstanceData { matrices, colors });
codec_struct!(Draw {
    object,
    primitive,
    geometry,
    material,
    model_view,
    normal_matrix,
    model,
    start,
    count,
    instances,
    indexed,
    center
});
codec_struct!(Frame {
    projection,
    view,
    camera_position,
    background,
    fog_color,
    fog_density,
    bloom_strength,
    bloom_radius,
    bloom_threshold,
    ambient,
    lights,
    materials,
    geometries,
    textures,
    instances,
    draws,
});

impl Encode for Shading {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Basic => 0u8.encode(out),
            Self::Lambert => 1u8.encode(out),
            Self::Standard => 2u8.encode(out),
            Self::Line => 3u8.encode(out),
            Self::Points => 4u8.encode(out),
            Self::Sprite => 5u8.encode(out),
            Self::Custom(n) => {
                6u8.encode(out);
                n.encode(out);
            }
        }
    }
}
impl Decode for Shading {
    fn decode(r: &mut Reader<'_>) -> Result<Self, codec::Error> {
        Ok(match u8::decode(r)? {
            0 => Self::Basic,
            1 => Self::Lambert,
            2 => Self::Standard,
            3 => Self::Line,
            4 => Self::Points,
            5 => Self::Sprite,
            6 => Self::Custom(u32::decode(r)?),
            n => return Err(codec::Error::BadTag("Shading", n)),
        })
    }
}

impl Encode for UniformValue {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Float(v) => {
                0u8.encode(out);
                v.encode(out);
            }
            Self::Vec2(v) => {
                1u8.encode(out);
                v.encode(out);
            }
            Self::Vec3(v) => {
                2u8.encode(out);
                v.encode(out);
            }
            Self::Texture(v) => {
                3u8.encode(out);
                v.encode(out);
            }
        }
    }
}
impl Decode for UniformValue {
    fn decode(r: &mut Reader<'_>) -> Result<Self, codec::Error> {
        Ok(match u8::decode(r)? {
            0 => Self::Float(Decode::decode(r)?),
            1 => Self::Vec2(Decode::decode(r)?),
            2 => Self::Vec3(Decode::decode(r)?),
            3 => Self::Texture(Decode::decode(r)?),
            n => return Err(codec::Error::BadTag("UniformValue", n)),
        })
    }
}

impl Encode for Light {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Hemisphere { direction, sky, ground } => {
                0u8.encode(out);
                direction.encode(out);
                sky.encode(out);
                ground.encode(out);
            }
            Self::Directional { direction, color } => {
                1u8.encode(out);
                direction.encode(out);
                color.encode(out);
            }
            Self::Point { position, color, distance, decay } => {
                2u8.encode(out);
                position.encode(out);
                color.encode(out);
                distance.encode(out);
                decay.encode(out);
            }
        }
    }
}
impl Decode for Light {
    fn decode(r: &mut Reader<'_>) -> Result<Self, codec::Error> {
        Ok(match u8::decode(r)? {
            0 => {
                Self::Hemisphere { direction: Decode::decode(r)?, sky: Decode::decode(r)?, ground: Decode::decode(r)? }
            }
            1 => Self::Directional { direction: Decode::decode(r)?, color: Decode::decode(r)? },
            2 => Self::Point {
                position: Decode::decode(r)?,
                color: Decode::decode(r)?,
                distance: Decode::decode(r)?,
                decay: Decode::decode(r)?,
            },
            n => return Err(codec::Error::BadTag("Light", n)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let frame = Frame {
            projection: [1.5; 16],
            lights: vec![Light::Directional { direction: [0.0, 1.0, 0.0], color: [1.0, 0.5, 0.25] }],
            materials: vec![MaterialData {
                shading: Shading::Custom(3),
                uniforms: vec![("uTime".into(), UniformValue::Float(2.0))],
                map: Some(4),
                ..MaterialData::default()
            }],
            geometries: vec![(
                7,
                GeometryData {
                    position: AttributeData { item_size: 3, array: vec![1.0, 2.0, 3.0] },
                    index: Some(vec![0, 0, 0]),
                    ..GeometryData::default()
                },
            )],
            draws: vec![Draw { object: 9, primitive: Primitive::LineLoop, count: 3, ..Draw::default() }],
            ..Frame::default()
        };
        let bytes = frame.to_bytes();
        assert_eq!(Frame::from_bytes(&bytes).unwrap(), frame);
        let config = Config {
            segments: vec![Segment { id: "intro".into(), voice: Some(1.5), ..Segment::default() }],
            visuals: vec![VisualKind::Overlay],
            segment_clock: true,
            ..Config::default()
        };
        assert_eq!(Config::from_bytes(&config.to_bytes()).unwrap(), config);
    }
}
