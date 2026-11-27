// The panopticon of the first capsule, reused as it is: it rises floor by floor, then the tower's gaze sweeps.
import { defineScene, lerp, smooth } from '@studio/runtime';
import { buildPanopticon } from '../../panoptique/scenes/shared.js';

export default defineScene('scenes', ({ group, camera, bloom, fog }) => {
  const pan = buildPanopticon(group, { ground: false });
  return ({ u, len }) => {
    // stops before the roof closes: the cells stay visible from above
    const grow = 0.8 * smooth(0.1, len * 0.5, u);
    const lit = smooth(len * 0.3, len * 0.55, u);
    pan.pose({ phi: 2.2 + u * 0.6, cone: lit * 0.7, grow, band: lit, light: 1.2 });
    const ang = 2.2 + u * 0.1;
    const r = lerp(23, 19, smooth(0, len, u));
    camera.position.set(Math.sin(ang) * r, lerp(15, 12, smooth(0, len, u)), Math.cos(ang) * r);
    camera.lookAt(-3, 2, 0);
    fog.density = 0.006;
    bloom.strength = 0.6;
  };
});
