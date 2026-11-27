// Scattered dust gathers into a play button, behind the title.
import { defineScene, lerp, smooth } from '@studio/runtime';
import { buildMorph } from './shared.js';

export default defineScene('intro', ({ group, camera, bloom, rng }) => {
  const morph = buildMorph(group, rng);
  return ({ u, len, t }) => {
    morph.pose(smooth(0, len * 0.8, u), t);
    camera.position.set(Math.sin(u * 0.05) * 3, 0.5, lerp(26, 21, smooth(0, len, u)));
    camera.lookAt(0, 0, 0);
    // faint behind the title
    morph.points.material.opacity = lerp(0.35, 0.5, smooth(len * 0.4, len * 0.85, u));
    bloom.strength = 0.4;
  };
});
