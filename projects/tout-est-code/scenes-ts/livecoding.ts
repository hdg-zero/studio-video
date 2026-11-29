// Live coding: the code of a loop is typed on a big screen while bars around it pulse to the beat.
import * as THREE from 'three';
import { defineScene, lerp, smooth } from '@studio/runtime';
import { BLUE, codePanel, MINT, PINK } from './shared.js';

const CODE = [
  'live_loop :pulse do',
  '  sample :bd_haus',
  '  sleep 0.5',
  'end',
  '',
  'live_loop :nappe do',
  '  play chord(:e3, :minor).choose',
  '  sleep 0.25',
  'end',
];

const BARS = 40;
const BPM = 120;

export default defineScene('livecoding', ({ group, camera, bloom, fog }) => {
  const panel = codePanel(CODE, 5.6);
  panel.mesh.position.set(2.6, 1.0, 0);
  group.add(panel.mesh);
  const bars = new THREE.InstancedMesh(
    new THREE.BoxGeometry(0.22, 1, 0.22),
    new THREE.MeshBasicMaterial({ color: 0xffffff }),
    BARS,
  );
  group.add(bars);
  const floor = new THREE.GridHelper(40, 40, 0x1d3a44, 0x111a26);
  floor.position.y = -2.4;
  group.add(floor);
  const m = new THREE.Matrix4();
  const c = new THREE.Color();
  const cMint = new THREE.Color(MINT);
  const cBlue = new THREE.Color(BLUE);
  const cPink = new THREE.Color(PINK);
  return ({ u, len, t, voiceAt }) => {
    const typed = smooth(voiceAt + 0.3, voiceAt + 7, u);
    panel.show(typed, Math.floor(u * 2.5) % 2 === 0 || typed < 1);
    const beat = (t * BPM) / 60;
    const kick = Math.exp(-(beat % 1) * 5);
    const hat = Math.exp(-((beat * 2) % 1) * 9);
    const live = smooth(voiceAt + 2, voiceAt + 4, u);
    for (let i = 0; i < BARS; i++) {
      const a = Math.PI * (0.1 + (0.8 * i) / (BARS - 1));
      const x = 2.6 + Math.cos(a) * 7.5;
      const z = -Math.sin(a) * 5 - 1.5;
      const band = Math.sin(i * 1.7) * 0.5 + 0.5;
      const h = 0.15 + live * (kick * (1.6 - band) * 2.2 + hat * band * 1.4 + 0.3 * Math.sin(t * 3 + i));
      m.makeScale(1, Math.max(0.05, h), 1).setPosition(x, -2.4 + Math.max(0.05, h) / 2, z);
      bars.setMatrixAt(i, m);
      c.copy(cMint).lerp(i % 2 ? cPink : cBlue, band).multiplyScalar(0.5 + 0.2 * kick * live);
      bars.setColorAt(i, c);
    }
    bars.instanceMatrix.needsUpdate = true;
    if (bars.instanceColor) bars.instanceColor.needsUpdate = true;
    const k = smooth(0, len, u);
    const a = lerp(0.3, -0.2, k);
    camera.position.set(2.2 + Math.sin(a) * 11, lerp(1.6, 0.9, k), Math.cos(a) * 11 + 1);
    camera.lookAt(2.2, 0.0, -1);
    fog.density = 0.012;
    bloom.strength = 0.65 + 0.25 * kick * live;
  };
});
