// Scene materials, ported from three.js r160 shader chunks (MIT): MeshBasicMaterial,
// MeshLambertMaterial, MeshStandardMaterial (no environment map), LineBasicMaterial,
// PointsMaterial, SpriteMaterial; FogExp2; instancing; vertex colours.
//
// Conventions kept from WebGL so the equations stay line for line: three's projection matrices
// (clip z in [-w, w], remapped to [0, w] at the end of each vertex shader), y up in window
// space for derivatives and gl_PointCoord.

const PI: f32 = 3.141592653589793;
const RECIPROCAL_PI: f32 = 0.3183098861837907;
const EPSILON: f32 = 1e-6;

const F_MAP: u32 = 1u;
const F_VERTEX_COLORS: u32 = 2u;
const F_FOG: u32 = 4u;
const F_FLAT: u32 = 8u;
const F_DOUBLE_SIDED: u32 = 16u;
const F_FLIP_SIDED: u32 = 32u;
const F_INSTANCED: u32 = 64u;
const F_INSTANCE_COLOR: u32 = 128u;
const F_OPAQUE: u32 = 256u;
const F_SIZE_ATTENUATION: u32 = 512u;
const F_COLOR_ALPHA: u32 = 1024u;

const SHADING_BASIC: u32 = 0u;
const SHADING_LAMBERT: u32 = 1u;
const SHADING_STANDARD: u32 = 2u;

const LIGHT_HEMISPHERE: u32 = 0u;
const LIGHT_DIRECTIONAL: u32 = 1u;
const LIGHT_POINT: u32 = 2u;

struct Light {
    kind: u32,
    distance: f32,
    decay: f32,
    _pad: f32,
    // direction (towards the light / the sky) or position, view space
    vector: vec4f,
    // colour × intensity, or sky colour
    color: vec4f,
    // ground colour (hemisphere)
    ground: vec4f,
}

struct FrameUniforms {
    projection: mat4x4f,
    fog_color: vec3f,
    fog_density: f32,
    ambient: vec3f,
    light_count: u32,
    viewport: vec2f,
    // PointsMaterial: `scale` (CSS height / 2) and the device pixel ratio
    point_scale: f32,
    pixel_ratio: f32,
    lights: array<Light, 16>,
}

struct DrawUniforms {
    model_view: mat4x4f,
    model: mat4x4f,
    normal_matrix: mat3x3f,
    map_transform: mat3x3f,
    color: vec3f,
    opacity: f32,
    emissive: vec3f,
    roughness: f32,
    center: vec2f,
    size: f32,
    rotation: f32,
    metalness: f32,
    alpha_test: f32,
    flags: u32,
    shading: u32,
}

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(1) @binding(0) var<uniform> draw: DrawUniforms;
@group(2) @binding(0) var map_texture: texture_2d<f32>;
@group(2) @binding(1) var map_sampler: sampler;

fn has(flag: u32) -> bool {
    return (draw.flags & flag) != 0u;
}

// WebGL clip space (z in [-w, w]) to WebGPU's (z in [0, w])
fn to_webgpu(clip: vec4f) -> vec4f {
    return vec4f(clip.xy, 0.5 * (clip.z + clip.w), clip.w);
}

struct Varyings {
    @builtin(position) clip: vec4f,
    @location(0) view_position: vec3f,
    @location(1) view_normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) fog_depth: f32,
}

struct MeshInput {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) i0: vec4f,
    @location(5) i1: vec4f,
    @location(6) i2: vec4f,
    @location(7) i3: vec4f,
    @location(8) instance_color: vec3f,
}

fn vertex_color(color: vec4f, instance_color: vec3f) -> vec4f {
    var c = vec4f(1.0);
    if has(F_VERTEX_COLORS) {
        if has(F_COLOR_ALPHA) {
            c = color;
        } else {
            c = vec4f(color.rgb, 1.0);
        }
    }
    if has(F_INSTANCE_COLOR) {
        c = vec4f(c.rgb * instance_color, c.a);
    }
    return c;
}

@vertex
fn vs_mesh(in: MeshInput) -> Varyings {
    var position = vec4f(in.position, 1.0);
    var normal = in.normal;
    if has(F_INSTANCED) {
        let im = mat4x4f(in.i0, in.i1, in.i2, in.i3);
        position = im * position;
        let m = mat3x3f(im[0].xyz, im[1].xyz, im[2].xyz);
        normal /= vec3f(dot(m[0], m[0]), dot(m[1], m[1]), dot(m[2], m[2]));
        normal = m * normal;
    }
    normal = draw.normal_matrix * normal;
    if has(F_FLIP_SIDED) {
        normal = -normal;
    }
    let mv = draw.model_view * position;
    var out: Varyings;
    out.clip = to_webgpu(frame.projection * mv);
    out.view_position = -mv.xyz;
    out.view_normal = normal;
    out.uv = (draw.map_transform * vec3f(in.uv, 1.0)).xy;
    out.color = vertex_color(in.color, in.instance_color);
    out.fog_depth = -mv.z;
    return out;
}

// --- lighting (lights_pars_begin, bsdfs, lights_physical_pars_fragment) ---

fn pow2(x: f32) -> f32 {
    return x * x;
}

fn distance_attenuation(light_distance: f32, cutoff: f32, decay: f32) -> f32 {
    var falloff = 1.0 / max(pow(light_distance, decay), 0.01);
    if cutoff > 0.0 {
        falloff *= pow2(saturate(1.0 - pow2(pow2(light_distance / cutoff))));
    }
    return falloff;
}

fn f_schlick(f0: vec3f, f90: f32, dot_vh: f32) -> vec3f {
    let fresnel = exp2((-5.55473 * dot_vh - 6.98316) * dot_vh);
    return f0 * (1.0 - fresnel) + f90 * fresnel;
}

fn v_ggx_smith_correlated(alpha: f32, dot_nl: f32, dot_nv: f32) -> f32 {
    let a2 = pow2(alpha);
    let gv = dot_nl * sqrt(a2 + (1.0 - a2) * pow2(dot_nv));
    let gl = dot_nv * sqrt(a2 + (1.0 - a2) * pow2(dot_nl));
    return 0.5 / max(gv + gl, EPSILON);
}

fn d_ggx(alpha: f32, dot_nh: f32) -> f32 {
    let a2 = pow2(alpha);
    let denom = pow2(dot_nh) * (a2 - 1.0) + 1.0;
    return RECIPROCAL_PI * a2 / pow2(denom);
}

fn brdf_ggx(light_dir: vec3f, view_dir: vec3f, normal: vec3f, specular_color: vec3f, roughness: f32) -> vec3f {
    let alpha = pow2(roughness);
    let half_dir = normalize(light_dir + view_dir);
    let dot_nl = saturate(dot(normal, light_dir));
    let dot_nv = saturate(dot(normal, view_dir));
    let dot_nh = saturate(dot(normal, half_dir));
    let dot_vh = saturate(dot(view_dir, half_dir));
    let f = f_schlick(specular_color, 1.0, dot_vh);
    let v = v_ggx_smith_correlated(alpha, dot_nl, dot_nv);
    let d = d_ggx(alpha, dot_nh);
    return f * (v * d);
}

struct Incident {
    direction: vec3f,
    color: vec3f,
}

fn direct_light(light: Light, position: vec3f) -> Incident {
    var inc: Incident;
    if light.kind == LIGHT_DIRECTIONAL {
        inc.direction = light.vector.xyz;
        inc.color = light.color.rgb;
    } else {
        let l = light.vector.xyz - position;
        inc.direction = normalize(l);
        inc.color = light.color.rgb * distance_attenuation(length(l), light.distance, light.decay);
    }
    return inc;
}

fn hemisphere_irradiance(light: Light, normal: vec3f) -> vec3f {
    let dot_nl = dot(normal, light.vector.xyz);
    let weight = 0.5 * dot_nl + 0.5;
    return mix(light.ground.rgb, light.color.rgb, weight);
}

struct Fragment {
    @location(0) color: vec4f,
}

fn shade(in: Varyings, front_facing: bool, diffuse_in: vec4f) -> vec4f {
    var diffuse = diffuse_in * in.color;
    if diffuse.a < draw.alpha_test {
        discard;
    }
    var outgoing = diffuse.rgb;
    if draw.shading != SHADING_BASIC {
        // normal_fragment_begin
        let face_direction = select(-1.0, 1.0, front_facing);
        var normal = normalize(in.view_normal);
        if has(F_FLAT) {
            // dFdy points up in WebGL's window space, down in WebGPU's
            normal = normalize(cross(dpdx(in.view_position), -dpdy(in.view_position)));
        } else if has(F_DOUBLE_SIDED) {
            normal *= face_direction;
        }
        let position = -in.view_position;
        let view_dir = normalize(in.view_position);

        var irradiance = frame.ambient;
        var direct_diffuse = vec3f(0.0);
        var direct_specular = vec3f(0.0);

        var diffuse_color = diffuse.rgb;
        var specular_color = vec3f(0.04);
        var roughness = 1.0;
        if draw.shading == SHADING_STANDARD {
            // lights_physical_fragment
            diffuse_color = diffuse.rgb * (1.0 - draw.metalness);
            let dxy = max(abs(dpdx(normal)), abs(dpdy(normal)));
            let geometry_roughness = max(max(dxy.x, dxy.y), dxy.z);
            roughness = min(max(draw.roughness, 0.0525) + geometry_roughness, 1.0);
            specular_color = mix(vec3f(0.04), diffuse.rgb, draw.metalness);
        }

        for (var i = 0u; i < frame.light_count; i++) {
            let light = frame.lights[i];
            if light.kind == LIGHT_HEMISPHERE {
                irradiance += hemisphere_irradiance(light, normal);
                continue;
            }
            let inc = direct_light(light, position);
            let dot_nl = saturate(dot(normal, inc.direction));
            let light_irradiance = dot_nl * inc.color;
            direct_diffuse += light_irradiance * RECIPROCAL_PI * diffuse_color;
            if draw.shading == SHADING_STANDARD {
                direct_specular += light_irradiance * brdf_ggx(inc.direction, view_dir, normal, specular_color, roughness);
            }
        }
        let indirect_diffuse = irradiance * RECIPROCAL_PI * diffuse_color;
        outgoing = direct_diffuse + indirect_diffuse + direct_specular + draw.emissive;
    }
    if has(F_OPAQUE) {
        diffuse.a = 1.0;
    }
    var color = vec4f(outgoing, diffuse.a);
    if has(F_FOG) {
        let fog_factor = 1.0 - exp(-frame.fog_density * frame.fog_density * in.fog_depth * in.fog_depth);
        color = vec4f(mix(color.rgb, frame.fog_color, fog_factor), color.a);
    }
    return color;
}

fn sample_map(uv: vec2f) -> vec4f {
    // always sampled (uniform control flow); a white texel when there is no map
    let texel = textureSample(map_texture, map_sampler, uv);
    return select(vec4f(1.0), texel, has(F_MAP));
}

@fragment
fn fs_mesh(in: Varyings, @builtin(front_facing) front_facing: bool) -> Fragment {
    let texel = sample_map(in.uv);
    var out: Fragment;
    out.color = shade(in, front_facing, vec4f(draw.color, draw.opacity) * texel);
    return out;
}

// --- points: each point is a camera-facing quad of gl_PointSize pixels ---

struct PointInput {
    @builtin(vertex_index) corner: u32,
    @location(0) position: vec3f,
    @location(3) color: vec4f,
}

fn quad_corner(i: u32) -> vec2f {
    // two triangles, counter-clockwise
    var corners = array<vec2f, 6>(
        vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
        vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0),
    );
    return corners[i];
}

@vertex
fn vs_points(in: PointInput) -> Varyings {
    let mv = draw.model_view * vec4f(in.position, 1.0);
    var size = draw.size * frame.pixel_ratio;
    if has(F_SIZE_ATTENUATION) {
        size *= frame.point_scale / -mv.z;
    }
    size = clamp(size, 1.0, 8192.0);
    var clip = frame.projection * mv;
    let corner = quad_corner(in.corner);
    clip = vec4f(clip.xy + corner * size / frame.viewport * clip.w, clip.zw);
    var out: Varyings;
    out.clip = to_webgpu(clip);
    out.view_position = -mv.xyz;
    out.view_normal = vec3f(0.0, 0.0, 1.0);
    // gl_PointCoord: origin at the top left of the point
    let point_coord = vec2f(0.5 * (corner.x + 1.0), 0.5 * (1.0 - corner.y));
    out.uv = (draw.map_transform * vec3f(point_coord.x, 1.0 - point_coord.y, 1.0)).xy;
    out.color = vertex_color(in.color, vec3f(1.0));
    out.fog_depth = -mv.z;
    return out;
}

// --- sprites ---

@vertex
fn vs_sprite(@builtin(vertex_index) i: u32) -> Varyings {
    let corner = quad_corner(i) * 0.5;
    var mv = draw.model_view * vec4f(0.0, 0.0, 0.0, 1.0);
    var scale = vec2f(length(draw.model[0].xyz), length(draw.model[1].xyz));
    if !has(F_SIZE_ATTENUATION) {
        scale *= -mv.z;
    }
    let aligned = (corner - (draw.center - vec2f(0.5))) * scale;
    let c = cos(draw.rotation);
    let s = sin(draw.rotation);
    let rotated = vec2f(c * aligned.x - s * aligned.y, s * aligned.x + c * aligned.y);
    mv = vec4f(mv.xy + rotated, mv.zw);
    var out: Varyings;
    out.clip = to_webgpu(frame.projection * mv);
    out.view_position = -mv.xyz;
    out.view_normal = vec3f(0.0, 0.0, 1.0);
    out.uv = (draw.map_transform * vec3f(corner + vec2f(0.5), 1.0)).xy;
    out.color = vec4f(1.0);
    out.fog_depth = -mv.z;
    return out;
}
