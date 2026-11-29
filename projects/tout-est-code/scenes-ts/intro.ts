// The camera flies through a cloud of flickering ones and zeros: everything on screen is numbers.
import * as THREE from 'three';
import { defineScene, lerp, makePoints, smooth } from '@studio/runtime';
import { binaryField, MINT } from './shared.js';

export default defineScene('intro', ({ group, camera, bloom, fog, rng }) => {
  const field = binaryField(rng, 2600);
  group.add(field.group);
  const glow = makePoints(new Float32Array([0, 0, -60]), MINT, 40, 0.35);
  glow.material.fog = false;
  group.add(glow);
  const ahead = new THREE.Vector3();
  return ({ u, len, t }) => {
    const k = smooth(0, len, u);
    field.pose(t, lerp(4, 14, k), 3, smooth(0, 1.5, u));
    camera.position.set(Math.sin(u * 0.15) * 1.5, Math.cos(u * 0.12) * 0.8, 14);
    ahead.set(Math.sin(u * 0.1) * 2, 0, -40);
    camera.lookAt(ahead);
    camera.rotation.z = lerp(0.1, -0.05, k);
    fog.density = 0.018;
    bloom.strength = 0.9;
  };
});
