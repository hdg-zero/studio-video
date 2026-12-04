//! Renders the scenes of `fixtures/scenes.json` with the SDK and chronophone-gfx, and compares them
//! with three.js r160 in Chromium (`fixtures/scene-oracle.mjs`, SwiftShader). Two rasterisers
//! never agree to the bit (edge coverage, MSAA patterns, half-float rounding, text masks): the
//! thresholds bound the mean error and the share of clearly different pixels.
//!
//! Needs a Vulkan or GL adapter; lavapipe is enough. `CHRONOPHONE_GFX_DUMP=<dir>` writes our images.

#![allow(clippy::many_single_char_names)]

use chronophone_scene::prelude::*;
use chronophone_scene::render::Renderer as SceneRenderer;
use serde_json::Value;

fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("a number: {v}"))
}

fn v3(v: &Value) -> [f64; 3] {
    [f(&v[0]), f(&v[1]), f(&v[2])]
}

fn color(v: &Value) -> Color {
    Color::style(v.as_str().unwrap())
}

fn geometry(g: &Value) -> chronophone_scene::geometry::BufferGeometry {
    use chronophone_scene::geometry as G;
    let a = g.as_array().unwrap();
    let n = |i: usize| f(&a[i]);
    let u = |i: usize| f(&a[i]) as u32;
    match a[0].as_str().unwrap() {
        "box" => G::box_geometry(n(1), n(2), n(3), 1, 1, 1),
        "sphere" => G::sphere_geometry(n(1), u(2), u(3)),
        "plane" => G::plane_geometry(n(1), n(2), 1, 1),
        "icosahedron" => G::icosahedron_geometry(n(1), u(2)),
        "torusKnot" => G::torus_knot_geometry(n(1), n(2), u(3), u(4), 2.0, 3.0),
        "torus" => G::torus_geometry(n(1), n(2), u(3), u(4), std::f64::consts::TAU),
        other => panic!("geometry {other}"),
    }
}

fn material(w: &mut World, m: &Value) -> Material {
    let base = match m["type"].as_str().unwrap() {
        "basic" => Material::mesh_basic(),
        "lambert" => Material::mesh_lambert(),
        "standard" => Material::mesh_standard(),
        "line" => Material::line_basic(),
        "points" => Material::points(),
        other => panic!("material {other}"),
    };
    let mut mat = if m["map"] == "dot" {
        let mut p = points_material(w, color(&m["color"]), f(&m["size"]), m["opacity"].as_f64().unwrap_or(1.0));
        p.kind = base.kind;
        p.transparent = false;
        p.depth_write = true;
        p.blending = Blending::Normal;
        p
    } else {
        base
    };
    let get = |k: &str| m.get(k).filter(|v| !v.is_null());
    if let Some(c) = get("color") {
        mat.color = color(c);
    }
    if let Some(v) = get("opacity") {
        mat.opacity = f(v);
    }
    if let Some(v) = get("transparent") {
        mat.transparent = v.as_bool().unwrap();
    }
    if let Some(v) = get("depthWrite") {
        mat.depth_write = v.as_bool().unwrap();
    }
    if let Some(v) = get("wireframe") {
        mat.wireframe = v.as_bool().unwrap();
    }
    if let Some(v) = get("fog") {
        mat.fog = v.as_bool().unwrap();
    }
    if let Some(v) = get("roughness") {
        mat.roughness = f(v);
    }
    if let Some(v) = get("metalness") {
        mat.metalness = f(v);
    }
    if let Some(c) = get("emissive") {
        mat.emissive = color(c);
    }
    if let Some(v) = get("emissiveIntensity") {
        mat.emissive_intensity = f(v);
    }
    if let Some(v) = get("flatShading") {
        mat.flat_shading = v.as_bool().unwrap();
    }
    if let Some(v) = get("size") {
        mat.size = f(v);
    }
    if let Some(v) = get("sizeAttenuation") {
        mat.size_attenuation = v.as_bool().unwrap();
    }
    if let Some(v) = get("vertexColors") {
        mat.vertex_colors = v.as_bool().unwrap();
    }
    match m.get("side").and_then(Value::as_str) {
        Some("double") => mat.side = Side::Double,
        Some("back") => mat.side = Side::Back,
        _ => {}
    }
    if m.get("blending").and_then(Value::as_str) == Some("additive") {
        mat.blending = Blending::Additive;
    }
    mat
}

fn place(w: &mut World, o: Obj, s: &Value) {
    if let Some(p) = s.get("position") {
        let [x, y, z] = v3(p);
        w[o].position.set(x, y, z);
    }
    if let Some(r) = s.get("rotation") {
        let [x, y, z] = v3(r);
        w[o].rotation.set(x, y, z);
    }
    if let Some(sc) = s.get("scale").filter(|v| v.is_array()) {
        let [x, y, z] = v3(sc);
        w[o].scale.set(x, y, z);
    }
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().unwrap().iter().map(|x| f(x) as f32).collect()
}

fn build(s: &Value) -> World {
    let (width, height) = (f(&s["width"]), f(&s["height"]));
    let look = &s["look"];
    let mut camera = PerspectiveCamera::new(f(&s["camera"]["fov"]), width / height, 0.05, 500.0);
    let [x, y, z] = v3(&s["camera"]["position"]);
    camera.position.set(x, y, z);
    let [tx, ty, tz] = v3(&s["camera"]["lookAt"]);
    camera.look_at(tx, ty, tz);
    let bg = color(&look["background"]);
    let mut w = World::new(
        camera,
        bg,
        FogExp2 { color: bg, density: f(&look["fog"]) },
        Bloom { strength: f(&look["bloom"]), radius: 0.6, threshold: 0.55 },
    );
    let root = w.scene;
    for l in s["lights"].as_array().unwrap() {
        let i = f(&l["intensity"]);
        let light = match l["type"].as_str().unwrap() {
            "ambient" => w.ambient_light(color(&l["color"]), i),
            "hemisphere" => w.hemisphere_light(color(&l["sky"]), color(&l["ground"]), i),
            "directional" => w.directional_light(color(&l["color"]), i),
            _ => w.point_light(color(&l["color"]), i, f(&l["distance"]), f(&l["decay"])),
        };
        place(&mut w, light, l);
        w.add(root, light);
    }
    for o in s["objects"].as_array().unwrap() {
        let kind = o["type"].as_str().unwrap();
        let obj = match kind {
            "mesh" => {
                let m = material(&mut w, &o["material"]);
                w.mesh(geometry(&o["geometry"]), m)
            }
            "instanced" => {
                let m = material(&mut w, &o["material"]);
                let list = o["instances"].as_array().unwrap();
                let mesh = w.instanced_mesh(geometry(&o["geometry"]), m, list.len());
                for (i, it) in list.iter().enumerate() {
                    let mut d = Object3D::new();
                    let [x, y, z] = v3(&it["position"]);
                    d.position.set(x, y, z);
                    let [x, y, z] = v3(&it["rotation"]);
                    d.rotation.set(x, y, z);
                    let [x, y, z] = v3(&it["scale"]);
                    d.scale.set(x, y, z);
                    w.set_matrix_at(mesh, i, &d.local_matrix());
                    w.set_color_at(mesh, i, color(&it["color"]));
                }
                mesh
            }
            "sprite" => {
                let opts = TextSpriteOptions {
                    color: o["color"].as_str().unwrap().to_owned(),
                    font: o["font"].as_str().unwrap().to_owned(),
                    scale: f(&o["size"]),
                };
                text_sprite(&mut w, o["text"].as_str().unwrap(), &opts)
            }
            _ => {
                let mut g = chronophone_scene::geometry::BufferGeometry::from_positions(floats(&o["positions"]));
                if let Some(c) = o.get("colors") {
                    g.color = Some(chronophone_scene::geometry::Attribute::new(floats(c), 3));
                }
                let m = material(&mut w, &o["material"]);
                match kind {
                    "points" => w.points(g, m),
                    "line" => w.line(g, m),
                    "lineSegments" => w.line_segments(g, m),
                    "lineLoop" => w.line_loop(g, m),
                    other => panic!("object {other}"),
                }
            }
        };
        place(&mut w, obj, o);
        w.add(root, obj);
    }
    w
}

fn decode_png(path: &std::path::Path) -> Vec<u8> {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        other => panic!("unexpected PNG colour type {other:?}"),
    }
}

fn write_png(path: &std::path::Path, w: u32, h: u32, data: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.write_header().unwrap().write_image_data(data).unwrap();
}

/// Mean absolute RGB difference (0–255) and share of pixels differing by more than 24 on a channel.
fn compare(a: &[u8], b: &[u8]) -> (f64, f64) {
    let (mut sum, mut big) = (0.0, 0usize);
    let n = a.len() / 4;
    for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let d: Vec<f64> = (0..3).map(|i| (f64::from(p[i]) - f64::from(q[i])).abs()).collect();
        sum += d.iter().sum::<f64>() / 3.0;
        big += usize::from(d.iter().any(|&x| x > 24.0));
    }
    (sum / n as f64, big as f64 / n as f64)
}

#[test]
fn renders_like_three_js() {
    chronophone_scene::canvas::set_host(|req| chronophone_canvas2d::handle(req, &mut |m| eprintln!("{m}")));
    let gpu = match chronophone_gfx::Gpu::new(chronophone_gfx::GpuChoice::Auto) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("no adapter, test skipped: {e}");
            return;
        }
    };
    eprintln!("adapter: {}", gpu.describe());
    let mut renderer = chronophone_gfx::Renderer::new(gpu);
    let spec: Value = serde_json::from_str(&std::fs::read_to_string(fixtures().join("scenes.json")).unwrap()).unwrap();
    let dump = std::env::var("CHRONOPHONE_GFX_DUMP").ok();
    let mut failures = Vec::new();
    for s in spec["scenes"].as_array().unwrap() {
        let name = s["name"].as_str().unwrap();
        let mut world = build(s);
        let frame = SceneRenderer::new().frame(&mut world);
        let ratio = f(&s["pixelRatio"]);
        let target = chronophone_gfx::Target {
            width: (f(&s["width"]) * ratio) as u32,
            height: (f(&s["height"]) * ratio) as u32,
            pixel_ratio: ratio as f32,
            msaa: f(&s["msaa"]) as u32,
            exposure: f(&s["look"]["exposure"]) as f32,
        };
        let image = renderer.render(&frame, &target).unwrap_or_else(|e| panic!("{name}: {e}"));
        for w in renderer.take_warnings() {
            eprintln!("{name}: {w}");
        }
        if let Some(dir) = &dump {
            write_png(&std::path::Path::new(dir).join(format!("{name}.png")), image.width, image.height, &image.data);
        }
        let oracle = decode_png(&fixtures().join(format!("oracle/{name}.png")));
        let (mean, big) = compare(&image.data, &oracle);
        println!("{name:20} mean {mean:6.3}  >24: {:6.3}%", big * 100.0);
        if mean > 2.0 || big > 0.02 {
            failures.push(name.to_owned());
        }
    }
    assert!(failures.is_empty(), "differs from three.js: {failures:?}");
}
