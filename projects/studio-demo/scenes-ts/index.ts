/**
 * Démonstration du studio: world setup and the scenes.
 * The other segments are ready-made shots in capsule.json.
 */
import * as THREE from 'three';
import { createRng, defineCapsule, makePoints, starfield } from '@studio/runtime';
import intro from './intro.js';
import musique from './musique.js';
import outro from './outro.js';
import reseau from './reseau.js';
import plans from './plans.js';
import scenes from './scenes.js';
import web from './web.js';

let dust: THREE.Points<THREE.BufferGeometry, THREE.PointsMaterial> | undefined;

// Larger subtitles, readable on a phone without sound; headlines kept beside the screen captures.
const style = document.createElement('style');
style.textContent = `
  .sub { font-size: 31px; padding: 0 90px; bottom: 30px; font-weight: 500; }
  .sub span { background: rgba(0, 0, 0, 0.62); padding: 4px 12px; }
  .key { max-width: 330px; font-size: 38px; }
  .key small { font-size: 19px; }
`;
document.head.appendChild(style);

export default defineCapsule({
  fonts: ['600 44px "JetBrains Mono"', '600 64px "Space Grotesk"', '500 60px "Space Grotesk"'],
  setup({ scene }) {
    dust = makePoints(starfield(2500, createRng('dust')), 0x8fa8d8, 0.4, 0.5);
    dust.material.fog = false;
    scene.add(dust, new THREE.AmbientLight(0x8090b0, 0.45), new THREE.HemisphereLight(0x8090b0, 0x101218, 0.5));
    const key = new THREE.DirectionalLight(0xb0c0e0, 1.5);
    key.position.set(-10, 20, 12);
    scene.add(key);
  },
  everyFrame(t) {
    if (dust) dust.rotation.y = t * 0.004;
  },
  scenes: [intro, web, musique, scenes, reseau, plans, outro],
});
