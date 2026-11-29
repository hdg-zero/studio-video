// An image as a grid of numbers: up close, each pixel is a column whose height is its brightness;
// the camera rises, the columns flatten, and a sunset appears.
import * as THREE from 'three';
import { clamp, defineScene, lerp, smooth, textSprite } from '@studio/runtime';
import { MONO } from './shared.js';

const W = 64;
const H = 36;
const S = 0.22;

/** Colour of the pixel (i, j) of a procedural sunset over the sea, components in [0, 1]. */
function sunset(i: number, j: number, out: THREE.Color): THREE.Color {
  const x = i / (W - 1);
  const y = 1 - j / (H - 1);
  const horizon = 0.42;
  const dx = x - 0.62;
  const sun = Math.hypot(dx, (y - 0.55) * 0.9);
  if (y > horizon) {
    const h = (y - horizon) / (1 - horizon);
    out.setRGB(lerp(0.95, 0.12, h), lerp(0.45, 0.1, h), lerp(0.25, 0.3, h));
    if (sun < 0.11) out.setRGB(1, 0.85, 0.55);
    else out.lerp(new THREE.Color(1, 0.6, 0.3), clamp(0.18 - sun * 0.8) * 2);
  } else {
    const d = (horizon - y) / horizon;
    out.setRGB(lerp(0.3, 0.04, d), lerp(0.18, 0.08, d), lerp(0.25, 0.18, d));
    const shimmer = Math.abs(dx) < 0.08 - d * 0.04 && (j + (i % 3)) % 3 === 0;
    if (shimmer) out.setRGB(0.95, 0.65, 0.35);
  }
  return out;
}

export default defineScene('image', ({ group, camera, bloom, fog }) => {
  const n = W * H;
  const mesh = new THREE.InstancedMesh(
    new THREE.BoxGeometry(S * 0.9, S * 0.9, 1),
    new THREE.MeshLambertMaterial({ color: 0xffffff }),
    n,
  );
  group.add(mesh);
  const front = new THREE.DirectionalLight(0xffffff, 1.6);
  front.position.set(6, -8, 12);
  group.add(front);
  const lum = new Float32Array(n);
  const c = new THREE.Color();
  for (let j = 0; j < H; j++) {
    for (let i = 0; i < W; i++) {
      sunset(i, j, c);
      lum[j * W + i] = 0.3 * c.r + 0.6 * c.g + 0.1 * c.b;
      // moderate brightness so the bloom does not wash the picture out
      mesh.setColorAt(j * W + i, c.clone().multiplyScalar(0.72));
    }
  }
  const ox = 2.4;
  const oy = -0.7;
  // the three numbers of one pixel, shown at the start
  const probe = 18 * W + 40;
  sunset(40, 18, c);
  const rgb = textSprite(`(${Math.round(c.r * 255)}, ${Math.round(c.g * 255)}, ${Math.round(c.b * 255)})`, {
    font: MONO,
    color: '#7cf0c8',
    scale: 0.6,
  });
  group.add(rgb);
  const m = new THREE.Matrix4();
  return ({ u, len, voiceAt }) => {
    const flat = smooth(voiceAt + 3, voiceAt + 9, u);
    for (let j = 0; j < H; j++) {
      for (let i = 0; i < W; i++) {
        const id = j * W + i;
        const h = lerp(0.1 + (lum[id] ?? 0) * 1.8, 0.04, flat);
        m.makeScale(1, 1, h).setPosition(ox + (i - W / 2) * S, oy + (H / 2 - j) * S, h / 2);
        mesh.setMatrixAt(id, m);
      }
    }
    mesh.instanceMatrix.needsUpdate = true;
    const pi = probe % W;
    const pj = Math.floor(probe / W);
    rgb.position.set(ox + (pi - W / 2) * S + 0.2, oy + (H / 2 - pj) * S + 0.3, lerp(0.1 + (lum[probe] ?? 0) * 1.8, 0.04, flat) + 0.35);
    rgb.material.opacity = smooth(voiceAt + 1.5, voiceAt + 2.5, u) * (1 - smooth(voiceAt + 6, voiceAt + 7.5, u));

    const k = smooth(0, len * 0.8, u);
    const a = lerp(0.95, 0.0, k);
    const dist = lerp(9.5, 14.5, k);
    camera.position.set(ox + lerp(4.5, -1.2, k), oy - Math.sin(a) * dist, 0.5 + Math.cos(a) * dist);
    camera.lookAt(ox + lerp(1.6, -2.0, k), oy + lerp(0.2, 0.6, k), 0);
    fog.density = 0.004;
    bloom.strength = 0.45;
  };
});
