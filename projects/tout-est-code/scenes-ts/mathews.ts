// A program types itself; when it is complete, the wave it computes flows out below it.
import * as THREE from 'three';
import { defineScene, lerp, makePoints, smooth } from '@studio/runtime';
import { codePanel, WARM } from './shared.js';

const CODE = [
  '// un son calculé, pas enregistré',
  'for (let n = 0; n < 17 * rate; n++) {',
  '  t = n / rate',
  '  s = sin(2 * PI * 440 * t)',
  '  s += 0.5 * sin(2 * PI * 660 * t)',
  '  s *= enveloppe(t)',
  '  out(s)',
  '}',
];

const P = 500;
const X0 = -5;
const X1 = 10;

export default defineScene('mathews', ({ group, camera, bloom, fog }) => {
  const panel = codePanel(CODE, 6.2);
  panel.mesh.position.set(3.4, 0.9, 0);
  group.add(panel.mesh);
  const pos = new Float32Array(P * 3);
  const wave = makePoints(pos, WARM, 0.14, 0.9);
  group.add(wave);
  const lineGeo = new THREE.BufferGeometry();
  lineGeo.setAttribute('position', new THREE.BufferAttribute(pos, 3));
  const line = new THREE.Line(lineGeo, new THREE.LineBasicMaterial({ color: WARM, transparent: true, opacity: 0.8 }));
  group.add(line);
  return ({ u, len, t, voiceAt }) => {
    const typed = smooth(voiceAt + 0.5, voiceAt + 9, u);
    panel.show(typed, Math.floor(u * 2.5) % 2 === 0 || typed < 1);
    const flow = smooth(voiceAt + 9, voiceAt + 13, u);
    for (let i = 0; i < P; i++) {
      const f = i / (P - 1);
      const x = lerp(X0, X1, f);
      const env = Math.sin(Math.PI * f) ** 0.6;
      const y =
        f <= flow ? -2.3 + env * 0.7 * (Math.sin(x * 4 - t * 6) + 0.5 * Math.sin(x * 6 - t * 9)) : -2.3;
      pos.set([x, y, f <= flow ? 0 : -300], i * 3);
    }
    wave.geometry.getAttribute('position').needsUpdate = true;
    lineGeo.setDrawRange(0, Math.floor(P * flow));
    const k = smooth(0, len, u);
    camera.position.set(lerp(4.2, 2.2, k), lerp(0.2, -0.6, k), lerp(9.5, 11.5, k));
    camera.lookAt(lerp(2.6, 2.2, k), -0.4, 0);
    fog.density = 0.006;
    bloom.strength = 0.6;
  };
});
