// The camera faces the very code of this scene; its glyphs come loose as points and gather into a
// turning sphere of light: what you are watching is that code, computed.
import { clamp, defineScene, lerp, makePoints, smooth } from '@studio/runtime';
import { codeCloud, codePanel, MINT } from './shared.js';

const CODE = [
  "export default defineScene('miroir', (ctx) => {",
  '  const panel = codePanel(CODE, 7);',
  '  const cloud = codeCloud(CODE, N, rng);',
  '  return ({ u, len, t }) => {',
  '    const k = smooth(4, 10, u);',
  '    morph(cloud, sphere, k);',
  '    camera.lookAt(0, 0, 0);',
  '  };',
  '});',
];
const N = 5000;
const W = 7.4;

export default defineScene('miroir', ({ group, camera, bloom, fog, rng }) => {
  const panel = codePanel(CODE, W, 1280);
  panel.mesh.position.set(1.6, 0, 0);
  group.add(panel.mesh);
  const from = codeCloud(CODE, N, rng, W, 1280);
  const to = new Float32Array(N * 3);
  const delay = new Float32Array(N);
  for (let i = 0; i < N; i++) {
    const y = 1 - (2 * (i + 0.5)) / N;
    const r = Math.sqrt(1 - y * y);
    const a = i * 2.39996;
    to.set([Math.cos(a) * r * 2.2, y * 2.2, Math.sin(a) * r * 2.2], i * 3);
    delay[i] = ((from[i * 3] ?? 0) / W + 0.5) * 0.5 + rng() * 0.2;
  }
  const pos = from.slice();
  const pts = makePoints(pos, MINT, 0.05, 0.95);
  group.add(pts);
  return ({ u, len, t, voiceAt }) => {
    const go = (u - (voiceAt + 3)) / 6;
    const rot = t * 0.4;
    const cr = Math.cos(rot);
    const sr = Math.sin(rot);
    for (let i = 0; i < N; i++) {
      const k = smooth(0, 1, clamp(go - (delay[i] ?? 0)) * 1.4);
      const tx = to[i * 3] ?? 0;
      const ty = to[i * 3 + 1] ?? 0;
      const tz = to[i * 3 + 2] ?? 0;
      const sx = tx * cr + tz * sr + 3.2;
      const sz = -tx * sr + tz * cr;
      const fx = (from[i * 3] ?? 0) + 1.6;
      const fy = from[i * 3 + 1] ?? 0;
      const fz = from[i * 3 + 2] ?? 0;
      const lift = Math.sin(k * Math.PI) * 1.2;
      pos.set([lerp(fx, sx, k), lerp(fy, ty, k) + lift * 0.3, lerp(fz, sz, k) + lift], i * 3);
    }
    pts.geometry.getAttribute('position').needsUpdate = true;
    const dissolve = smooth(voiceAt + 2.5, voiceAt + 5, u);
    panel.show(1, false, 1 - dissolve);
    pts.material.opacity = 0.95 * smooth(voiceAt + 2, voiceAt + 3.5, u);
    const k = smooth(0, len, u);
    camera.position.set(lerp(1.2, 2.2, k), lerp(-0.2, 0.6, k), lerp(7.5, 10, k));
    camera.lookAt(lerp(1.4, 2.4, k), 0, 0);
    fog.density = 0.004;
    bloom.strength = 0.8;
  };
});
