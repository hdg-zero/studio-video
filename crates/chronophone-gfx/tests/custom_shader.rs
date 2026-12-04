//! Custom WGSL shaders (`ShaderMaterial`): the fragment sees three.js' `vUv` and its uniforms, a
//! uniform set between two frames changes the picture, and a shader that does not compile is
//! reported and not drawn.
//!
//! Needs a Vulkan or GL adapter; lavapipe is enough.

use chronophone_scene::prelude::*;
use chronophone_scene::render::Renderer as SceneRenderer;
use chronophone_scene_abi::ShaderSource;

const GRADIENT: &str = "
fn fragment(in: ShaderInput) -> vec4f {
    return vec4f(in.uv.x * u.uGain, u.uTint.y, 0.0, 1.0);
}
";

fn gpu() -> Option<std::sync::Arc<chronophone_gfx::Gpu>> {
    match chronophone_gfx::Gpu::new(chronophone_gfx::GpuChoice::Auto) {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("no adapter, test skipped: {e}");
            None
        }
    }
}

/// A plane filling most of a 64×36 view, drawn by `fragment`.
fn world(fragment: &str) -> (World, Mat) {
    let mut camera = PerspectiveCamera::new(50.0, 16.0 / 9.0, 0.1, 100.0);
    camera.position.set(0.0, 0.0, 5.0);
    camera.look_at(0.0, 0.0, 0.0);
    let black = Color::hex(0);
    let mut w = World::new(
        camera,
        black,
        FogExp2 { color: black, density: 0.0 },
        Bloom { strength: 0.0, radius: 0.0, threshold: 1.0 },
    );
    let def = ShaderDef::new(fragment).uniform("uGain", 1.0).uniform("uTint", Vector2::new(0.0, 0.0));
    let mat = w.shader_material(def);
    let plane = w.mesh(chronophone_scene::geometry::plane_geometry(8.0, 4.5, 1, 1), mat);
    let root = w.scene;
    w.add(root, plane);
    (w, mat)
}

fn sources(w: &World) -> Vec<ShaderSource> {
    w.shaders()
        .iter()
        .map(|d| ShaderSource {
            fragment: d.fragment.clone(),
            uniforms: d.uniforms.iter().map(|(n, u)| (n.clone(), u.wgsl_type().to_owned())).collect(),
        })
        .collect()
}

const TARGET: chronophone_gfx::Target =
    chronophone_gfx::Target { width: 64, height: 36, pixel_ratio: 1.0, msaa: 0, exposure: 1.0 };

fn pixel(img: &chronophone_gfx::Image, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.width + x) * 4) as usize;
    img.data[i..i + 4].try_into().unwrap()
}

#[test]
fn draws_with_uv_and_uniforms() {
    let Some(gpu) = gpu() else { return };
    let mut renderer = chronophone_gfx::Renderer::new(gpu);
    let (mut w, mat) = world(GRADIENT);
    renderer.set_shaders(&sources(&w));
    let warnings = renderer.take_warnings();
    assert!(warnings.is_empty(), "{warnings:?}");
    let image = renderer.render(&SceneRenderer::new().frame(&mut w), &TARGET).unwrap();
    let warnings = renderer.take_warnings();
    assert!(warnings.is_empty(), "{warnings:?}");
    let (left, right) = (pixel(&image, 4, 18), pixel(&image, 59, 18));
    assert!(right[0] > left[0] + 40, "red follows uv.x: {left:?} → {right:?}");
    assert_eq!(left[1], 0);

    w[mat].set_uniform("uGain", 0.0);
    w[mat].set_uniform("uTint", Vector2::new(0.0, 1.0));
    w[mat].set_uniform("unknown", 3.0); // ignored, as three.js does
    let image = renderer.render(&SceneRenderer::new().frame(&mut w), &TARGET).unwrap();
    let p = pixel(&image, 59, 18);
    // tone mapping (ACES) mixes the channels: pure green keeps some red and blue
    assert!(p[1] > 200 && p[0] + 40 < right[0] && p[1] > p[0], "uniforms of the second frame: {p:?}");
}

#[test]
fn a_shader_that_does_not_compile_is_reported_and_skipped() {
    let Some(gpu) = gpu() else { return };
    let mut renderer = chronophone_gfx::Renderer::new(gpu);
    let (mut w, _) = world("fn fragment(in: ShaderInput) -> vec4f { return nope; }");
    renderer.set_shaders(&sources(&w));
    let warnings = renderer.take_warnings();
    assert!(warnings.iter().any(|m| m.starts_with("shader personnalisé 0")), "{warnings:?}");
    let image = renderer.render(&SceneRenderer::new().frame(&mut w), &TARGET).unwrap();
    assert_eq!(&pixel(&image, 32, 18)[..3], &[0, 0, 0], "nothing drawn over the background");
    assert!(renderer.take_warnings().iter().any(|m| m.contains("non dessiné")));
}

#[test]
fn a_texture_uniform_is_refused_with_a_message() {
    let Some(gpu) = gpu() else { return };
    let mut renderer = chronophone_gfx::Renderer::new(gpu);
    let source = ShaderSource {
        fragment: "fn fragment(in: ShaderInput) -> vec4f { return vec4f(1.0); }".into(),
        uniforms: vec![("uMap".into(), "texture".into())],
    };
    renderer.set_shaders(&[source]);
    let warnings = renderer.take_warnings();
    assert!(warnings.iter().any(|m| m.contains("uniforme uMap non pris en charge")), "{warnings:?}");
}
