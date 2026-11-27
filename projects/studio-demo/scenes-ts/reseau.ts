// The neurons of the memory capsule, reused as they are.
import { createRng, defineScene, lerp, smooth } from '@studio/runtime';
import { buildNetwork, buildNeuron, neuronPulses } from '../../cerveau-memoire/scenes/shared.js';

export default defineScene('reseau', ({ group, camera, bloom, fog }) => {
  const net = buildNetwork(group, { seed: 'demo' });
  const hero = buildNeuron(group, createRng('demo-hero'));
  hero.group.position.set(1, 0.5, 0);
  const pulses = neuronPulses(group, hero.branches, 90, 'demo-pulses');
  return ({ u, len, t }) => {
    net.pose(t);
    pulses(t);
    hero.group.rotation.y = t * 0.08;
    const k = smooth(0, len, u);
    camera.position.set(lerp(-5, 1, k), lerp(4, 1.5, k), lerp(20, 12, k));
    camera.lookAt(1, 0, 0);
    fog.density = 0.008;
    bloom.strength = 1.05;
  };
});
