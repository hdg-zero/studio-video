//! Compares the rasteriser with Chromium on the cases of `fixtures/canvas-cases.json`
//! (oracle images made by `fixtures/canvas-oracle.mjs`). Anti-aliasing and glyph rendering differ
//! by design between two rasterisers (Skia's glyph masks get a contrast boost that makes text
//! about 1 % heavier at the edges); the thresholds bound what a viewer could notice, and the
//! opaque masks (what `samplePoints` reads) must match on 99 % of the pixels at least.

use chronophone_scene_abi::canvas::{Align, Baseline, Command, Composite, Paint};
use serde_json::Value;

fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("a number")
}

fn arr<const N: usize>(a: &[Value]) -> [f64; N] {
    std::array::from_fn(|i| f(&a[i]))
}

fn stops(v: &Value) -> Vec<(f64, String)> {
    v.as_array().unwrap().iter().map(|s| (f(&s[0]), s[1].as_str().unwrap().to_owned())).collect()
}

fn command(call: &[Value]) -> Command {
    let name = call[0].as_str().unwrap();
    let a = &call[1..];
    let s = |i: usize| a[i].as_str().unwrap().to_owned();
    match name {
        "fillStyle" => Command::FillStyle(Paint::Color(s(0))),
        "strokeStyle" => Command::StrokeStyle(Paint::Color(s(0))),
        "radial" => Command::FillStyle(Paint::Radial { circles: arr(a[0].as_array().unwrap()), stops: stops(&a[1]) }),
        "linear" => Command::FillStyle(Paint::Linear { points: arr(a[0].as_array().unwrap()), stops: stops(&a[1]) }),
        "lineWidth" => Command::LineWidth(f(&a[0])),
        "globalAlpha" => Command::GlobalAlpha(f(&a[0])),
        "globalCompositeOperation" => Command::CompositeOperation(match a[0].as_str().unwrap() {
            "destination-out" => Composite::DestinationOut,
            _ => Composite::SourceOver,
        }),
        "font" => Command::Font(s(0)),
        "textBaseline" => Command::TextBaseline(match a[0].as_str().unwrap() {
            "middle" => Baseline::Middle,
            "top" => Baseline::Top,
            "bottom" => Baseline::Bottom,
            _ => Baseline::Alphabetic,
        }),
        "textAlign" => Command::TextAlign(match a[0].as_str().unwrap() {
            "center" => Align::Center,
            "right" => Align::Right,
            _ => Align::Start,
        }),
        "fillRect" => Command::FillRect(arr(a)),
        "strokeRect" => Command::StrokeRect(arr(a)),
        "clearRect" => Command::ClearRect(arr(a)),
        "beginPath" => Command::BeginPath,
        "moveTo" => Command::MoveTo(arr(a)),
        "lineTo" => Command::LineTo(arr(a)),
        "closePath" => Command::ClosePath,
        "fill" => Command::Fill,
        "stroke" => Command::Stroke,
        "roundRect" => Command::RoundRect(arr(a)),
        "arc" => Command::Arc(arr(a), a[5].as_bool().unwrap()),
        "fillText" => Command::FillText(s(0), [f(&a[1]), f(&a[2])]),
        "save" => Command::Save,
        "restore" => Command::Restore,
        "translate" => Command::Translate(arr(a)),
        "rotate" => Command::Rotate(f(&a[0])),
        "scale" => Command::Scale(arr(a)),
        other => panic!("unknown call {other}"),
    }
}

fn decode_png(path: &std::path::Path) -> Vec<u8> {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf.truncate(info.buffer_size());
    buf
}

/// Mean absolute difference of premultiplied channels (0–255), share of pixels differing by
/// more than 64 on a channel, share of pixels whose opacity is on different sides of 128.
fn compare(a: &[u8], b: &[u8]) -> (f64, f64, f64) {
    let (mut sum, mut big, mut mask) = (0.0, 0usize, 0usize);
    let n = a.len() / 4;
    for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let pre = |c: &[u8], i: usize| if i == 3 { f64::from(c[3]) } else { f64::from(c[i]) * f64::from(c[3]) / 255.0 };
        let d: Vec<f64> = (0..4).map(|i| (pre(p, i) - pre(q, i)).abs()).collect();
        sum += d.iter().sum::<f64>() / 4.0;
        big += usize::from(d.iter().any(|&x| x > 64.0));
        mask += usize::from((p[3] > 128) != (q[3] > 128));
    }
    (sum / n as f64, big as f64 / n as f64, mask as f64 / n as f64)
}

#[test]
fn rasterises_like_chromium() {
    let spec: Value =
        serde_json::from_str(&std::fs::read_to_string(fixtures().join("canvas-cases.json")).unwrap()).unwrap();
    let mut failures = Vec::new();
    for case in spec["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let (w, h) = (case["width"].as_u64().unwrap() as u32, case["height"].as_u64().unwrap() as u32);
        let commands: Vec<Command> =
            case["calls"].as_array().unwrap().iter().map(|c| command(c.as_array().unwrap())).collect();
        let ours = chronophone_canvas2d::render(w, h, &commands).unwrap();
        let oracle = decode_png(&fixtures().join(format!("oracle/{name}.png")));
        if let Ok(dir) = std::env::var("CANVAS2D_DUMP") {
            let file = std::fs::File::create(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.write_header().unwrap().write_image_data(&ours).unwrap();
        }
        let (mean, big, mask) = compare(&ours, &oracle);
        println!("{name:12} mean {mean:.3}  >64: {:.3}%  mask: {:.3}%", big * 100.0, mask * 100.0);
        if mean > 1.0 || big > 0.005 || mask > 0.01 {
            failures.push(name.to_owned());
        }
    }
    assert!(failures.is_empty(), "differs from Chromium: {failures:?}");
}

#[test]
fn measures_like_chromium() {
    let spec: Value =
        serde_json::from_str(&std::fs::read_to_string(fixtures().join("canvas-cases.json")).unwrap()).unwrap();
    let widths: Vec<f64> =
        serde_json::from_str(&std::fs::read_to_string(fixtures().join("oracle/measure.json")).unwrap()).unwrap();
    for (m, expected) in spec["measure"].as_array().unwrap().iter().zip(widths) {
        let (font, text) = (m[0].as_str().unwrap(), m[1].as_str().unwrap());
        let ours = chronophone_canvas2d::measure_text(font, text);
        println!("{font:30} {text:22} chromium {expected:9.4}  ours {ours:9.4}");
        // `sans-serif` is a system font in a browser; the studio maps it to Space Grotesk
        if !font.contains("sans-serif") {
            assert!((ours - expected).abs() < 0.05, "{font} {text}: {ours} vs {expected}");
        }
    }
}
