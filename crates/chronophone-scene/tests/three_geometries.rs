//! Geometries against three.js r160 (`tests/fixtures/geometries.json`, written by node with the
//! TypeScript studio's `three`): same vertices, normals, uvs, index and groups, bit for bit
//! (JSON does not keep the sign of zero: -0 and 0 compare equal).

#![allow(clippy::unreadable_literal)]

use chronophone_scene::curves::{CatmullRomCurve3, Curve, CurveType, Path, QuadraticBezierCurve3, Shape};
use chronophone_scene::geometry::{self as g, BufferGeometry};
use chronophone_scene::js::{PI, cos, sin};
use chronophone_scene::math3d::{Color, Vector2, Vector3, vec3};
use serde_json::Value;

fn floats(v: &Value) -> Option<Vec<f32>> {
    v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap() as f32).collect())
}

fn check(name: &str, ours: &BufferGeometry, theirs: &Value) {
    let cmp = |what: &str, a: Option<&[f32]>, b: Option<Vec<f32>>| {
        assert_eq!(a.map(<[f32]>::len), b.as_ref().map(Vec::len), "{name}: {what} length");
        if let (Some(a), Some(b)) = (a, b)
            && let Some(i) = a.iter().zip(&b).position(|(x, y)| x.to_bits() != y.to_bits() && !(*x == 0.0 && *y == 0.0))
        {
            panic!("{name}: {what}[{i}] = {} instead of {}", a[i], b[i]);
        }
    };
    cmp("position", Some(&ours.position.array), floats(&theirs["position"]));
    cmp("normal", ours.normal.as_ref().map(|a| a.array.as_slice()), floats(&theirs["normal"]));
    cmp("uv", ours.uv.as_ref().map(|a| a.array.as_slice()), floats(&theirs["uv"]));
    if theirs.get("color").is_some() {
        cmp("color", ours.color.as_ref().map(|a| a.array.as_slice()), floats(&theirs["color"]));
    }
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

#[test]
fn same_as_three_shapes_curves_and_transforms() {
    let f: Value = serde_json::from_str(include_str!("fixtures/geometries-2.json")).unwrap();
    let mut body = Shape::new();
    body.move_to(-0.17, 0.0)
        .line_to(0.17, 0.0)
        .line_to(0.21, 0.5)
        .quadratic_curve_to(0.0, 0.6, -0.21, 0.5)
        .close_path();
    let mut head = Shape::new();
    head.absarc(0.0, 0.7, 0.12, 0.0, PI * 2.0, false);
    let mut holed = Shape::new();
    holed
        .move_to(-1.0, -1.0)
        .line_to(1.0, -1.0)
        .bezier_curve_to(1.4, -0.3, 1.4, 0.3, 1.0, 1.0)
        .line_to(-1.0, 1.0)
        .close_path();
    let mut hole = Path::new();
    hole.absellipse(0.1, 0.0, 0.4, 0.3, 0.0, PI * 2.0, true, 0.3);
    holed.holes.push(hole);
    let star: Vec<Vector2> = (0..120)
        .map(|i| {
            let a = f64::from(i) / 120.0 * PI * 2.0;
            let r = if i % 2 == 1 { 1.0 } else { 0.55 + 0.1 * sin(f64::from(i)) };
            Vector2::new(cos(a) * r, sin(a) * r)
        })
        .collect();
    let curve = CatmullRomCurve3::new(vec![
        vec3(0.0, 0.0, 0.0),
        vec3(1.3, 0.4, -0.2),
        vec3(2.1, -0.3, 0.6),
        vec3(3.0, 0.2, 1.0),
    ]);
    let mut lp = CatmullRomCurve3::new(vec![
        vec3(1.0, 0.0, 0.0),
        vec3(0.0, 1.0, 0.5),
        vec3(-1.0, 0.0, 0.0),
        vec3(0.0, -1.0, -0.5),
    ]);
    lp.closed = true;
    lp.curve_type = CurveType::CatmullRom;
    lp.tension = 0.3;
    let bezier = QuadraticBezierCurve3 { v0: vec3(-1.0, -1.0, 0.0), v1: vec3(-1.0, 1.0, 0.0), v2: vec3(1.0, 1.0, 0.0) };
    let mut cone = g::cone_geometry(0.5, 1.0, 24, 1, true);
    cone.translate(0.0, -0.5, 0.0).rotate_x(-PI / 2.0);
    let mut ring = g::ring_geometry(3.0, 4.2, 96, 1, 0.0, PI * 2.0);
    ring.rotate_x(-PI / 2.0);
    let mut scaled = g::box_geometry(1.0, 1.0, 1.0, 1, 1, 1);
    scaled.scale(2.0, 0.5, 3.0).rotate_y(0.3).rotate_z(-1.1);
    let points = |p: Vec<Vector3>| BufferGeometry::from_points(&p);
    let cases: Vec<(&str, BufferGeometry)> = vec![
        ("silhouette", g::shape_geometry(&[body, head], 6)),
        ("holed", g::shape_geometry_one(&holed, 12)),
        ("star", g::shape_geometry_one(&Shape::from_points(&star), 12)),
        ("curve points", points(curve.get_points(9))),
        ("curve spaced", points(curve.get_spaced_points(7))),
        ("tube", g::tube_geometry(&curve, 16, 0.05, 6, false)),
        ("tube closed", g::tube_geometry(&lp, 24, 0.2, 5, true)),
        ("bezier tube", g::tube_geometry(&bezier, 10, 0.3, 4, false)),
        ("torus", g::torus_geometry(1.0, 0.4, 12, 48, PI * 2.0)),
        ("torus knot", g::torus_knot_geometry(0.9, 0.28, 160, 16, 2.0, 3.0)),
        ("octahedron", g::octahedron_geometry(1.2, 2)),
        ("edges plane", g::edges_geometry(&g::plane_geometry(8.12, 4.62, 1, 1), 1.0)),
        ("edges cylinder", g::edges_geometry(&g::cylinder_geometry(1.0, 1.0, 2.0, 12, 1), 20.0)),
        ("grid", g::grid_helper_geometry(40.0, 40, Color::hex(0x1d3a44), Color::hex(0x111a26))),
        ("cone moved", cone),
        ("ring flat", ring),
        ("box scaled", scaled),
    ];
    assert_eq!(cases.len(), f.as_object().unwrap().len());
    for (name, geo) in &cases {
        check(name, geo, &f[*name]);
    }
}
