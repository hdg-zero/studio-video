// The word CODE written in bits: four rows of eight cubes (its ASCII codes), lit for 1, dark for 0.
import * as THREE from 'three';
import { clamp, defineScene, lerp, smooth, textSprite } from '@studio/runtime';
import { MINT, MONO } from './shared.js';

const WORD = 'CODE';

export default defineScene('shannon', ({ group, camera, bloom, fog }) => {
  const cubes: { mesh: THREE.Mesh<THREE.BoxGeometry, THREE.MeshStandardMaterial>; bit: number; row: number; col: number }[] = [];
  const digits: THREE.Sprite[] = [];
  const letters: THREE.Sprite[] = [];
  const geo = new THREE.BoxGeometry(0.82, 0.82, 0.82);
  for (let r = 0; r < WORD.length; r++) {
    const code = WORD.charCodeAt(r);
    const y = 1.65 - r * 1.1;
    const letter = textSprite(WORD[r] ?? '', { font: '600 64px "Space Grotesk"', color: '#6f86a3', scale: 1.1 });
    letter.position.set(-1.6, y, 0);
    group.add(letter);
    letters.push(letter);
    for (let c = 0; c < 8; c++) {
      const bit = (code >> (7 - c)) & 1;
      const mesh = new THREE.Mesh(
        geo,
        new THREE.MeshStandardMaterial({
          color: bit ? 0x2a5c50 : 0x2a3446,
          emissive: bit ? MINT : 0x000000,
          emissiveIntensity: 0,
          roughness: 0.5,
          metalness: 0.3,
          transparent: true,
        }),
      );
      mesh.position.set(c, y, 0);
      group.add(mesh);
      cubes.push({ mesh, bit, row: r, col: c });
      const d = textSprite(String(bit), { font: MONO, color: bit ? '#04110d' : '#7f8aa0', scale: 0.42 });
      d.position.set(c, y, 0.43);
      d.renderOrder = 2;
      group.add(d);
      digits.push(d);
    }
  }
  return ({ u, len, voiceAt }) => {
    for (let i = 0; i < cubes.length; i++) {
      const cube = cubes[i];
      if (!cube) continue;
      const start = voiceAt + 1.2 + cube.row * 1.3 + cube.col * 0.09;
      const k = smooth(start, start + 0.5, u);
      cube.mesh.rotation.set(lerp(Math.PI, 0, k), 0, 0);
      cube.mesh.scale.setScalar(Math.max(0.0001, k));
      cube.mesh.material.opacity = k;
      cube.mesh.material.emissiveIntensity = cube.bit ? 0.55 * k : 0;
      const d = digits[i];
      if (d) d.material.opacity = smooth(start + 0.3, start + 0.6, u);
    }
    letters.forEach((l, r) => {
      l.material.opacity = smooth(voiceAt + 0.8 + r * 1.3, voiceAt + 1.3 + r * 1.3, u);
    });
    const k = smooth(0, len, u);
    const a = lerp(-0.35, 0.25, k);
    const dist = lerp(13, 10.5, k);
    camera.position.set(2.8 + Math.sin(a) * dist, lerp(1.2, -0.3, k), Math.cos(a) * dist);
    camera.lookAt(2.0, 0, 0);
    fog.density = 0.01;
    bloom.strength = 0.7 + 0.15 * clamp(Math.sin(u * 2) * 0.5 + 0.5);
  };
});
