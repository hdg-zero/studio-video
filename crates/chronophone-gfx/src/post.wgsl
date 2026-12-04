// Post-processing, ported from three.js r160 (MIT): UnrealBloomPass (LuminosityHighPassShader,
// separable gaussian blurs, composite, additive copy) and OutputPass (ACES filmic, sRGB).

struct Params {
    // blur: direction × inverse size of the target; output: exposure in x
    a: vec4f,
    // highpass: threshold, smooth width; composite: strength, radius
    b: vec4f,
    // blur: kernel radius in x, coefficients in `coefficients`
    kernel: vec4u,
    coefficients: array<vec4f, 3>,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var t0: texture_2d<f32>;
@group(0) @binding(3) var t1: texture_2d<f32>;
@group(0) @binding(4) var t2: texture_2d<f32>;
@group(0) @binding(5) var t3: texture_2d<f32>;
@group(0) @binding(6) var t4: texture_2d<f32>;

struct Varyings {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_fullscreen(@builtin(vertex_index) i: u32) -> Varyings {
    // one triangle covering the target
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Varyings;
    out.clip = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2f(p.x, 1.0 - p.y);
    return out;
}

@fragment
fn fs_copy(in: Varyings) -> @location(0) vec4f {
    return textureSample(t0, samp, in.uv);
}

@fragment
fn fs_highpass(in: Varyings) -> @location(0) vec4f {
    let texel = textureSample(t0, samp, in.uv);
    let v = dot(texel.xyz, vec3f(0.299, 0.587, 0.114));
    let threshold = params.b.x;
    let alpha = smoothstep(threshold, threshold + params.b.y, v);
    return mix(vec4f(0.0), texel, alpha);
}

fn coefficient(i: u32) -> f32 {
    return params.coefficients[i / 4u][i % 4u];
}

@fragment
fn fs_blur(in: Varyings) -> @location(0) vec4f {
    var weight_sum = coefficient(0u);
    var diffuse_sum = textureSample(t0, samp, in.uv).rgb * weight_sum;
    for (var i = 1u; i < params.kernel.x; i++) {
        let w = coefficient(i);
        let offset = params.a.xy * f32(i);
        let s1 = textureSampleLevel(t0, samp, in.uv + offset, 0.0).rgb;
        let s2 = textureSampleLevel(t0, samp, in.uv - offset, 0.0).rgb;
        diffuse_sum += (s1 + s2) * w;
        weight_sum += 2.0 * w;
    }
    return vec4f(diffuse_sum / weight_sum, 1.0);
}

fn lerp_bloom_factor(factor: f32) -> f32 {
    return mix(factor, 1.2 - factor, params.b.y);
}

@fragment
fn fs_composite(in: Varyings) -> @location(0) vec4f {
    return params.b.x * (lerp_bloom_factor(1.0) * textureSample(t0, samp, in.uv)
        + lerp_bloom_factor(0.8) * textureSample(t1, samp, in.uv)
        + lerp_bloom_factor(0.6) * textureSample(t2, samp, in.uv)
        + lerp_bloom_factor(0.4) * textureSample(t3, samp, in.uv)
        + lerp_bloom_factor(0.2) * textureSample(t4, samp, in.uv));
}

fn rrt_and_odt_fit(v: vec3f) -> vec3f {
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return a / b;
}

fn aces_filmic(color_in: vec3f, exposure: f32) -> vec3f {
    let input_mat = mat3x3f(
        vec3f(0.59719, 0.07600, 0.02840),
        vec3f(0.35458, 0.90834, 0.13383),
        vec3f(0.04823, 0.01566, 0.83777),
    );
    let output_mat = mat3x3f(
        vec3f(1.60475, -0.10208, -0.00327),
        vec3f(-0.53108, 1.10813, -0.07276),
        vec3f(-0.07367, -0.00605, 1.07602),
    );
    var color = color_in * (exposure / 0.6);
    color = input_mat * color;
    color = rrt_and_odt_fit(color);
    color = output_mat * color;
    return saturate(color);
}

fn linear_to_srgb(v: vec3f) -> vec3f {
    return select(pow(v, vec3f(0.41666)) * 1.055 - vec3f(0.055), v * 12.92, v <= vec3f(0.0031308));
}

@fragment
fn fs_output(in: Varyings) -> @location(0) vec4f {
    let texel = textureSample(t0, samp, in.uv);
    return vec4f(linear_to_srgb(aces_filmic(texel.rgb, params.a.x)), texel.a);
}
