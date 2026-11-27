// The play button again, slowly coming apart under the closing line and the credits.
import { defineScene, lerp, smooth } from '@studio/runtime';
import { buildMorph } from './shared.js';

export default defineScene('outro', ({ group, camera, bloom, rng }) => {
  const morph = buildMorph(group, rng);
  return ({ u, len, t, voiceAt, seg }) => {
    // clears the way for the closing line
    morph.points.material.opacity = 0.75 - 0.6 * smooth(voiceAt + seg.dur - 0.6, voiceAt + seg.dur + 0.2, u);
    morph.pose(1, t);
    camera.position.set(Math.sin(u * 0.04) * 4, 0.5, lerp(20, 30, smooth(0, len + 6, u)));
    camera.lookAt(0, 0, 0);
    bloom.strength = 0.4;
  };
});
