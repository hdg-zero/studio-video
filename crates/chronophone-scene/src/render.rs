//! From the world to a render list: what three.js r160's `WebGLRenderer.render` does before it
//! talks to the GPU — world matrices, frustum culling, render lists sorted like
//! `painterSortStable` and `reversePainterSortStable`, lights in view space, draw ranges — and
//! the geometries, textures and instances to upload, sent only when they change.

use std::collections::{HashMap, HashSet};

use chronophone_scene_abi as abi;

use crate::geometry::BufferGeometry;
use crate::math3d::{Color, Matrix4, Sphere, Vector3};
use crate::world::{
    Blending, ColorSpace, Filter, Geo, Kind, Mat, MaterialKind, Obj, Side, Tex, Uniform, World, Wrapping,
};

/// The six planes of the camera's frustum (`Frustum.setFromProjectionMatrix`).
struct Frustum {
    planes: [(Vector3, f64); 6],
}

impl Frustum {
    fn new(m: &Matrix4) -> Self {
        let me = &m.elements;
        let plane = |x: f64, y: f64, z: f64, w: f64| {
            let n = Vector3::new(x, y, z);
            let inverse = 1.0 / n.length();
            (n * inverse, w * inverse)
        };
        Self {
            planes: [
                plane(me[3] - me[0], me[7] - me[4], me[11] - me[8], me[15] - me[12]),
                plane(me[3] + me[0], me[7] + me[4], me[11] + me[8], me[15] + me[12]),
                plane(me[3] + me[1], me[7] + me[5], me[11] + me[9], me[15] + me[13]),
                plane(me[3] - me[1], me[7] - me[5], me[11] - me[9], me[15] - me[13]),
                plane(me[3] - me[2], me[7] - me[6], me[11] - me[10], me[15] - me[14]),
                plane(me[3] + me[2], me[7] + me[6], me[11] + me[10], me[15] + me[14]),
            ],
        }
    }

    fn intersects_sphere(&self, s: Sphere) -> bool {
        let neg_radius = -s.radius;
        self.planes.iter().all(|(n, c)| n.dot(s.center) + c >= neg_radius)
    }
}

struct Item {
    group_order: i32,
    render_order: i32,
    material_id: usize,
    z: f64,
    id: usize,
    transparent: bool,
    draw: abi::Draw,
}

/// Turns the world into [`abi::Frame`]s, remembering what the renderer already has.
#[derive(Debug, Default)]
pub struct Renderer {
    sent_geometries: HashMap<Geo, (u64, bool)>,
    sent_textures: HashMap<Tex, u64>,
    sent_instances: HashMap<Obj, (u64, u64)>,
    wireframes: HashSet<Geo>,
}

fn f32x3(v: Vector3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

fn colour(c: Color) -> [f32; 3] {
    c.to_f32()
}

/// `Matrix3.getNormalMatrix(m)` (inverse transpose of the upper 3×3).
fn normal_matrix(m: &Matrix4) -> [f32; 9] {
    let me = &m.elements;
    let te = [me[0], me[1], me[2], me[4], me[5], me[6], me[8], me[9], me[10]];
    let (n11, n21, n31) = (te[0], te[1], te[2]);
    let (n12, n22, n32) = (te[3], te[4], te[5]);
    let (n13, n23, n33) = (te[6], te[7], te[8]);
    let t11 = n33 * n22 - n32 * n23;
    let t12 = n32 * n13 - n33 * n12;
    let t13 = n23 * n12 - n22 * n13;
    let det = n11 * t11 + n21 * t12 + n31 * t13;
    let mut o = [0.0f64; 9];
    if det != 0.0 {
        let d = 1.0 / det;
        o = [
            t11 * d,
            (n31 * n23 - n33 * n21) * d,
            (n32 * n21 - n31 * n22) * d,
            t12 * d,
            (n33 * n11 - n31 * n13) * d,
            (n31 * n12 - n32 * n11) * d,
            t13 * d,
            (n21 * n13 - n23 * n11) * d,
            (n22 * n11 - n21 * n12) * d,
        ];
    }
    o.swap(1, 3);
    o.swap(2, 6);
    o.swap(5, 7);
    o.map(|v| v as f32)
}

fn wireframe_index(g: &BufferGeometry) -> Vec<u32> {
    let mut out = Vec::new();
    if let Some(index) = &g.index {
        for t in index.as_chunks::<3>().0 {
            out.extend([t[0], t[1], t[1], t[2], t[2], t[0]]);
        }
    } else {
        let n = g.position.count() as i64;
        let mut i = 0;
        while i < n - 1 {
            let (a, b, c) = (i as u32, i as u32 + 1, i as u32 + 2);
            out.extend([a, b, b, c, c, a]);
            i += 3;
        }
    }
    out
}

fn attribute(a: &crate::geometry::Attribute) -> abi::AttributeData {
    abi::AttributeData { item_size: a.item_size as u32, array: a.array.clone() }
}

fn material_data(w: &World, m: Mat) -> abi::MaterialData {
    let mat = &w[m];
    let map_transform = mat.map.map_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], |t| {
        let t = &w[t];
        // setUvTransform(offset, repeat, rotation 0, centre 0), column-major
        let (sx, sy, tx, ty) = (t.repeat.x, t.repeat.y, t.offset.x, t.offset.y);
        [sx as f32, 0.0, 0.0, 0.0, sy as f32, 0.0, tx as f32, ty as f32, 1.0]
    });
    abi::MaterialData {
        shading: match mat.kind {
            MaterialKind::MeshBasic => abi::Shading::Basic,
            MaterialKind::MeshLambert => abi::Shading::Lambert,
            MaterialKind::MeshStandard => abi::Shading::Standard,
            MaterialKind::LineBasic => abi::Shading::Line,
            MaterialKind::Points => abi::Shading::Points,
            MaterialKind::Sprite => abi::Shading::Sprite,
            MaterialKind::Shader(n) => abi::Shading::Custom(n),
        },
        color: colour(mat.color),
        opacity: mat.opacity as f32,
        transparent: mat.transparent,
        blending: match mat.blending {
            Blending::None => abi::Blending::None,
            Blending::Normal => abi::Blending::Normal,
            Blending::Additive => abi::Blending::Additive,
            Blending::Multiply => abi::Blending::Multiply,
        },
        side: match mat.side {
            Side::Front => abi::Side::Front,
            Side::Back => abi::Side::Back,
            Side::Double => abi::Side::Double,
        },
        depth_test: mat.depth_test,
        depth_write: mat.depth_write,
        alpha_test: mat.alpha_test as f32,
        map: mat.map.map(|t| t.0),
        map_transform,
        vertex_colors: mat.vertex_colors,
        fog: mat.fog,
        wireframe: mat.wireframe,
        tone_mapped: mat.tone_mapped,
        size: mat.size as f32,
        size_attenuation: mat.size_attenuation,
        rotation: mat.rotation as f32,
        emissive: colour(mat.emissive.scaled(mat.emissive_intensity)),
        roughness: mat.roughness as f32,
        metalness: mat.metalness as f32,
        flat_shading: mat.flat_shading,
        uniforms: mat
            .uniforms
            .iter()
            .map(|(name, u)| {
                let v = match u {
                    Uniform::Float(v) => abi::UniformValue::Float(*v as f32),
                    Uniform::Vec2(v) => abi::UniformValue::Vec2([v.x as f32, v.y as f32]),
                    Uniform::Vec3(v) => abi::UniformValue::Vec3(f32x3(*v)),
                    Uniform::Color(c) => abi::UniformValue::Vec3(colour(*c)),
                    Uniform::Texture(t) => abi::UniformValue::Texture(t.0),
                };
                (name.clone(), v)
            })
            .collect(),
    }
}

fn texture_data(w: &World, t: Tex) -> abi::TextureData {
    let tex = &w[t];
    let wrap = |m: Wrapping| match m {
        Wrapping::ClampToEdge => abi::Wrap::Clamp,
        Wrapping::Repeat => abi::Wrap::Repeat,
        Wrapping::MirroredRepeat => abi::Wrap::Mirror,
    };
    let filter = |f: Filter| match f {
        Filter::Nearest => abi::Filter::Nearest,
        Filter::Linear => abi::Filter::Linear,
        Filter::LinearMipmapLinear => abi::Filter::LinearMipmapLinear,
    };
    abi::TextureData {
        width: tex.image.width,
        height: tex.image.height,
        pixels: tex.image.data.clone(),
        flip_y: tex.flip_y,
        srgb: tex.color_space == ColorSpace::Srgb,
        wrap_s: wrap(tex.wrap_s),
        wrap_t: wrap(tex.wrap_t),
        mag_filter: filter(tex.mag_filter),
        min_filter: filter(tex.min_filter),
        mipmaps: tex.generate_mipmaps,
    }
}

impl Renderer {
    /// A renderer that has sent nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The frame the world shows now (`renderer.render(scene, camera)`).
    #[allow(clippy::too_many_lines)]
    pub fn frame(&mut self, w: &mut World) -> abi::Frame {
        // scene.updateMatrixWorld(): only objects under the root; others keep the identity
        let mut world_matrices: Vec<Option<Matrix4>> = vec![None; w.nodes().len()];
        let mut stack = vec![(w.scene, Matrix4::IDENTITY)];
        while let Some((o, parent)) = stack.pop() {
            let m = Matrix4::mul_matrices(&parent, &w[o].object.local_matrix());
            let m = if o == w.scene { w[o].object.local_matrix() } else { m };
            world_matrices[o.index()] = Some(m);
            for &c in w[o].children().iter().rev() {
                stack.push((c, m));
            }
        }
        let world_of = |o: Obj| world_matrices[o.index()].unwrap_or(Matrix4::IDENTITY);

        let projection = w.camera.projection_matrix();
        let view = w.camera.view_matrix();
        let proj_screen = Matrix4::mul_matrices(&projection, &view);
        let frustum = Frustum::new(&proj_screen);

        let mut items: Vec<Item> = Vec::new();
        let mut ambient = Color::rgb(0.0, 0.0, 0.0);
        let mut lights = Vec::new();
        let mut wireframe_geos: Vec<Geo> = Vec::new();

        // projectObject, depth first in children order
        let mut stack: Vec<(Obj, i32)> = vec![(w.scene, 0)];
        while let Some((o, group_order)) = stack.pop() {
            if !w[o].object.visible {
                continue;
            }
            let mut group_order = group_order;
            let matrix_world = world_of(o);
            let render_order = w[o].object.render_order;
            let frustum_culled = w[o].object.frustum_culled;
            let model_view = Matrix4::mul_matrices(&view, &matrix_world);
            let base_draw = |primitive: abi::Primitive, material: Mat| abi::Draw {
                object: o.0,
                primitive,
                material: material.0,
                model_view: model_view.to_f32(),
                normal_matrix: normal_matrix(&model_view),
                model: matrix_world.to_f32(),
                center: [0.5, 0.5],
                instances: 0,
                indexed: false,
                geometry: 0,
                start: 0,
                count: 0,
            };
            match w[o].kind.clone() {
                Kind::Group => {
                    if o != w.scene {
                        group_order = render_order;
                    }
                }
                Kind::AmbientLight { color, intensity } => ambient = ambient + color.scaled(intensity),
                Kind::HemisphereLight { color, ground_color, intensity } => {
                    let d = Vector3::from_matrix_position(&matrix_world).transform_direction(&view);
                    lights.push(abi::Light::Hemisphere {
                        direction: f32x3(d),
                        sky: colour(color.scaled(intensity)),
                        ground: colour(ground_color.scaled(intensity)),
                    });
                }
                Kind::DirectionalLight { color, intensity, target } => {
                    let target_pos = target.map_or(Vector3::ZERO, |t| Vector3::from_matrix_position(&world_of(t)));
                    let d = (Vector3::from_matrix_position(&matrix_world) - target_pos).transform_direction(&view);
                    lights
                        .push(abi::Light::Directional { direction: f32x3(d), color: colour(color.scaled(intensity)) });
                }
                Kind::PointLight { color, intensity, distance, decay } => {
                    let p = Vector3::from_matrix_position(&matrix_world).apply_matrix4(&view);
                    lights.push(abi::Light::Point {
                        position: f32x3(p),
                        color: colour(color.scaled(intensity)),
                        distance: distance as f32,
                        decay: decay as f32,
                    });
                }
                Kind::Sprite { material, center } => {
                    let sphere = Sphere { center: Vector3::ZERO, radius: std::f64::consts::FRAC_1_SQRT_2 }
                        .apply_matrix4(&matrix_world);
                    if (!frustum_culled || frustum.intersects_sphere(sphere)) && w[material].visible {
                        let z = Vector3::from_matrix_position(&matrix_world).apply_matrix4(&proj_screen).z;
                        let mut draw = base_draw(abi::Primitive::Sprite, material);
                        draw.center = [center.x as f32, center.y as f32];
                        draw.count = 6;
                        draw.indexed = true;
                        items.push(Item {
                            group_order,
                            render_order,
                            material_id: material.index(),
                            z,
                            id: o.index(),
                            transparent: w[material].transparent,
                            draw,
                        });
                    }
                }
                kind => {
                    let Some(geo) = kind.geometry() else { unreachable!("every other kind has a geometry") };
                    let geometry_sphere = match w[geo].bounding_sphere {
                        Some(s) => s,
                        None => w[geo].compute_bounding_sphere(),
                    };
                    // InstancedMesh has its own bounding sphere
                    let local_sphere =
                        if let Kind::InstancedMesh { instance_matrix, count, bounding_sphere, .. } = &kind {
                            if let Some(s) = bounding_sphere {
                                *s
                            } else {
                                let mut s = Sphere::EMPTY;
                                for i in 0..*count {
                                    let m = Matrix4 {
                                        elements: std::array::from_fn(|k| f64::from(instance_matrix.array[i * 16 + k])),
                                    };
                                    s.union(geometry_sphere.apply_matrix4(&m));
                                }
                                if let Kind::InstancedMesh { bounding_sphere, .. } = &mut w[o].kind {
                                    *bounding_sphere = Some(s);
                                }
                                s
                            }
                        } else {
                            geometry_sphere
                        };
                    if !frustum_culled || frustum.intersects_sphere(local_sphere.apply_matrix4(&matrix_world)) {
                        let z = local_sphere.center.apply_matrix4(&matrix_world).apply_matrix4(&proj_screen).z;
                        let (primitive, materials, instances) = match &kind {
                            Kind::Mesh { materials, .. } => (abi::Primitive::Triangles, materials.clone(), 0),
                            Kind::InstancedMesh { material, count, .. } => {
                                (abi::Primitive::Triangles, vec![*material], *count)
                            }
                            Kind::Line { material, .. } => (abi::Primitive::LineStrip, vec![*material], 0),
                            Kind::LineSegments { material, .. } => (abi::Primitive::Lines, vec![*material], 0),
                            Kind::LineLoop { material, .. } => (abi::Primitive::LineLoop, vec![*material], 0),
                            Kind::Points { material, .. } => (abi::Primitive::Points, vec![*material], 0),
                            _ => unreachable!(),
                        };
                        let multi = matches!(&kind, Kind::Mesh { materials, .. } if materials.len() > 1);
                        let groups: Vec<(Mat, Option<(usize, usize)>)> = if multi {
                            w[geo]
                                .groups
                                .iter()
                                .filter_map(|g| materials.get(g.material_index).map(|&m| (m, Some((g.start, g.count)))))
                                .collect()
                        } else {
                            vec![(materials[0], None)]
                        };
                        for (material, group) in groups {
                            if !w[material].visible {
                                continue;
                            }
                            let g = &w[geo];
                            let wireframe = w[material].wireframe && primitive == abi::Primitive::Triangles;
                            let range_factor = if wireframe { 2 } else { 1 };
                            let (start, count) = g.draw_range;
                            let mut draw_start = (start * range_factor) as i64;
                            let mut draw_end = count.map_or(i64::MAX, |c| ((start + c) * range_factor) as i64);
                            if let Some((gs, gc)) = group {
                                draw_start = draw_start.max((gs * range_factor) as i64);
                                draw_end = draw_end.min(((gs + gc) * range_factor) as i64);
                            }
                            let limit = if wireframe {
                                g.index.as_ref().map_or_else(|| wireframe_index(g).len(), |i| i.len() * 2)
                            } else {
                                g.element_count()
                            };
                            draw_start = draw_start.max(0);
                            draw_end = draw_end.min(limit as i64);
                            let draw_count = draw_end - draw_start;
                            if draw_count < 0 {
                                continue;
                            }
                            let mut draw =
                                base_draw(if wireframe { abi::Primitive::Lines } else { primitive }, material);
                            draw.geometry = geo.0;
                            draw.start = draw_start as u32;
                            draw.count = draw_count as u32;
                            draw.instances = instances as u32;
                            draw.indexed = wireframe || g.index.is_some();
                            if wireframe {
                                wireframe_geos.push(geo);
                            }
                            items.push(Item {
                                group_order,
                                render_order,
                                material_id: material.index(),
                                z,
                                id: o.index(),
                                transparent: w[material].transparent,
                                draw,
                            });
                        }
                    }
                }
            }
            for &c in w[o].children().iter().rev() {
                stack.push((c, group_order));
            }
        }

        let (mut opaque, mut transparent): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|i| !i.transparent);
        opaque.sort_by(|a, b| {
            a.group_order
                .cmp(&b.group_order)
                .then(a.render_order.cmp(&b.render_order))
                .then(a.material_id.cmp(&b.material_id))
                .then(a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal))
                .then(a.id.cmp(&b.id))
        });
        transparent.sort_by(|a, b| {
            a.group_order
                .cmp(&b.group_order)
                .then(a.render_order.cmp(&b.render_order))
                .then(b.z.partial_cmp(&a.z).unwrap_or(std::cmp::Ordering::Equal))
                .then(a.id.cmp(&b.id))
        });
        let draws: Vec<abi::Draw> = opaque.into_iter().chain(transparent).map(|i| i.draw).collect();

        // uploads: what the draws use and the renderer does not have yet
        self.wireframes.extend(wireframe_geos);
        let mut geometries = Vec::new();
        let mut textures = Vec::new();
        let mut instances = Vec::new();
        let mut seen_geo = HashSet::new();
        let mut seen_tex = HashSet::new();
        let mut seen_obj = HashSet::new();
        let mut want_texture =
            |t: Tex, w: &World, textures: &mut Vec<(u32, abi::TextureData)>, sent: &mut HashMap<Tex, u64>| {
                if seen_tex.insert(t) && sent.get(&t) != Some(&w[t].version) {
                    sent.insert(t, w[t].version);
                    textures.push((t.0, texture_data(w, t)));
                }
            };
        for d in &draws {
            let material = &w[Mat(d.material)];
            if let Some(t) = material.map {
                want_texture(t, w, &mut textures, &mut self.sent_textures);
            }
            for (_, u) in &material.uniforms {
                if let Uniform::Texture(t) = u {
                    want_texture(*t, w, &mut textures, &mut self.sent_textures);
                }
            }
            if d.primitive != abi::Primitive::Sprite {
                let geo = Geo(d.geometry);
                let wire = self.wireframes.contains(&geo);
                let rev = (w[geo].revision(), wire);
                if seen_geo.insert(geo) && self.sent_geometries.get(&geo) != Some(&rev) {
                    self.sent_geometries.insert(geo, rev);
                    let g = &w[geo];
                    geometries.push((
                        geo.0,
                        abi::GeometryData {
                            position: attribute(&g.position),
                            normal: g.normal.as_ref().map(attribute),
                            uv: g.uv.as_ref().map(attribute),
                            color: g.color.as_ref().map(attribute),
                            index: g.index.clone(),
                            wireframe_index: wire.then(|| wireframe_index(g)),
                        },
                    ));
                }
            }
            let o = Obj(d.object);
            if let Kind::InstancedMesh { instance_matrix, instance_color, .. } = &w[o].kind
                && seen_obj.insert(o)
            {
                let rev = (instance_matrix.version, instance_color.as_ref().map_or(u64::MAX, |c| c.version));
                if self.sent_instances.get(&o) != Some(&rev) {
                    self.sent_instances.insert(o, rev);
                    instances.push((
                        o.0,
                        abi::InstanceData {
                            matrices: instance_matrix.array.clone(),
                            colors: instance_color.as_ref().map(|c| c.array.clone()),
                        },
                    ));
                }
            }
        }

        abi::Frame {
            projection: projection.to_f32(),
            view: view.to_f32(),
            camera_position: f32x3(Vector3::from_matrix_position(&w.camera.matrix_world())),
            background: colour(w.background),
            fog_color: colour(w.fog.color),
            fog_density: w.fog.density as f32,
            bloom_strength: w.bloom.strength as f32,
            bloom_radius: w.bloom.radius as f32,
            bloom_threshold: w.bloom.threshold as f32,
            ambient: colour(ambient),
            lights,
            materials: (0..w.materials().len()).map(|i| material_data(w, Mat(i as u32))).collect(),
            geometries,
            textures,
            instances,
            draws,
        }
    }
}
