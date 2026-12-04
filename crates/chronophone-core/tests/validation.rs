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

#[test]
fn json_schema_matches_the_oracle_file() {
    let want = include_str!("fixtures/capsule.schema.json");
    let got = format!("{}\n", json::stringify_pretty(&capsule::json_schema(), 2));
    assert_eq!(got, want);
}
