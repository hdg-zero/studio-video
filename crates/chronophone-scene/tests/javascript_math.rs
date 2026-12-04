//! `math.rs` against values produced by the TypeScript runtime (`tests/fixtures/math.json`,
//! written by node from `packages/runtime/src/math.ts` of the 1.8.1 studio).

use chronophone_scene::math::{create_rng, create_rng_n, hash_string, random_table, smooth};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/math.json")).unwrap()
}

fn same(a: f64, b: &Value) -> bool {
    match b.as_f64() {
        Some(b) => a.to_bits() == b.to_bits(),
        None => a.is_nan() && b.is_null(),
    }
}

#[test]
fn string_seeds() {
    for (seed, v) in fixture()["strings"].as_object().unwrap() {
        assert_eq!(u64::from(hash_string(seed)), v["hash"].as_u64().unwrap(), "hash of {seed:?}");
        let mut rng = create_rng(seed);
        for (i, d) in v["draws"].as_array().unwrap().iter().enumerate() {
            assert!(same(rng.next(), d), "{seed:?} draw {i}");
        }
    }
}

#[test]
fn numeric_seeds() {
    for (seed, draws) in fixture()["numbers"].as_object().unwrap() {
        let mut rng = create_rng_n(seed.parse().unwrap());
        for (i, d) in draws.as_array().unwrap().iter().enumerate() {
            assert!(same(rng.next(), d), "{seed} draw {i}");
        }
    }
}

#[test]
fn tables_and_smooth() {
    let f = fixture();
    for (seed, values) in f["tables"].as_object().unwrap() {
        let t = random_table(37, seed);
        for (i, v) in values.as_array().unwrap().iter().enumerate() {
            assert!(same(t.get(i as i64 - 20), v), "{seed} {i}");
        }
    }
    for c in f["smooth"].as_array().unwrap() {
        let x: Vec<f64> = c.as_array().unwrap()[..3].iter().map(|v| v.as_f64().unwrap()).collect();
        assert!(same(smooth(x[0], x[1], x[2]), &c[3]), "{c}");
    }
}
