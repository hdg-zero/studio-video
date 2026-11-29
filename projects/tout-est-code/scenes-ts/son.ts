// A sound wave, then the same wave measured at regular intervals: bars appear left to right,
// and once the curve fades only the list of numbers (the samples) remains.
import * as THREE from 'three';
import { defineScene, lerp, makePoints, smooth } from '@studio/runtime';
import { BLUE, MINT, WARM } from './shared.js';

const X0 = -5;
const X1 = 9;
const N = 56;
const LINE_POINTS = 400;

const wave = (x: number, t: number): number =>
  1.1 * Math.sin(x * 1.1 - t * 1.2) + 0.45 * Math.sin(x * 2.6 + 1 - t * 1.9) + 0.22 * Math.sin(x * 5.3 - t * 2.4);

export default defineScene('son', ({ group, camera, bloom, fog }) => {
  const linePos = new Float32Array(LINE_POINTS * 3);
  const lineGeo = new THREE.BufferGeometry();
  lineGeo.setAttribute('position', new THREE.BufferAttribute(linePos, 3));
  const line = new THREE.Line(lineGeo, new THREE.LineBasicMaterial({ color: BLUE, transparent: true }));
  group.add(line);
  const glowPos = new Float32Array(LINE_POINTS * 3);
  const glow = makePoints(glowPos, BLUE, 0.12, 0.5);
  group.add(glow);

  const bars = new THREE.InstancedMesh(
    new THREE.BoxGeometry(0.1, 1, 0.1),
    new THREE.MeshBasicMaterial({ color: MINT, transparent: true, opacity: 0.85 }),
    N,
  );
  group.add(bars);
  const tipPos = new Float32Array(N * 3);
  const tips = makePoints(tipPos, WARM, 0.3, 1);
  group.add(tips);
  const axis = new THREE.Line(
    new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(X0 - 0.5, 0, 0), new THREE.Vector3(X1 + 0.5, 0, 0)]),
    new THREE.LineBasicMaterial({ color: 0x334055, transparent: true, opacity: 0.8 }),
  );
  group.add(axis);
  const m = new THREE.Matrix4();
  const hidden = new THREE.Matrix4().makeScale(0.0001, 0.0001, 0.0001);

  return ({ u, len, t, voiceAt }) => {
    const tt = t * 0.4;
    for (let i = 0; i < LINE_POINTS; i++) {
      const x = lerp(X0, X1, i / (LINE_POINTS - 1));
      const y = wave(x, tt);
      linePos.set([x, y, 0], i * 3);
      glowPos.set([x, y, 0], i * 3);
    }
    lineGeo.getAttribute('position').needsUpdate = true;
    glow.geometry.getAttribute('position').needsUpdate = true;
    const curve = 1 - smooth(voiceAt + 11, voiceAt + 13.5, u) * 0.85;
    line.material.opacity = curve;
    glow.material.opacity = 0.5 * curve;

    const sweep = smooth(voiceAt + 4.5, voiceAt + 9, u);
    for (let i = 0; i < N; i++) {
      const x = lerp(X0, X1, (i + 0.5) / N);
      const on = sweep * N > i;
      const y = wave(x, tt);
      if (on && Math.abs(y) > 0.01) {
        m.makeScale(1, Math.abs(y), 1).setPosition(x, y / 2, 0);
        bars.setMatrixAt(i, m);
        tipPos.set([x, y, 0], i * 3);
      } else {
        bars.setMatrixAt(i, hidden);
        tipPos.set([x, 0, -200], i * 3);
      }
    }
    bars.instanceMatrix.needsUpdate = true;
    tips.geometry.getAttribute('position').needsUpdate = true;

    const k = smooth(0, len, u);
    camera.position.set(lerp(1.5, 3.2, k), lerp(0.6, 1.6, k), lerp(12, 10.5, k));
    camera.lookAt(lerp(1.6, 2.6, k), -0.3, 0);
    fog.density = 0.008;
    bloom.strength = 0.75;
  };
});
