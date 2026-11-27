//! Geometries against three.js r160 (`tests/fixtures/geometries.json`, written by node with the
//! TypeScript studio's `three`): same vertices, normals, uvs, index and groups, bit for bit
//! (JSON does not keep the sign of zero: -0 and 0 compare equal).

use serde_json::Value;
use studio_scene::geometry::{self as g, BufferGeometry};
use studio_scene::js::PI;

fn floats(v: &Value) -> Option<Vec<f32>> {
    v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap() as f32).collect())
}

fn check(name: &str, ours: &BufferGeometry, theirs: &Value) {
    let cmp = |what: &str, a: Option<&[f32]>, b: Option<Vec<f32>>| {
        assert_eq!(a.map(<[f32]>::len), b.as_ref().map(Vec::len), "{name}: {what} length");
        if let (Some(a), Some(b)) = (a, b) {
            if let Some(i) = a.iter().zip(&b).position(|(x, y)| x.to_bits() != y.to_bits() && !(*x == 0.0 && *y == 0.0)) {
                panic!("{name}: {what}[{i}] = {} instead of {}", a[i], b[i]);
            }
        }
    };
    cmp("position", Some(&ours.position.array), floats(&theirs["position"]));
    cmp("normal", ours.normal.as_ref().map(|a| a.array.as_slice()), floats(&theirs["normal"]));
    cmp("uv", ours.uv.as_ref().map(|a| a.array.as_slice()), floats(&theirs["uv"]));
    let index: Option<Vec<u32>> =
        theirs["index"].as_array().map(|a| a.iter().map(|x| x.as_u64().unwrap() as u32).collect());
    assert_eq!(ours.index, index, "{name}: index");
    let groups: Vec<(usize, usize, usize)> = theirs["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x[0].as_u64().unwrap() as usize, x[1].as_u64().unwrap() as usize, x[2].as_u64().unwrap() as usize))
        .collect();
    let ours_groups: Vec<_> = ours.groups.iter().map(|x| (x.start, x.count, x.material_index)).collect();
    assert_eq!(ours_groups, groups, "{name}: groups");
}

#[test]
fn same_as_three() {
    let f: Value = serde_json::from_str(include_str!("fixtures/geometries.json")).unwrap();
    let cases: Vec<(&str, BufferGeometry)> = vec![
        ("box 1 1 1", g::box_geometry(1.0, 1.0, 1.0, 1, 1, 1)),
        ("box 0.24 1 0.24", g::box_geometry(0.24, 1.0, 0.24, 1, 1, 1)),
        ("box 3 2.5 7 2 3 4", g::box_geometry(3.0, 2.5, 7.0, 2, 3, 4)),
        ("plane 4 3 3 2", g::plane_geometry(4.0, 3.0, 3, 2)),
        ("sphere 1 32 16", g::sphere_geometry(1.0, 32, 16)),
        ("sphere 0.3 12 8", g::sphere_geometry(0.3, 12, 8)),
        ("sphere part", g::sphere_geometry_full(2.0, 10, 6, 0.3, 4.0, 0.2, 1.5)),
        ("cylinder 1 1 1 32 1", g::cylinder_geometry(1.0, 1.0, 1.0, 32, 1)),
        ("cylinder 0.4 0.7 3.3 10 4", g::cylinder_geometry(0.4, 0.7, 3.3, 10, 4)),
        ("cylinder open part", g::cylinder_geometry_full(1.2, 0.2, 2.0, 7, 2, true, 0.5, 3.0)),
        ("cone 0.5 2 16 1", g::cone_geometry(0.5, 2.0, 16, 1, false)),
        ("circle 1.5 24", g::circle_geometry(1.5, 24, 0.0, PI * 2.0)),
        ("circle part", g::circle_geometry(0.7, 5, 0.4, 2.2)),
        ("ring 0.5 1 32 1", g::ring_geometry(0.5, 1.0, 32, 1, 0.0, PI * 2.0)),
        ("ring 2 2.6 48 3 part", g::ring_geometry(2.0, 2.6, 48, 3, 0.1, 5.0)),
        ("ico 1 0", g::icosahedron_geometry(1.0, 0)),
        ("ico 2.5 1", g::icosahedron_geometry(2.5, 1)),
        ("ico 0.8 3", g::icosahedron_geometry(0.8, 3)),
    ];
    assert_eq!(cases.len(), f.as_object().unwrap().len());
    for (name, geo) in &cases {
        check(name, geo, &f[*name]);
    }
}
