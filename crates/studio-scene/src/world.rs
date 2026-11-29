//! The scene graph: three.js r160's `Object3D` and its kinds (groups, meshes, lines, points,
//! sprites, lights), materials and textures, held by a [`World`] and named by handles.
//!
//! In three.js a scene keeps references to shared objects; here the world owns everything and a
//! scene keeps `Copy` handles ([`Obj`], [`Geo`], [`Mat`], [`Tex`]): `w[form].rotation.y = t`,
//! `w[mat].opacity = k`. Handles are numbered in creation order, like three.js' `id`, which
//! decides the drawing order of equal opaque objects.

use std::ops::{Index, IndexMut};

use crate::geometry::{Attribute, BufferGeometry};
use crate::js::{PI, tan};
use crate::math3d::{Color, Euler, EulerOrder, Matrix4, Quaternion, Sphere, Vector2, Vector3, vec3};

/// An object of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Obj(pub(crate) u32);
/// A geometry of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Geo(pub(crate) u32);
/// A material of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mat(pub(crate) u32);
/// A texture of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tex(pub(crate) u32);

impl Obj {
    /// Position in creation order (`object.id`).
    pub fn index(self) -> usize {
        self.0 as usize
    }
}
impl Geo {
    /// Position in creation order.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}
impl Mat {
    /// Position in creation order (`material.id`).
    pub fn index(self) -> usize {
        self.0 as usize
    }
}
impl Tex {
    /// Position in creation order.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// `THREE.Object3D`: a position, a rotation and a scale, with three.js' rules.
///
/// `rotation` and the quaternion stay in sync as in three.js (writing one updates the other):
/// the quaternion is derived from `rotation` whenever `rotation` was changed since the quaternion
/// was last written.
#[derive(Debug, Clone, PartialEq)]
pub struct Object3D {
    /// `name`.
    pub name: String,
    /// `position`.
    pub position: Vector3,
    /// `rotation` (Euler angles).
    pub rotation: Euler,
    quaternion: Quaternion,
    synced_rotation: Euler,
    /// `scale`.
    pub scale: Vector3,
    /// `up`, used by `lookAt`.
    pub up: Vector3,
    /// `visible`: an invisible object hides its children too.
    pub visible: bool,
    /// `renderOrder`.
    pub render_order: i32,
    /// `frustumCulled`.
    pub frustum_culled: bool,
    /// `matrixAutoUpdate`: when false, `matrix` is used as set.
    pub matrix_auto_update: bool,
    /// `matrix` (local), up to date after [`Object3D::update_matrix`].
    pub matrix: Matrix4,
}

impl Default for Object3D {
    fn default() -> Self {
        Self {
            name: String::new(),
            position: Vector3::ZERO,
            rotation: Euler::default(),
            quaternion: Quaternion::IDENTITY,
            synced_rotation: Euler::default(),
            scale: Vector3::ONE,
            up: vec3(0.0, 1.0, 0.0),
            visible: true,
            render_order: 0,
            frustum_culled: true,
            matrix_auto_update: true,
            matrix: Matrix4::IDENTITY,
        }
    }
}

impl Object3D {
    /// `new Object3D()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `quaternion`.
    pub fn quaternion(&self) -> Quaternion {
        if self.rotation == self.synced_rotation { self.quaternion } else { Quaternion::from_euler(self.rotation) }
    }

    /// `quaternion.copy(q)`: also sets `rotation`, as three.js does.
    pub fn set_quaternion(&mut self, q: Quaternion) {
        self.quaternion = q;
        self.rotation = Euler::from_quaternion(q, self.rotation.order);
        self.synced_rotation = self.rotation;
    }

    /// `rotateOnAxis(axis, angle)` (axis normalised, in object space).
    pub fn rotate_on_axis(&mut self, axis: Vector3, angle: f64) -> &mut Self {
        let q = self.quaternion().multiply(Quaternion::from_axis_angle(axis, angle));
        self.set_quaternion(q);
        self
    }

    /// `rotateX(angle)`.
    pub fn rotate_x(&mut self, angle: f64) -> &mut Self {
        self.rotate_on_axis(vec3(1.0, 0.0, 0.0), angle)
    }

    /// `rotateY(angle)`.
    pub fn rotate_y(&mut self, angle: f64) -> &mut Self {
        self.rotate_on_axis(vec3(0.0, 1.0, 0.0), angle)
    }

    /// `rotateZ(angle)`.
    pub fn rotate_z(&mut self, angle: f64) -> &mut Self {
        self.rotate_on_axis(vec3(0.0, 0.0, 1.0), angle)
    }

    /// `translateOnAxis(axis, distance)`.
    pub fn translate_on_axis(&mut self, axis: Vector3, distance: f64) -> &mut Self {
        self.position += axis.apply_quaternion(self.quaternion()) * distance;
        self
    }

    /// `updateMatrix()`.
    pub fn update_matrix(&mut self) {
        self.matrix = Matrix4::compose(self.position, self.quaternion(), self.scale);
    }

    /// The local matrix three.js would use this frame.
    pub fn local_matrix(&self) -> Matrix4 {
        if self.matrix_auto_update {
            Matrix4::compose(self.position, self.quaternion(), self.scale)
        } else {
            self.matrix
        }
    }

    /// `lookAt(x, y, z)` for an object without a parent (a helper `Object3D`, or the camera).
    pub fn look_at(&mut self, x: f64, y: f64, z: f64) {
        self.look_at_from(vec3(x, y, z), self.position, None, false);
    }

    fn look_at_from(
        &mut self,
        target: Vector3,
        world_position: Vector3,
        parent_world: Option<&Matrix4>,
        eye_first: bool,
    ) {
        let mut m = Matrix4::IDENTITY;
        if eye_first {
            m.look_at(world_position, target, self.up);
        } else {
            m.look_at(target, world_position, self.up);
        }
        let mut q = Quaternion::from_rotation_matrix(&m);
        if let Some(pw) = parent_world {
            let q1 = Quaternion::from_rotation_matrix(&Matrix4::extract_rotation(pw));
            q = q.premultiply(q1.invert());
        }
        self.set_quaternion(q);
    }
}

/// `THREE.FrontSide`, `BackSide`, `DoubleSide`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    /// Front faces only.
    #[default]
    Front,
    /// Back faces only.
    Back,
    /// Both.
    Double,
}

/// `THREE.NormalBlending`, `AdditiveBlending`, `NoBlending`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Blending {
    /// No blending.
    None,
    /// Normal (premultiplied by alpha when drawn).
    #[default]
    Normal,
    /// Additive.
    Additive,
    /// Multiply.
    Multiply,
}

/// The kind of a material: which shader draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaterialKind {
    /// `MeshBasicMaterial`: unlit.
    #[default]
    MeshBasic,
    /// `MeshLambertMaterial`.
    MeshLambert,
    /// `MeshStandardMaterial`.
    MeshStandard,
    /// `LineBasicMaterial`.
    LineBasic,
    /// `PointsMaterial`.
    Points,
    /// `SpriteMaterial`.
    Sprite,
    /// A custom shader registered by the scene library (`ShaderMaterial`).
    Shader(u32),
}

/// A material: the fields of three.js' materials, for every kind (unused ones are ignored).
///
/// Built like a JavaScript literal: `Material { color: 0xffb35c.into(), wireframe: true,
/// transparent: true, ..Material::mesh_basic() }`.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// The shader.
    pub kind: MaterialKind,
    /// `color` (diffuse).
    pub color: Color,
    /// `opacity`.
    pub opacity: f64,
    /// `transparent`: drawn after the opaque objects, sorted back to front.
    pub transparent: bool,
    /// `blending`.
    pub blending: Blending,
    /// `side`.
    pub side: Side,
    /// `depthTest`.
    pub depth_test: bool,
    /// `depthWrite`.
    pub depth_write: bool,
    /// `alphaTest`.
    pub alpha_test: f64,
    /// `map`.
    pub map: Option<Tex>,
    /// `vertexColors`.
    pub vertex_colors: bool,
    /// `fog`.
    pub fog: bool,
    /// `wireframe`.
    pub wireframe: bool,
    /// `toneMapped`.
    pub tone_mapped: bool,
    /// `visible`.
    pub visible: bool,
    /// `size` (points).
    pub size: f64,
    /// `sizeAttenuation` (points, sprites).
    pub size_attenuation: bool,
    /// `rotation` (sprites).
    pub rotation: f64,
    /// `emissive` (Lambert, Standard).
    pub emissive: Color,
    /// `emissiveIntensity`.
    pub emissive_intensity: f64,
    /// `roughness` (Standard).
    pub roughness: f64,
    /// `metalness` (Standard).
    pub metalness: f64,
    /// `flatShading`.
    pub flat_shading: bool,
    /// Uniforms of a custom shader, by name.
    pub uniforms: Vec<(String, Uniform)>,
}

/// A value of a custom shader's uniform.
#[derive(Debug, Clone, PartialEq)]
pub enum Uniform {
    /// `float`.
    Float(f64),
    /// `vec2`.
    Vec2(Vector2),
    /// `vec3`.
    Vec3(Vector3),
    /// `vec3` colour (linear).
    Color(Color),
    /// `sampler2D`.
    Texture(Tex),
}

impl Uniform {
    /// The WGSL type of the uniform (a texture has none: custom shaders read numbers only).
    pub fn wgsl_type(&self) -> &'static str {
        match self {
            Self::Float(_) => "f32",
            Self::Vec2(_) => "vec2f",
            Self::Vec3(_) | Self::Color(_) => "vec3f",
            Self::Texture(_) => "texture",
        }
    }
}

impl From<f64> for Uniform {
    fn from(v: f64) -> Self {
        Self::Float(v)
    }
}

impl From<Vector2> for Uniform {
    fn from(v: Vector2) -> Self {
        Self::Vec2(v)
    }
}

impl From<Vector3> for Uniform {
    fn from(v: Vector3) -> Self {
        Self::Vec3(v)
    }
}

impl From<Color> for Uniform {
    fn from(c: Color) -> Self {
        Self::Color(c)
    }
}

impl Default for Material {
    fn default() -> Self {
        Self {
            kind: MaterialKind::MeshBasic,
            color: Color::rgb(1.0, 1.0, 1.0),
            opacity: 1.0,
            transparent: false,
            blending: Blending::Normal,
            side: Side::Front,
            depth_test: true,
            depth_write: true,
            alpha_test: 0.0,
            map: None,
            vertex_colors: false,
            fog: true,
            wireframe: false,
            tone_mapped: true,
            visible: true,
            size: 1.0,
            size_attenuation: true,
            rotation: 0.0,
            emissive: Color::rgb(0.0, 0.0, 0.0),
            emissive_intensity: 1.0,
            roughness: 1.0,
            metalness: 0.0,
            flat_shading: false,
            uniforms: Vec::new(),
        }
    }
}

impl Material {
    /// `new MeshBasicMaterial()`.
    pub fn mesh_basic() -> Self {
        Self::default()
    }
    /// `new MeshLambertMaterial()`.
    pub fn mesh_lambert() -> Self {
        Self { kind: MaterialKind::MeshLambert, ..Self::default() }
    }
    /// `new MeshStandardMaterial()`.
    pub fn mesh_standard() -> Self {
        Self { kind: MaterialKind::MeshStandard, ..Self::default() }
    }
    /// `new LineBasicMaterial()`.
    pub fn line_basic() -> Self {
        Self { kind: MaterialKind::LineBasic, ..Self::default() }
    }
    /// `new PointsMaterial()`.
    pub fn points() -> Self {
        Self { kind: MaterialKind::Points, ..Self::default() }
    }
    /// `new SpriteMaterial()`: transparent by default.
    pub fn sprite() -> Self {
        Self { kind: MaterialKind::Sprite, transparent: true, ..Self::default() }
    }
    /// `new ShaderMaterial()` for the custom shader `id`.
    pub fn shader(id: u32) -> Self {
        Self { kind: MaterialKind::Shader(id), fog: false, ..Self::default() }
    }
    /// The uniform `name` of a custom shader.
    pub fn uniform_mut(&mut self, name: &str) -> Option<&mut Uniform> {
        self.uniforms.iter_mut().find(|(n, _)| n == name).map(|(_, u)| u)
    }

    /// `material.uniforms[name].value = value` (a name the shader does not declare is ignored, as
    /// three.js ignores it).
    pub fn set_uniform(&mut self, name: &str, value: impl Into<Uniform>) {
        if let Some(u) = self.uniform_mut(name) {
            *u = value.into();
        }
    }
}

/// `THREE.RepeatWrapping`, `ClampToEdgeWrapping`, `MirroredRepeatWrapping`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Wrapping {
    /// Clamp to the edge (default).
    #[default]
    ClampToEdge,
    /// Repeat.
    Repeat,
    /// Mirrored repeat.
    MirroredRepeat,
}

/// Texture filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// `NearestFilter`.
    Nearest,
    /// `LinearFilter`.
    Linear,
    /// `LinearMipmapLinearFilter` (default minification).
    #[default]
    LinearMipmapLinear,
}

/// Colour space of a texture's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorSpace {
    /// `NoColorSpace`: used as stored (three's default for textures).
    #[default]
    None,
    /// `SRGBColorSpace`: decoded to linear when sampled.
    Srgb,
}

/// RGBA pixels, 8 bits per channel, rows from the top.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, not premultiplied.
    pub data: Vec<u8>,
}

/// `THREE.Texture` (`CanvasTexture`, `DataTexture`).
#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    /// The pixels.
    pub image: Image,
    /// `wrapS`.
    pub wrap_s: Wrapping,
    /// `wrapT`.
    pub wrap_t: Wrapping,
    /// `repeat`.
    pub repeat: Vector2,
    /// `offset`.
    pub offset: Vector2,
    /// `magFilter`.
    pub mag_filter: Filter,
    /// `minFilter`.
    pub min_filter: Filter,
    /// `generateMipmaps`.
    pub generate_mipmaps: bool,
    /// `flipY`: uploaded bottom row first (true for canvases and images, false for data).
    pub flip_y: bool,
    /// `colorSpace`.
    pub color_space: ColorSpace,
    /// Bumped by `needsUpdate`.
    pub version: u64,
}

impl Texture {
    /// `new CanvasTexture(canvas)`.
    pub fn canvas(image: Image) -> Self {
        Self {
            image,
            wrap_s: Wrapping::ClampToEdge,
            wrap_t: Wrapping::ClampToEdge,
            repeat: Vector2::new(1.0, 1.0),
            offset: Vector2::new(0.0, 0.0),
            mag_filter: Filter::Linear,
            min_filter: Filter::LinearMipmapLinear,
            generate_mipmaps: true,
            flip_y: true,
            color_space: ColorSpace::None,
            version: 1,
        }
    }

    /// `new DataTexture(data, width, height)`: nearest filtering, no mipmaps, not flipped.
    pub fn data(image: Image) -> Self {
        Self {
            mag_filter: Filter::Nearest,
            min_filter: Filter::Nearest,
            generate_mipmaps: false,
            flip_y: false,
            ..Self::canvas(image)
        }
    }

    /// `needsUpdate = true`.
    pub fn needs_update(&mut self) {
        self.version += 1;
    }
}

/// What an object is, beyond its transform.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// `Group` or a plain `Object3D`.
    Group,
    /// `Mesh`: one material, or one per geometry group.
    Mesh {
        /// Geometry.
        geometry: Geo,
        /// Materials (one, or one per group).
        materials: Vec<Mat>,
    },
    /// `InstancedMesh`.
    InstancedMesh {
        /// Geometry.
        geometry: Geo,
        /// Material.
        material: Mat,
        /// `count`: instances drawn.
        count: usize,
        /// `instanceMatrix`, 16 floats per instance.
        instance_matrix: Attribute,
        /// `instanceColor`, 3 floats per instance, created by the first `setColorAt`.
        instance_color: Option<Attribute>,
        /// `boundingSphere` of all the instances, computed once like three.js.
        bounding_sphere: Option<Sphere>,
    },
    /// `Line` (a strip).
    Line {
        /// Geometry.
        geometry: Geo,
        /// Material.
        material: Mat,
    },
    /// `LineSegments`.
    LineSegments {
        /// Geometry.
        geometry: Geo,
        /// Material.
        material: Mat,
    },
    /// `LineLoop`.
    LineLoop {
        /// Geometry.
        geometry: Geo,
        /// Material.
        material: Mat,
    },
    /// `Points`.
    Points {
        /// Geometry.
        geometry: Geo,
        /// Material.
        material: Mat,
    },
    /// `Sprite`.
    Sprite {
        /// Material.
        material: Mat,
        /// `center`.
        center: Vector2,
    },
    /// `AmbientLight`.
    AmbientLight {
        /// Colour.
        color: Color,
        /// Intensity.
        intensity: f64,
    },
    /// `HemisphereLight`: sky colour from `up` (its position), ground colour from below.
    HemisphereLight {
        /// Sky colour.
        color: Color,
        /// Ground colour.
        ground_color: Color,
        /// Intensity.
        intensity: f64,
    },
    /// `DirectionalLight`, shining from its position towards its target (the origin).
    DirectionalLight {
        /// Colour.
        color: Color,
        /// Intensity.
        intensity: f64,
        /// `target`: an object of the world, or the origin.
        target: Option<Obj>,
    },
    /// `PointLight`.
    PointLight {
        /// Colour.
        color: Color,
        /// Intensity (candela).
        intensity: f64,
        /// `distance` (0: no limit).
        distance: f64,
        /// `decay`.
        decay: f64,
    },
}

impl Kind {
    /// The geometry drawn, if any.
    pub fn geometry(&self) -> Option<Geo> {
        match self {
            Self::Mesh { geometry, .. }
            | Self::InstancedMesh { geometry, .. }
            | Self::Line { geometry, .. }
            | Self::LineSegments { geometry, .. }
            | Self::LineLoop { geometry, .. }
            | Self::Points { geometry, .. } => Some(*geometry),
            _ => None,
        }
    }

    /// The (first) material, if any.
    pub fn material(&self) -> Option<Mat> {
        match self {
            Self::Mesh { materials, .. } => materials.first().copied(),
            Self::InstancedMesh { material, .. }
            | Self::Line { material, .. }
            | Self::LineSegments { material, .. }
            | Self::LineLoop { material, .. }
            | Self::Points { material, .. }
            | Self::Sprite { material, .. } => Some(*material),
            _ => None,
        }
    }
}

/// An object of the world: its transform, its kind and its place in the graph.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Transform and flags.
    pub object: Object3D,
    /// Kind.
    pub kind: Kind,
    parent: Option<Obj>,
    children: Vec<Obj>,
}

impl std::ops::Deref for Node {
    type Target = Object3D;
    fn deref(&self) -> &Object3D {
        &self.object
    }
}

impl std::ops::DerefMut for Node {
    fn deref_mut(&mut self) -> &mut Object3D {
        &mut self.object
    }
}

impl Node {
    /// `parent`.
    pub fn parent(&self) -> Option<Obj> {
        self.parent
    }
    /// `children`.
    pub fn children(&self) -> &[Obj] {
        &self.children
    }
}

/// `THREE.PerspectiveCamera`.
#[derive(Debug, Clone, PartialEq)]
pub struct PerspectiveCamera {
    /// Transform (`position`, `rotation`, `up`…).
    pub object: Object3D,
    /// Vertical field of view, degrees.
    pub fov: f64,
    /// Width / height.
    pub aspect: f64,
    /// Near plane.
    pub near: f64,
    /// Far plane.
    pub far: f64,
    /// `zoom`.
    pub zoom: f64,
}

impl std::ops::Deref for PerspectiveCamera {
    type Target = Object3D;
    fn deref(&self) -> &Object3D {
        &self.object
    }
}

impl std::ops::DerefMut for PerspectiveCamera {
    fn deref_mut(&mut self) -> &mut Object3D {
        &mut self.object
    }
}

impl PerspectiveCamera {
    /// `new PerspectiveCamera(fov, aspect, near, far)`.
    pub fn new(fov: f64, aspect: f64, near: f64, far: f64) -> Self {
        Self { object: Object3D::new(), fov, aspect, near, far, zoom: 1.0 }
    }

    /// `lookAt(x, y, z)`: cameras look down their -z axis.
    pub fn look_at(&mut self, x: f64, y: f64, z: f64) {
        let p = self.object.position;
        self.object.look_at_from(vec3(x, y, z), p, None, true);
    }

    /// `lookAt(v)`.
    pub fn look_at_v(&mut self, v: Vector3) {
        self.look_at(v.x, v.y, v.z);
    }

    /// `projectionMatrix` (`updateProjectionMatrix()`).
    pub fn projection_matrix(&self) -> Matrix4 {
        let near = self.near;
        let top = near * tan(PI / 180.0 * 0.5 * self.fov) / self.zoom;
        let height = 2.0 * top;
        let width = self.aspect * height;
        let left = -0.5 * width;
        Matrix4::make_perspective(left, left + width, top, top - height, near, self.far)
    }

    /// `matrixWorld` (the camera has no parent).
    pub fn matrix_world(&self) -> Matrix4 {
        self.object.local_matrix()
    }

    /// `matrixWorldInverse`: the view matrix.
    pub fn view_matrix(&self) -> Matrix4 {
        self.matrix_world().inverted()
    }
}

/// `UnrealBloomPass` settings a scene may change for its frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bloom {
    /// `strength`.
    pub strength: f64,
    /// `radius`.
    pub radius: f64,
    /// `threshold`.
    pub threshold: f64,
}

/// `THREE.FogExp2`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FogExp2 {
    /// `color`.
    pub color: Color,
    /// `density`.
    pub density: f64,
}

/// The whole 3-D world of a capsule: objects, geometries, materials, textures, camera and the
/// look of the frame.
#[derive(Debug, Clone)]
pub struct World {
    nodes: Vec<Node>,
    geometries: Vec<BufferGeometry>,
    materials: Vec<Material>,
    textures: Vec<Texture>,
    /// The root (`scene`).
    pub scene: Obj,
    /// The camera.
    pub camera: PerspectiveCamera,
    /// Bloom of the frame.
    pub bloom: Bloom,
    /// Fog of the frame.
    pub fog: FogExp2,
    /// Background colour of the frame (`scene.background`).
    pub background: Color,
    /// The runtime's shared dot sprite (`dotTexture()`), once made.
    pub(crate) dot_texture: Option<Tex>,
    /// The custom shaders, by number.
    pub(crate) shaders: Vec<ShaderDef>,
}

/// A custom shader (`THREE.ShaderMaterial`), written in WGSL.
///
/// `fragment` defines `fn fragment(in: ShaderInput) -> vec4f`, where `in.uv` is three.js' `vUv`
/// (also `in.view_position`, `in.view_normal`, `in.front_facing`) and each uniform is a field of
/// `u`: `u.uTime`. The returned colour is linear, as `gl_FragColor` in a `ShaderMaterial` drawn
/// before bloom and tone mapping. The vertex stage is three.js' default one (`projectionMatrix *
/// modelViewMatrix * vec4(position, 1.0)`).
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderDef {
    /// WGSL code.
    pub fragment: String,
    /// The uniforms and their initial values, in declaration order.
    pub uniforms: Vec<(String, Uniform)>,
}

impl ShaderDef {
    /// The shader of `fragment`, without uniforms.
    pub fn new(fragment: &str) -> Self {
        Self { fragment: fragment.to_owned(), uniforms: Vec::new() }
    }

    /// Adds the uniform `name` with its initial value.
    #[must_use]
    pub fn uniform(mut self, name: &str, value: impl Into<Uniform>) -> Self {
        self.uniforms.push((name.to_owned(), value.into()));
        self
    }
}

impl World {
    /// An empty world: a root, a camera at the origin.
    pub fn new(camera: PerspectiveCamera, background: Color, fog: FogExp2, bloom: Bloom) -> Self {
        let mut w = Self {
            nodes: Vec::new(),
            geometries: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            scene: Obj(0),
            camera,
            bloom,
            fog,
            background,
            dot_texture: None,
            shaders: Vec::new(),
        };
        w.scene = w.object(Kind::Group);
        w
    }

    /// `new THREE.ShaderMaterial({ uniforms, fragmentShader })`: a material drawn by `def`, with
    /// its uniforms at their initial values (set them with [`Material::set_uniform`]). The same
    /// code registered twice is one shader.
    pub fn shader_material(&mut self, def: ShaderDef) -> Mat {
        let found = self.shaders.iter().position(|s| s.fragment == def.fragment && same_layout(s, &def));
        let id = found.unwrap_or_else(|| {
            self.shaders.push(def.clone());
            self.shaders.len() - 1
        });
        let id = u32::try_from(id).expect("fewer than 2³² shaders");
        self.material(Material { uniforms: def.uniforms, ..Material::shader(id) })
    }

    /// The custom shaders, by number.
    pub fn shaders(&self) -> &[ShaderDef] {
        &self.shaders
    }

    /// A new object (not attached: see [`World::add`]).
    pub fn object(&mut self, kind: Kind) -> Obj {
        let id = Obj(u32::try_from(self.nodes.len()).expect("fewer than 2³² objects"));
        self.nodes.push(Node { object: Object3D::new(), kind, parent: None, children: Vec::new() });
        id
    }

    /// `new THREE.Group()`.
    pub fn group(&mut self) -> Obj {
        self.object(Kind::Group)
    }

    /// A geometry owned by the world.
    pub fn geometry(&mut self, g: BufferGeometry) -> Geo {
        self.geometries.push(g);
        Geo(u32::try_from(self.geometries.len() - 1).expect("fewer than 2³² geometries"))
    }

    /// A material owned by the world (`new THREE.…Material(…)`).
    pub fn material(&mut self, m: Material) -> Mat {
        self.materials.push(m);
        Mat(u32::try_from(self.materials.len() - 1).expect("fewer than 2³² materials"))
    }

    /// A texture owned by the world.
    pub fn texture(&mut self, t: Texture) -> Tex {
        self.textures.push(t);
        Tex(u32::try_from(self.textures.len() - 1).expect("fewer than 2³² textures"))
    }

    /// `new THREE.Mesh(geometry, material)`.
    pub fn mesh(&mut self, geometry: impl IntoGeo, material: impl IntoMat) -> Obj {
        let geometry = geometry.into_geo(self);
        let material = material.into_mat(self);
        self.object(Kind::Mesh { geometry, materials: vec![material] })
    }

    /// `new THREE.Mesh(geometry, [materials…])`: one material per geometry group.
    pub fn mesh_multi(&mut self, geometry: impl IntoGeo, materials: Vec<Mat>) -> Obj {
        let geometry = geometry.into_geo(self);
        self.object(Kind::Mesh { geometry, materials })
    }

    /// `new THREE.InstancedMesh(geometry, material, count)`: every instance at the identity.
    pub fn instanced_mesh(&mut self, geometry: impl IntoGeo, material: impl IntoMat, count: usize) -> Obj {
        let geometry = geometry.into_geo(self);
        let material = material.into_mat(self);
        let identity = Matrix4::IDENTITY.to_f32();
        let array = (0..count).flat_map(|_| identity).collect();
        self.object(Kind::InstancedMesh {
            geometry,
            material,
            count,
            instance_matrix: Attribute::new(array, 16),
            instance_color: None,
            bounding_sphere: None,
        })
    }

    /// `new THREE.Line(geometry, material)`.
    pub fn line(&mut self, geometry: impl IntoGeo, material: impl IntoMat) -> Obj {
        let (geometry, material) = (geometry.into_geo(self), material.into_mat(self));
        self.object(Kind::Line { geometry, material })
    }

    /// `new THREE.LineSegments(geometry, material)`.
    pub fn line_segments(&mut self, geometry: impl IntoGeo, material: impl IntoMat) -> Obj {
        let (geometry, material) = (geometry.into_geo(self), material.into_mat(self));
        self.object(Kind::LineSegments { geometry, material })
    }

    /// `new THREE.LineLoop(geometry, material)`.
    pub fn line_loop(&mut self, geometry: impl IntoGeo, material: impl IntoMat) -> Obj {
        let (geometry, material) = (geometry.into_geo(self), material.into_mat(self));
        self.object(Kind::LineLoop { geometry, material })
    }

    /// `new THREE.Points(geometry, material)`.
    pub fn points(&mut self, geometry: impl IntoGeo, material: impl IntoMat) -> Obj {
        let (geometry, material) = (geometry.into_geo(self), material.into_mat(self));
        self.object(Kind::Points { geometry, material })
    }

    /// `new THREE.Sprite(material)`.
    pub fn sprite(&mut self, material: impl IntoMat) -> Obj {
        let material = material.into_mat(self);
        self.object(Kind::Sprite { material, center: Vector2::new(0.5, 0.5) })
    }

    /// `new THREE.AmbientLight(color, intensity)`.
    pub fn ambient_light(&mut self, color: impl Into<Color>, intensity: f64) -> Obj {
        self.object(Kind::AmbientLight { color: color.into(), intensity })
    }

    /// `new THREE.HemisphereLight(sky, ground, intensity)`: at (0, 1, 0), like three.js.
    pub fn hemisphere_light(&mut self, color: impl Into<Color>, ground: impl Into<Color>, intensity: f64) -> Obj {
        let o = self.object(Kind::HemisphereLight { color: color.into(), ground_color: ground.into(), intensity });
        self[o].position = vec3(0.0, 1.0, 0.0);
        o
    }

    /// `new THREE.DirectionalLight(color, intensity)`: at (0, 1, 0), aimed at the origin.
    pub fn directional_light(&mut self, color: impl Into<Color>, intensity: f64) -> Obj {
        let o = self.object(Kind::DirectionalLight { color: color.into(), intensity, target: None });
        self[o].position = vec3(0.0, 1.0, 0.0);
        o
    }

    /// `new THREE.PointLight(color, intensity, distance, decay)`.
    pub fn point_light(&mut self, color: impl Into<Color>, intensity: f64, distance: f64, decay: f64) -> Obj {
        self.object(Kind::PointLight { color: color.into(), intensity, distance, decay })
    }

    /// `parent.add(child)`: moves `child` under `parent`.
    ///
    /// # Panics
    /// If `child` is `parent`.
    pub fn add(&mut self, parent: Obj, child: Obj) -> &mut Self {
        assert_ne!(parent, child, "THREE.Object3D.add: un objet ne peut pas être son propre enfant");
        self.remove_from_parent(child);
        self.nodes[child.index()].parent = Some(parent);
        self.nodes[parent.index()].children.push(child);
        self
    }

    /// `parent.add(a, b, …)`.
    pub fn add_all(&mut self, parent: Obj, children: &[Obj]) -> &mut Self {
        for &c in children {
            self.add(parent, c);
        }
        self
    }

    /// `child.removeFromParent()`.
    pub fn remove_from_parent(&mut self, child: Obj) {
        if let Some(p) = self.nodes[child.index()].parent.take() {
            self.nodes[p.index()].children.retain(|&c| c != child);
        }
    }

    /// The node of `o` (transform and kind).
    pub fn node(&self, o: Obj) -> &Node {
        &self.nodes[o.index()]
    }

    /// The node of `o`, to change.
    pub fn node_mut(&mut self, o: Obj) -> &mut Node {
        &mut self.nodes[o.index()]
    }

    /// Every object, in creation order.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// Every geometry.
    pub fn geometries(&self) -> &[BufferGeometry] {
        &self.geometries
    }

    /// Every material.
    pub fn materials(&self) -> &[Material] {
        &self.materials
    }

    /// Every texture.
    pub fn textures(&self) -> &[Texture] {
        &self.textures
    }

    /// The (first) material of `o` (`object.material`).
    ///
    /// # Panics
    /// If `o` has no material.
    pub fn mat(&mut self, o: Obj) -> &mut Material {
        let m = self.nodes[o.index()].kind.material().expect("cet objet n'a pas de matériau");
        &mut self.materials[m.index()]
    }

    /// The geometry of `o` (`object.geometry`).
    ///
    /// # Panics
    /// If `o` has no geometry.
    pub fn geo(&mut self, o: Obj) -> &mut BufferGeometry {
        let g = self.nodes[o.index()].kind.geometry().expect("cet objet n'a pas de géométrie");
        &mut self.geometries[g.index()]
    }

    /// `object.getWorldPosition()` / `matrixWorld`, computed from the parents.
    pub fn matrix_world(&self, o: Obj) -> Matrix4 {
        let node = &self.nodes[o.index()];
        let local = node.object.local_matrix();
        match node.parent {
            None => local,
            Some(p) => Matrix4::mul_matrices(&self.matrix_world(p), &local),
        }
    }

    /// `object.lookAt(x, y, z)`, in world coordinates; lights aim like cameras.
    pub fn look_at(&mut self, o: Obj, x: f64, y: f64, z: f64) {
        let world = self.matrix_world(o);
        let parent_world = self.nodes[o.index()].parent.map(|p| self.matrix_world(p));
        let eye_first = matches!(
            self.nodes[o.index()].kind,
            Kind::AmbientLight { .. }
                | Kind::HemisphereLight { .. }
                | Kind::DirectionalLight { .. }
                | Kind::PointLight { .. }
        );
        let position = Vector3::from_matrix_position(&world);
        self.nodes[o.index()].object.look_at_from(vec3(x, y, z), position, parent_world.as_ref(), eye_first);
    }

    /// `mesh.setMatrixAt(i, m)`.
    ///
    /// # Panics
    /// If `o` is not an instanced mesh.
    pub fn set_matrix_at(&mut self, o: Obj, i: usize, m: &Matrix4) {
        let Kind::InstancedMesh { instance_matrix, .. } = &mut self.nodes[o.index()].kind else {
            panic!("setMatrixAt sur un objet qui n'est pas un InstancedMesh");
        };
        instance_matrix.array[i * 16..i * 16 + 16].copy_from_slice(&m.to_f32());
    }

    /// `mesh.setColorAt(i, color)` (creates `instanceColor`, black, at the first call).
    ///
    /// # Panics
    /// If `o` is not an instanced mesh.
    pub fn set_color_at(&mut self, o: Obj, i: usize, c: Color) {
        let Kind::InstancedMesh { instance_color, instance_matrix, .. } = &mut self.nodes[o.index()].kind else {
            panic!("setColorAt sur un objet qui n'est pas un InstancedMesh");
        };
        let colors = instance_color.get_or_insert_with(|| Attribute::new(vec![0.0; instance_matrix.count() * 3], 3));
        colors.array[i * 3..i * 3 + 3].copy_from_slice(&c.to_f32());
    }

    /// `mesh.instanceMatrix.needsUpdate = true` (and `instanceColor`).
    pub fn instances_need_update(&mut self, o: Obj) {
        if let Kind::InstancedMesh { instance_matrix, instance_color, .. } = &mut self.nodes[o.index()].kind {
            instance_matrix.needs_update();
            if let Some(c) = instance_color {
                c.needs_update();
            }
        }
    }

    /// `mesh.count = n` for an instanced mesh.
    pub fn set_instance_count(&mut self, o: Obj, n: usize) {
        if let Kind::InstancedMesh { count, .. } = &mut self.nodes[o.index()].kind {
            *count = n;
        }
    }

    /// Restores the default rotation order for objects whose order the scene changed.
    pub fn set_rotation_order(&mut self, o: Obj, order: EulerOrder) {
        self.nodes[o.index()].object.rotation.order = order;
    }
}

impl Index<Obj> for World {
    type Output = Node;
    fn index(&self, o: Obj) -> &Node {
        &self.nodes[o.index()]
    }
}
impl IndexMut<Obj> for World {
    fn index_mut(&mut self, o: Obj) -> &mut Node {
        &mut self.nodes[o.index()]
    }
}
impl Index<Geo> for World {
    type Output = BufferGeometry;
    fn index(&self, g: Geo) -> &BufferGeometry {
        &self.geometries[g.index()]
    }
}
impl IndexMut<Geo> for World {
    fn index_mut(&mut self, g: Geo) -> &mut BufferGeometry {
        &mut self.geometries[g.index()]
    }
}
impl Index<Mat> for World {
    type Output = Material;
    fn index(&self, m: Mat) -> &Material {
        &self.materials[m.index()]
    }
}
impl IndexMut<Mat> for World {
    fn index_mut(&mut self, m: Mat) -> &mut Material {
        &mut self.materials[m.index()]
    }
}
impl Index<Tex> for World {
    type Output = Texture;
    fn index(&self, t: Tex) -> &Texture {
        &self.textures[t.index()]
    }
}
impl IndexMut<Tex> for World {
    fn index_mut(&mut self, t: Tex) -> &mut Texture {
        &mut self.textures[t.index()]
    }
}

/// A geometry given to a constructor: a new one, or one the world already has (shared).
pub trait IntoGeo {
    /// The handle.
    fn into_geo(self, w: &mut World) -> Geo;
}
impl IntoGeo for Geo {
    fn into_geo(self, _: &mut World) -> Geo {
        self
    }
}
impl IntoGeo for BufferGeometry {
    fn into_geo(self, w: &mut World) -> Geo {
        w.geometry(self)
    }
}

/// A material given to a constructor: a new one, or one the world already has (shared).
pub trait IntoMat {
    /// The handle.
    fn into_mat(self, w: &mut World) -> Mat;
}
impl IntoMat for Mat {
    fn into_mat(self, _: &mut World) -> Mat {
        self
    }
}
impl IntoMat for Material {
    fn into_mat(self, w: &mut World) -> Mat {
        w.material(self)
    }
}

/// Same uniform names and kinds.
fn same_layout(a: &ShaderDef, b: &ShaderDef) -> bool {
    a.uniforms.len() == b.uniforms.len()
        && a.uniforms.iter().zip(&b.uniforms).all(|(x, y)| x.0 == y.0 && x.1.wgsl_type() == y.1.wgsl_type())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        World::new(
            PerspectiveCamera::new(45.0, 16.0 / 9.0, 0.05, 500.0),
            Color::hex(0),
            FogExp2 { color: Color::hex(0), density: 0.02 },
            Bloom { strength: 1.0, radius: 0.6, threshold: 0.55 },
        )
    }

    #[test]
    fn rotation_and_quaternion_stay_in_sync() {
        let mut o = Object3D::new();
        o.rotation.y = 0.5;
        assert_eq!(o.quaternion(), Quaternion::from_euler(Euler::new(0.0, 0.5, 0.0)));
        o.look_at(1.0, 2.0, 3.0);
        let q = o.quaternion();
        assert!((o.rotation.x - Euler::from_quaternion(q, EulerOrder::Xyz).x).abs() < 1e-15);
        o.rotation.x += 0.1;
        assert_ne!(o.quaternion(), q);
    }

    #[test]
    fn world_matrices_follow_the_parents() {
        let mut w = world();
        let g = w.group();
        let scene = w.scene;
        w.add(scene, g);
        w[g].position.set(1.0, 0.0, 0.0);
        w[g].scale.set_scalar(2.0);
        let m = w.mesh(BufferGeometry::default(), Material::mesh_basic());
        w.add(g, m);
        w[m].position.set(0.0, 1.0, 0.0);
        let p = Vector3::from_matrix_position(&w.matrix_world(m));
        assert_eq!(p, vec3(1.0, 2.0, 0.0));
        w.mat(m).opacity = 0.5;
        assert_eq!(w.materials()[0].opacity, 0.5);
    }

    #[test]
    fn instances_start_at_the_identity_and_colours_black() {
        let mut w = world();
        let m = w.instanced_mesh(BufferGeometry::default(), Material::mesh_basic(), 3);
        w.set_color_at(m, 1, Color::rgb(1.0, 0.5, 0.25));
        let Kind::InstancedMesh { instance_matrix, instance_color, .. } = &w[m].kind else { unreachable!() };
        assert_eq!(&instance_matrix.array[16..32], &Matrix4::IDENTITY.to_f32());
        assert_eq!(instance_color.as_ref().unwrap().array, vec![0.0, 0.0, 0.0, 1.0, 0.5, 0.25, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn shader_materials_share_their_shader_and_keep_their_uniforms() {
        let mut w = world();
        let def = ShaderDef::new("fn fragment(in: ShaderInput) -> vec4f { return vec4f(u.k); }").uniform("k", 0.5);
        let a = w.shader_material(def.clone());
        let b = w.shader_material(def.clone());
        let c = w.shader_material(def.uniform("tint", Color::hex(0xff0000)));
        assert_eq!(w.shaders().len(), 2, "same code and layout: one shader");
        assert_eq!(
            (w[a].kind, w[b].kind, w[c].kind),
            (MaterialKind::Shader(0), MaterialKind::Shader(0), MaterialKind::Shader(1))
        );
        assert_eq!(w.shaders()[1].uniforms[1].1.wgsl_type(), "vec3f");
        w[a].set_uniform("k", 2.0);
        w[a].set_uniform("missing", 1.0);
        assert_eq!(w[a].uniforms, vec![("k".to_owned(), Uniform::Float(2.0))]);
        assert_eq!(w[b].uniforms, vec![("k".to_owned(), Uniform::Float(0.5))], "each material its own values");
    }
}
