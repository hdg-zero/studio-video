// Under the credits: the field of digits slows down and the camera drifts back into the dark.
import { defineScene, lerp, smooth } from '@studio/runtime';
import { binaryField } from './shared.js';

export default defineScene('outro', ({ group, camera, bloom, fog, rng }) => {
  const field = binaryField(rng, 2200);
  group.add(field.group);
  return ({ u, len, t }) => {
    const k = smooth(0, len + 8, u);
    field.pose(t, lerp(3, 0.8, k), lerp(2, 0.6, k), 1 - smooth(len - 1, len + 2, u) * 0.75);
    camera.position.set(Math.sin(u * 0.05) * 3, lerp(0, 3, k), lerp(14, 22, k));
    camera.lookAt(0, 0, -30);
    fog.density = 0.02;
    bloom.strength = 0.8;
  };
});
