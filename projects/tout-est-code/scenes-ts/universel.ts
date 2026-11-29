// One universal machine: a core of code sends streams of particles to a sound, an image, a text
// and another program, which light up one after the other.
import * as THREE from 'three';
import { defineScene, lerp, makePoints, smooth, textSprite } from '@studio/runtime';
import { BLUE, MINT, PINK, WARM } from './shared.js';

const TARGETS: { label: string; color: number; angle: number }[] = [
  { label: 'son', color: WARM, angle: 2.4 },
  { label: 'image', color: BLUE, angle: 0.75 },
  { label: 'texte', color: PINK, angle: -0.75 },
  { label: 'programme', color: MINT, angle: -2.4 },
];
const PER = 260;
const R = 4.2;

export default defineScene('universel', ({ group, camera, bloom, fog, rng }) => {
  const center = new THREE.Vector3(2.6, -0.2, 0);
  const core = new THREE.Mesh(
    new THREE.IcosahedronGeometry(1.1, 1),
    new THREE.MeshBasicMaterial({ color: MINT, wireframe: true, transparent: true, opacity: 0.7 }),
  );
  core.position.copy(center);
  group.add(core);
  const coreGlow = makePoints(new Float32Array([center.x, center.y, center.z]), MINT, 4, 0.5);
  group.add(coreGlow);
  const brace = textSprite('{ }', { font: '600 64px "JetBrains Mono"', color: '#e9fff8', scale: 0.8 });
  brace.position.copy(center);
  group.add(brace);

  const ends = TARGETS.map((tg) => new THREE.Vector3(center.x + Math.cos(tg.angle) * R, center.y + Math.sin(tg.angle) * R * 0.62, 0));
  const labels = TARGETS.map((tg, i) => {
    const s = textSprite(tg.label, {
      font: '600 64px "Space Grotesk"',
      color: `#${new THREE.Color(tg.color).getHexString()}`,
      scale: 0.75,
    });
    s.position.copy(ends[i] ?? center);
    group.add(s);
    return s;
  });
  const streams = TARGETS.map((tg) => {
    const pos = new Float32Array(PER * 3);
    const pts = makePoints(pos, tg.color, 0.11, 0.9);
    group.add(pts);
    return { pos, pts, seed: Float32Array.from({ length: PER * 2 }, () => rng()) };
  });
  const ctrl = new THREE.Vector3();
  const p = new THREE.Vector3();
  return ({ u, len, t, voiceAt }) => {
    core.rotation.set(t * 0.2, t * 0.3, 0);
    TARGETS.forEach((_, i) => {
      const start = voiceAt + 9 + i * 1.6;
      const on = smooth(start, start + 1, u);
      const label = labels[i];
      if (label) label.material.opacity = on;
      const end = ends[i] ?? center;
      ctrl.copy(center).lerp(end, 0.5).add(new THREE.Vector3(0, 0, 2.2));
      const st = streams[i];
      if (!st) return;
      for (let j = 0; j < PER; j++) {
        const f = ((t * 0.35 + (st.seed[j * 2] ?? 0)) % 1) * 0.92;
        const w = ((st.seed[j * 2 + 1] ?? 0) - 0.5) * 0.4;
        const a = 1 - f;
        p.set(
          a * a * center.x + 2 * a * f * ctrl.x + f * f * end.x,
          a * a * center.y + 2 * a * f * (ctrl.y + w) + f * f * end.y,
          a * a * center.z + 2 * a * f * (ctrl.z + w) + f * f * end.z,
        );
        st.pos.set([p.x, p.y, p.z], j * 3);
      }
      st.pts.geometry.getAttribute('position').needsUpdate = true;
      st.pts.material.opacity = 0.9 * on;
    });
    const k = smooth(0, len, u);
    const a = lerp(0.35, -0.3, k);
    camera.position.set(center.x - 0.8 + Math.sin(a) * 12, lerp(1.5, 0.4, k), Math.cos(a) * 12);
    camera.lookAt(center.x - 0.8, center.y, 0);
    fog.density = 0.006;
    bloom.strength = 0.75;
  };
});
