//! Capsule validation against the TypeScript oracle: same errors, same normalised capsule.

use chronophone_core::{capsule, json};
use serde_json::Value;

#[test]
fn every_oracle_case_matches() {
    let cases: serde_json::Map<String, Value> =
        serde_json::from_str(include_str!("fixtures/validation.json")).expect("fixtures");
    let mut failures = Vec::new();
    for (name, case) in &cases {
        let got = capsule::parse_capsule(&case["capsule"], "<dir>/capsule.json");
        let (want_err, want_out) = (case["error"].as_str(), case["output"].as_str());
        match (got, want_err) {
            (Err(e), Some(w)) if e.to_string() == w => {}
            (Ok(c), None) => {
                let out = json::stringify(&c.to_value());
                if Some(out.as_str()) != want_out {
                    failures.push(format!("{name}: output\n  got  {out}\n  want {}", want_out.unwrap_or("")));
                }
            }
            (got, _) => failures.push(format!(
                "{name}:\n  got  {:?}\n  want {want_err:?}",
                got.map(|_| "OK").map_err(|e| e.to_string())
            )),
        }
    }
    assert!(failures.is_empty(), "{} of {} cases differ:\n{}", failures.len(), cases.len(), failures.join("\n"));
}

/// Fields of version 2 that the TypeScript studio does not know (ADR 0025, `docs/parity-backlog.md`).
const ADDED_FIELDS: [(&str, &str); 6] = [
    ("format", "container"),
    ("timing", "dips"),
    ("timing", "clock"),
    ("subtitles", "burn"),
    ("subtitles", "srt"),
    ("subtitles", "track"),
];
/// Kinds of shot of version 2 that the TypeScript studio does not know.
const ADDED_SHOTS: [&str; 2] = ["gradient", "pattern"];

/// The schema without the additions of version 2: what the TypeScript studio describes.
fn without_additions(mut schema: Value) -> Value {
    let props = &mut schema["properties"];
    for (block, field) in ADDED_FIELDS {
        let removed = props[block]["properties"].as_object_mut().and_then(|p| p.shift_remove(field));
        assert!(removed.is_some(), "{block}.{field} absent du schéma");
    }
    let shots = props["segments"]["items"]["properties"]["visual"]["oneOf"].as_array_mut().expect("shots");
    let before = shots.len();
    shots.retain(|s| !ADDED_SHOTS.iter().any(|k| s["properties"]["type"]["const"] == *k));
    assert_eq!(before - shots.len(), ADDED_SHOTS.len(), "plans ajoutés absents du schéma");
    schema
}

#[test]
fn json_schema_matches_the_oracle_file() {
    let want = include_str!("fixtures/capsule.schema.json");
    let got = format!("{}\n", json::stringify_pretty(&without_additions(capsule::json_schema()), 2));
    assert_eq!(got, want);
}
