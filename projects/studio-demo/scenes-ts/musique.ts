// A waveform across the screen: it breathes with the beat and shrinks while the voice speaks.
import * as THREE from 'three';
import { defineScene, lerp, randomTable, smooth } from '@studio/runtime';

const BARS = 72;

export default defineScene('musique', ({ group, camera, bloom }) => {
  const mesh = new THREE.InstancedMesh(
    new THREE.BoxGeometry(0.24, 1, 0.24),
    new THREE.MeshBasicMaterial({ color: 0xffffff }),
    BARS,
  );
  group.add(mesh);
  const table = randomTable(BARS, 'wave');
  const m = new THREE.Matrix4();
  const edge = new THREE.Color(0x3f6ad8);
  const middle = new THREE.Color(0xffb35c);
  const c = new THREE.Color();
  return ({ u, len, t, voiceAt, seg }) => {
    const duck = 1 - 0.45 * smooth(voiceAt - 0.2, voiceAt + 0.5, u) * (1 - smooth(voiceAt + seg.dur, voiceAt + seg.dur + 0.4, u));
    for (let i = 0; i < BARS; i++) {
      const p = i / (BARS - 1) - 0.5;
      const x = p * 25;
      const shape = Math.exp(-((p / 0.28) ** 2));
      const wave = 0.72 + 0.28 * Math.sin(x * 0.9 + t * 3.1 + (table(i) ?? 0) * 2.5);
      const beat = 0.82 + 0.18 * Math.sin(t * 6.4);
      const h = 0.18 + duck * 15 * shape * wave * beat;
      m.makeScale(1, h, 1);
      m.setPosition(x, -0.4, 0);
      mesh.setMatrixAt(i, m);
      c.copy(edge).lerp(middle, shape);
      mesh.setColorAt(i, c);
    }
    mesh.instanceMatrix.needsUpdate = true;
    if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true;
    const k = smooth(0, len, u);
    camera.position.set(lerp(-2, 2, k), 0.5, lerp(19, 17, k));
    camera.lookAt(0, 0, 0);
    bloom.strength = 0.65;
  };
});
