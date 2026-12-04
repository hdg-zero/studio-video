//! Differential tests against the TypeScript implementation, called in a subprocess: random
//! capsules → same validation errors, same normalised capsule, same `timeline.json` bytes.
//!
//! Needs a TypeScript studio with its `node_modules`: `STUDIO_ORACLE_HOME=/path/to/studio`.
//! Skipped (and says so) without it. Deterministic: the generator is seeded.

use chronophone_core::{capsule, json as sjson, timeline};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// xorshift64*: small, seeded, good enough to explore inputs.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn float(&mut self, max: f64) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 * max
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len() as u64) as usize]
    }
}

const WORDS: &[&str] =
    &["Bonjour", "été", "😀", "l'œuvre", "1 000", "<b>gras</b>", "\"cité\"", "tab\t", "\n", "ﬁn", "x"];

fn text(r: &mut Rng, min: u64) -> String {
    (0..min + r.below(12)).map(|_| r.pick(WORDS)).collect::<Vec<_>>().join(" ")
}

/// A number that is sometimes "nice", sometimes awkward for rounding and formatting.
fn number(r: &mut Rng, max: f64) -> Value {
    match r.below(6) {
        0 => json!(r.below(max as u64 + 1)),
        1 => json!((r.float(max) * 10.0).round() / 10.0),
        2 => json!(r.float(max)),
        3 => json!(-r.float(2.0)),
        4 => json!(0.0005 + r.below(20) as f64 * 0.001),
        _ => json!((r.float(max) * 1000.0).round() / 1000.0 + 0.0005),
    }
}

fn visual(r: &mut Rng) -> Value {
    match r.below(9) {
        0 => {
            json!({ "type": "image", "src": r.pick(&["a.jpg", "", "../x.png", "sous/b.png"]), "focus": [r.float(1.2), 0.5] })
        }
        1 => json!({ "type": "video", "src": "v.mp4", "start": number(r, 4.0), "loop": r.chance(50) }),
        2 => json!({ "type": "title", "text": text(r, 0) }),
        3 => json!({ "type": "quote", "text": text(r, 1), "author": "A" }),
        4 => json!({ "type": "stat", "value": number(r, 1e6), "decimals": r.below(6) }),
        5 => json!({ "type": "list", "items": (0..r.below(9)).map(|_| text(r, 0)).collect::<Vec<_>>() }),
        6 => {
            json!({ "type": "chart", "data": (0..=r.below(13)).map(|i| json!({ "label": i.to_string(), "value": number(r, 100.0) })).collect::<Vec<_>>() })
        }
        7 => json!({ "type": "dates", "events": [{ "date": "1789", "text": text(r, 1) }] }),
        _ => json!({ "type": r.pick(&["map", "IMAGE"]) }),
    }
}

fn capsule_case(r: &mut Rng) -> (Value, Vec<Option<f64>>) {
    let n = 1 + r.below(10);
    let mut segments = Vec::new();
    let mut durs = Vec::new();
    for i in 0..n {
        let id = match r.below(100) {
            0..3 => "credits".to_owned(),
            3..6 => "Bad".to_owned(),
            _ => format!("s{i}"),
        };
        let mut s = json!({ "id": id, "text": text(r, 1) });
        if r.chance(50) {
            s["mood"] = r.pick(&["calm", "pulse", "finale", "intro", "joyeux"]).into();
        }
        if r.chance(30) {
            s["visual"] = visual(r);
        }
        if r.chance(20) {
            s["label"] = text(r, 0).into();
        }
        segments.push(s);
        durs.push(r.chance(60).then(|| match number(r, 20.0) {
            Value::Number(x) => x.as_f64().unwrap().abs(),
            _ => 1.0,
        }));
    }
    let mut c = json!({ "title": text(r, 1), "segments": segments });
    if r.chance(60) {
        let mut t = serde_json::Map::new();
        for k in ["introLead", "lead", "tail", "outroTail", "credits", "readingSpeed"] {
            if r.chance(50) {
                t.insert(k.into(), number(r, 10.0));
            }
        }
        c["timing"] = Value::Object(t);
    }
    if r.chance(20) {
        c["format"] = json!({ "width": r.pick(&["1080", "1920"]).parse::<u32>().unwrap() + u32::from(r.chance(10)), "fps": 1 + r.below(130) });
    }
    (c, durs)
}

const ORACLE_ENTRY: &str = r"
import { parseCapsule } from 'CONFIG';
import { buildTimeline, estimateDuration } from 'TIMELINE';
process.stdin.setEncoding('utf8'); // chunks split multi-byte characters otherwise
let input = '';
process.stdin.on('data', (d) => (input += d));
process.stdin.on('end', () => {
  const out = JSON.parse(input).map(([raw, durs]) => {
    try {
      const c = parseCapsule(raw, 'capsule.json');
      const timed = c.segments.map((s, i) => ({ ...s, dur: durs[i] ?? estimateDuration(s.text, c.timing.readingSpeed) }));
      return { capsule: JSON.stringify(c), timeline: JSON.stringify(buildTimeline(timed, c.timing), null, 1) };
    } catch (e) {
      return { error: e.message };
    }
  });
  process.stdout.write(JSON.stringify(out));
});
";

#[test]
fn random_capsules_match_the_typescript_studio() {
    let Some(oracle) = std::env::var_os("STUDIO_ORACLE_HOME").map(PathBuf::from) else {
        eprintln!("differential test skipped: set STUDIO_ORACLE_HOME to a TypeScript studio with node_modules");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let core = oracle.join("packages/cli/src/core");
    let entry = ORACLE_ENTRY
        .replace("CONFIG", &core.join("config.ts").to_string_lossy())
        .replace("TIMELINE", &core.join("timeline.ts").to_string_lossy());
    std::fs::write(tmp.path().join("entry.ts"), entry).unwrap();
    let bundle = tmp.path().join("oracle.mjs");
    let st = Command::new(oracle.join("node_modules/.bin/esbuild"))
        .args([
            tmp.path().join("entry.ts").to_string_lossy().as_ref(),
            "--bundle",
            "--platform=node",
            "--format=esm",
            "--log-level=error",
        ])
        .arg(format!("--outfile={}", bundle.to_string_lossy()))
        .current_dir(&oracle)
        .status()
        .unwrap();
    assert!(st.success(), "esbuild");

    let mut r = Rng(0x5eed_cafe_f00d_0001);
    let cases: Vec<(Value, Vec<Option<f64>>)> = (0..3000).map(|_| capsule_case(&mut r)).collect();
    let input = sjson::stringify(&Value::Array(
        cases.iter().map(|(c, d)| json!([c, d.iter().map(|x| x.map(sjson::num)).collect::<Vec<_>>()])).collect(),
    ));
    let mut child = Command::new("node").arg(&bundle).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let want: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap();

    let mut failures = Vec::new();
    let mut valid = 0;
    for (i, ((raw, durs), want)) in cases.iter().zip(&want).enumerate() {
        let got = match capsule::parse_capsule(raw, "capsule.json") {
            Err(e) => json!({ "error": e.to_string() }),
            Ok(c) => {
                valid += 1;
                let timed: Vec<_> = c
                    .segments
                    .iter()
                    .zip(durs)
                    .map(|(s, d)| {
                        (s.clone(), d.unwrap_or_else(|| timeline::estimate_duration(&s.text, c.timing.reading_speed)))
                    })
                    .collect();
                let tl = timeline::build_timeline(&timed, &c.timing);
                json!({ "capsule": sjson::stringify(&c.to_value()), "timeline": sjson::stringify_pretty(&tl.to_value(), 1) })
            }
        };
        if &got != want {
            failures.push(format!("case {i}: {}\n  got  {got}\n  want {want}", sjson::stringify(raw)));
        }
    }
    assert!(valid > 500, "the generator should produce enough valid capsules ({valid})");
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(5)].join("\n")
    );
    eprintln!("{} random capsules ({valid} valid): identical", cases.len());
}
