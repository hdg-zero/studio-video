// Writes geometries-2.json: the reference geometries of three.js r160 for tests/three_geometries.rs.
// Run from a checkout of the TypeScript studio (its node_modules has three r160):
//   node <this file> > geometries-2.json
import * as THREE from 'three';

const out = {};
const put = (name, g) => {
  const a = (k) => (g.attributes[k] ? Array.from(g.attributes[k].array) : null);
  out[name] = {
    position: a('position'),
    normal: a('normal'),
    uv: a('uv'),
    color: a('color'),
    index: g.index ? Array.from(g.index.array) : null,
    groups: g.groups.map((x) => [x.start, x.count, x.materialIndex ?? 0]),
  };
};

// panoptique's silhouette
const body = new THREE.Shape();
body.moveTo(-0.17, 0);
body.lineTo(0.17, 0);
body.lineTo(0.21, 0.5);
body.quadraticCurveTo(0, 0.6, -0.21, 0.5);
body.closePath();
const head = new THREE.Shape();
head.absarc(0, 0.7, 0.12, 0, Math.PI * 2, false);
put('silhouette', new THREE.ShapeGeometry([body, head], 6));

// a square with a round hole, a cubic, an ellipse arc and 120 points (earcut's z-order path)
const holed = new THREE.Shape();
holed.moveTo(-1, -1);
holed.lineTo(1, -1);
holed.bezierCurveTo(1.4, -0.3, 1.4, 0.3, 1, 1);
holed.lineTo(-1, 1);
holed.closePath();
const hole = new THREE.Path();
hole.absellipse(0.1, 0, 0.4, 0.3, 0, Math.PI * 2, true, 0.3);
holed.holes.push(hole);
put('holed', new THREE.ShapeGeometry(holed, 12));
const star = new THREE.Shape(
  Array.from({ length: 120 }, (_, i) => {
    const a = (i / 120) * Math.PI * 2;
    const r = i % 2 ? 1 : 0.55 + 0.1 * Math.sin(i);
    return new THREE.Vector2(Math.cos(a) * r, Math.sin(a) * r);
  }),
);
put('star', new THREE.ShapeGeometry(star));

// cerveau-memoire's wobbly links and tubes
const curve = new THREE.CatmullRomCurve3([
  new THREE.Vector3(0, 0, 0),
  new THREE.Vector3(1.3, 0.4, -0.2),
  new THREE.Vector3(2.1, -0.3, 0.6),
  new THREE.Vector3(3, 0.2, 1),
]);
put('curve points', new THREE.BufferGeometry().setFromPoints(curve.getPoints(9)));
put('curve spaced', new THREE.BufferGeometry().setFromPoints(curve.getSpacedPoints(7)));
put('tube', new THREE.TubeGeometry(curve, 16, 0.05, 6));
const loop = new THREE.CatmullRomCurve3(
  [new THREE.Vector3(1, 0, 0), new THREE.Vector3(0, 1, 0.5), new THREE.Vector3(-1, 0, 0), new THREE.Vector3(0, -1, -0.5)],
  true,
  'catmullrom',
  0.3,
);
put('tube closed', new THREE.TubeGeometry(loop, 24, 0.2, 5, true));
put('bezier tube', new THREE.TubeGeometry(undefined, 10, 0.3, 4));

put('torus', new THREE.TorusGeometry(1, 0.4, 12, 48));
put('torus knot', new THREE.TorusKnotGeometry(0.9, 0.28, 160, 16, 2, 3));
put('octahedron', new THREE.OctahedronGeometry(1.2, 2));
put('edges plane', new THREE.EdgesGeometry(new THREE.PlaneGeometry(8.12, 4.62)));
put('edges cylinder', new THREE.EdgesGeometry(new THREE.CylinderGeometry(1, 1, 2, 12), 20));
const grid = new THREE.GridHelper(40, 40, 0x1d3a44, 0x111a26);
put('grid', grid.geometry);

// panoptique's transforms
const cone = new THREE.ConeGeometry(0.5, 1, 24, 1, true);
cone.translate(0, -0.5, 0);
cone.rotateX(-Math.PI / 2);
put('cone moved', cone);
put('ring flat', new THREE.RingGeometry(3, 4.2, 96, 1).rotateX(-Math.PI / 2));
put('box scaled', new THREE.BoxGeometry(1, 1, 1).scale(2, 0.5, 3).rotateY(0.3).rotateZ(-1.1));

process.stdout.write(JSON.stringify(out));
