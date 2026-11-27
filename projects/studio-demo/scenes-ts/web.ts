// A globe of points on the right, with searches arcing from one point to another.
import * as THREE from 'three';
import { createRng, defineScene, makePoints, smooth } from '@studio/runtime';

const ARCS = 12;
const STEPS = 40;

export default defineScene('web', ({ group, camera, bloom }) => {
  const rng = createRng('web-globe');
  const on = (): THREE.Vector3 => {
    const y = rng() * 2 - 1;
    const a = rng() * Math.PI * 2;
    const r = Math.sqrt(1 - y * y);
    return new THREE.Vector3(r * Math.cos(a), y, r * Math.sin(a)).multiplyScalar(5);
  };
  const globe = new THREE.Group();
  globe.position.set(6, 1.4, 0);
  group.add(globe);
  const cloud = new Float32Array(9000);
  for (let i = 0; i < 3000; i++) on().toArray(cloud, i * 3);
  globe.add(makePoints(cloud, 0x8fbaff, 0.13, 0.95));
  const arcs = Array.from({ length: ARCS }, () => {
    const a = on();
    const b = on();
    const pts = Array.from({ length: STEPS + 1 }, (_, i) => {
      const k = i / STEPS;
      return a.clone().lerp(b, k).normalize().multiplyScalar(5 + 1.4 * Math.sin(k * Math.PI));
    });
    const line = new THREE.Line(
      new THREE.BufferGeometry().setFromPoints(pts),
      new THREE.LineBasicMaterial({ color: 0xffb35c, transparent: true, opacity: 0.9 }),
    );
    globe.add(line);
    return { line, at: rng() * 4.5 };
  });
  return ({ u, len }) => {
    globe.rotation.y = u * 0.14;
    for (const { line, at } of arcs) line.geometry.setDrawRange(0, Math.round(smooth(at, at + 0.9, u) * (STEPS + 1)));
    camera.position.set(0, 0, 24 - 1.5 * smooth(0, len, u));
    camera.lookAt(0, 0, 0);
    bloom.strength = 0.8;
  };
});
