//! Shared pieces: the palette, a code panel that types itself ([`code_panel`]), the same code
//! drawn as a point cloud ([`code_cloud`]) and a field of flickering ones and zeros
//! ([`binary_field`]).

use chronophone_scene::prelude::*;

pub const MINT: u32 = 0x7cf0c8;
pub const BLUE: u32 = 0x6fa8ff;
pub const WARM: u32 = 0xffb36b;
pub const PINK: u32 = 0xff7ab6;

pub const MONO: &str = "400 30px \"JetBrains Mono\"";
const MONO_BOLD: &str = "600 30px \"JetBrains Mono\"";

const KEYWORDS: [&str; 18] = [
    "for", "let", "const", "return", "import", "from", "def", "do", "end", "float", "vec2", "vec3", "live_loop",
    "sample", "play", "sleep", "export", "default",
];

const C_TEXT: &str = "#d8e3f0";
const C_KEY: &str = "#7cf0c8";
const C_NUM: &str = "#ffb36b";
const C_SYM: &str = "#ff9ccb";
const C_COMMENT: &str = "#6c7a90";

const LINE_H: f64 = 44.0;
const PAD: f64 = 36.0;

/// `\w` in a JavaScript regular expression.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The tokens of `/:\w+|[A-Za-z_]\w*|\d+\.?\d*|\s+|./g`.
fn tokens(text: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let at = |i: usize| chars.get(i).map(|&(_, c)| c);
    let run = |mut i: usize, f: &dyn Fn(char) -> bool| {
        while at(i).is_some_and(f) {
            i += 1;
        }
        i
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        let end = if c == ':' && at(i + 1).is_some_and(is_word) {
            run(i + 1, &is_word)
        } else if c.is_ascii_alphabetic() || c == '_' {
            run(i + 1, &is_word)
        } else if c.is_ascii_digit() {
            let j = run(i, &|c| c.is_ascii_digit());
            let j = if at(j) == Some('.') { j + 1 } else { j };
            run(j, &|c| c.is_ascii_digit())
        } else if c.is_whitespace() {
            run(i, &char::is_whitespace)
        } else {
            i + 1
        };
        let to = chars.get(end).map_or(text.len(), |&(b, _)| b);
        out.push(&text[chars[i].0..to]);
        i = end;
    }
    out
}

/// Colour of one token, a light syntax highlighting.
fn token_color(tok: &str) -> &'static str {
    let mut it = tok.chars();
    match (it.next(), it.next()) {
        _ if KEYWORDS.contains(&tok) => C_KEY,
        (Some(c), _) if c.is_ascii_digit() => C_NUM,
        (Some(':'), Some(c)) if is_word(c) => C_SYM,
        _ => C_TEXT,
    }
}

/// `/^\s*(\/\/|#)/`.
fn is_comment(line: &str) -> bool {
    let rest = line.trim_start();
    rest.starts_with("//") || rest.starts_with('#')
}

/// Characters of `lines`, newlines counting as one.
fn total_chars(lines: &[&str]) -> usize {
    lines.iter().map(|l| l.chars().count() + 1).sum()
}

/// Draws the first `chars` characters of `lines` (with highlighting) on `ctx`, white text if
/// `mono`.
fn draw_code(ctx: &mut Canvas, lines: &[&str], chars: usize, mono: bool, cursor: bool) {
    let mut left = chars as i64;
    ctx.text_baseline(Baseline::Top);
    for (l, line) in lines.iter().enumerate() {
        if left <= 0 {
            break;
        }
        let len = line.chars().count() as i64;
        let shown: String = line.chars().take(left as usize).collect();
        left -= len + 1;
        let y = PAD + l as f64 * LINE_H;
        let mut x = PAD;
        ctx.font(MONO);
        if is_comment(line) {
            ctx.fill_style(if mono { "#fff" } else { C_COMMENT });
            ctx.fill_text(&shown, x, y);
            x += ctx.measure_text(&shown).width;
        } else {
            for tok in tokens(&shown) {
                ctx.font(if KEYWORDS.contains(&tok) { MONO_BOLD } else { MONO });
                ctx.fill_style(if mono { "#fff" } else { token_color(tok) });
                ctx.fill_text(tok, x, y);
                x += ctx.measure_text(tok).width;
            }
        }
        if cursor && left <= 0 {
            ctx.fill_style(if mono { "#fff" } else { C_KEY });
            ctx.fill_rect(x + 2.0, y + 2.0, 16.0, 34.0);
        }
    }
}

/// A dark editor window whose code can be typed progressively.
pub struct CodePanel {
    pub mesh: Obj,
    texture: Tex,
    lines: &'static [&'static str],
    width: u32,
    height: u32,
    /// Total number of characters (newlines count as one).
    pub total: usize,
    drawn: Option<(usize, bool)>,
}

impl CodePanel {
    /// Shows the first `k ∈ [0, 1]` of the code; `cursor` draws a block cursor after the last
    /// character.
    pub fn show(&mut self, w: &mut World, k: f64, cursor: bool, opacity: f64) {
        let chars = round(clamp01(k) * self.total as f64) as usize;
        w.mat(self.mesh).opacity = opacity;
        if self.drawn == Some((chars, cursor)) {
            return;
        }
        self.drawn = Some((chars, cursor));
        let (wf, hf) = (f64::from(self.width), f64::from(self.height));
        let mut ctx = Canvas::new(self.width, self.height);
        ctx.fill_style("rgba(8, 13, 22, 0.88)");
        ctx.begin_path();
        ctx.round_rect(2.0, 2.0, wf - 4.0, hf - 4.0, 22.0);
        ctx.fill();
        ctx.stroke_style("rgba(124, 240, 200, 0.45)");
        ctx.line_width(3.0);
        ctx.stroke();
        draw_code(&mut ctx, self.lines, chars, false, cursor);
        let texture = &mut w[self.texture];
        texture.image = ctx.image();
        texture.needs_update();
    }
}

fn height_px(lines: &[&str]) -> u32 {
    (PAD * 2.0 + lines.len() as f64 * LINE_H) as u32
}

/// A code panel `world_w` wide, drawn on a canvas `width_px` wide (not attached).
pub fn code_panel(w: &mut World, lines: &'static [&'static str], world_w: f64, width_px: u32) -> CodePanel {
    let height = height_px(lines);
    let blank = Image { width: width_px, height, data: vec![0; (width_px * height * 4) as usize] };
    let texture = w.texture(Texture { color_space: ColorSpace::Srgb, ..Texture::canvas(blank) });
    let mesh = w.mesh(
        geometry::plane_geometry(world_w, world_w * f64::from(height) / f64::from(width_px), 1, 1),
        Material { map: Some(texture), transparent: true, fog: false, depth_write: false, ..Material::mesh_basic() },
    );
    CodePanel { mesh, texture, lines, width: width_px, height, total: total_chars(lines), drawn: None }
}

/// Points sampled on the glyphs of `lines`, in the same world frame as a code panel of width
/// `world_w`.
pub fn code_cloud(lines: &[&str], count: usize, rng: &mut Rng, world_w: f64, width_px: u32) -> Vec<f32> {
    let height = height_px(lines);
    let opts = SampleOptions {
        width: width_px,
        height,
        size_x: world_w,
        size_y: world_w * f64::from(height) / f64::from(width_px),
        depth: 0.05,
    };
    sample_points(|ctx, _, _| draw_code(ctx, lines, total_chars(lines), true, false), count, rng, &opts)
}

/// Texture of a single glyph, white on transparent.
fn glyph_texture(w: &mut World, ch: &str) -> Tex {
    let mut ctx = Canvas::new(64, 96);
    ctx.font("600 84px \"JetBrains Mono\"");
    ctx.fill_style("#fff");
    ctx.text_align(Align::Center);
    ctx.text_baseline(Baseline::Middle);
    ctx.fill_text(ch, 32.0, 50.0);
    w.texture(Texture { color_space: ColorSpace::Srgb, ..Texture::canvas(ctx.image()) })
}

/// `n` ones and zeros scattered in a box.
pub struct BinaryField {
    pub group: Obj,
    zero: Obj,
    one: Obj,
    base: Vec<f32>,
    size: [f64; 3],
    z_max: f64,
}

impl BinaryField {
    /// Poses the field at time `t`: digits drift toward +z at `speed`, flip `flip` times per
    /// second, and are tinted between mint and blue. `opacity` fades the whole field.
    pub fn pose(&self, w: &mut World, t: f64, speed: f64, flip: f64, opacity: f64) {
        let [sx, sy, sz] = self.size;
        let z_max = self.z_max;
        let hidden = vec3(0.0001, 0.0001, 0.0001);
        let (mint, blue) = (Color::hex(MINT), Color::hex(BLUE));
        for (i, b) in self.base.chunks_exact(5).enumerate() {
            let [b0, b1, b2, b3, b4] = [b[0], b[1], b[2], b[3], b[4]].map(f64::from);
            let z = z_max - ((((b2 * sz + t * speed * (0.6 + b4)) % sz) + sz) % sz);
            let p = vec3((b0 - 0.5) * sx, (b1 - 0.5) * sy, z);
            let size = 0.7 + b3 * 0.9;
            let bit = hash_string(&format!("{i}-{}", floor(t * flip * (0.5 + b3) + b4 * 7.0) as i64)) & 1;
            // fade near the far end and right in front of the camera
            let depth = (z_max - z) / sz;
            let fade = (depth * 8.0).min(1.0) * ((1.0 - depth) * 3.0).min(1.0);
            let c = mint.lerp(blue, b0).scaled(0.55 * fade * opacity);
            let m = Matrix4::compose(p, Quaternion::default(), vec3(size, size, size));
            let mut small = m;
            small.scale(hidden);
            let (shown, gone) = if bit == 1 { (self.one, self.zero) } else { (self.zero, self.one) };
            w.set_matrix_at(shown, i, &m);
            w.set_matrix_at(gone, i, &small);
            w.set_color_at(self.zero, i, c);
            w.set_color_at(self.one, i, c);
        }
        w.instances_need_update(self.zero);
        w.instances_need_update(self.one);
    }
}

/// `n` ones and zeros scattered in a box 60 × 32, 90 deep, ending at z = 12.
pub fn binary_field(w: &mut World, rng: &mut Rng, n: usize) -> BinaryField {
    let group = w.group();
    let geo = w.geometry(geometry::plane_geometry(0.45, 0.68, 1, 1));
    let make = |w: &mut World, ch: &str| {
        let map = glyph_texture(w, ch);
        let material = Material {
            map: Some(map),
            transparent: true,
            depth_write: false,
            blending: Blending::Additive,
            color: 0xffffff.into(),
            ..Material::mesh_basic()
        };
        w.instanced_mesh(geo, material, n)
    };
    let zero = make(w, "0");
    let one = make(w, "1");
    w.add_all(group, &[zero, one]);
    let base = (0..n * 5).map(|_| rng.next() as f32).collect();
    BinaryField { group, zero, one, base, size: [60.0, 32.0, 90.0], z_max: 12.0 }
}
