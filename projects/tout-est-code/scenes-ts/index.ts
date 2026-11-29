/**
 * Tout est code: world setup and the ordered list of coded scenes.
 * The other segments (title, quotes, figures, chart, list, dates) are ready-made shots in capsule.json.
 */
import * as THREE from 'three';
import { createRng, defineCapsule, makePoints, starfield } from '@studio/runtime';
import ia from './ia.js';
import image from './image.js';
import intro from './intro.js';
import livecoding from './livecoding.js';
import mathews from './mathews.js';
import miroir from './miroir.js';
import outro from './outro.js';
import shader from './shader.js';
import shannon from './shannon.js';
import son from './son.js';
import universel from './universel.js';

let stars: THREE.Points<THREE.BufferGeometry, THREE.PointsMaterial> | undefined;

export default defineCapsule({
  fonts: ['600 64px "Space Grotesk"', '400 30px "JetBrains Mono"', '600 30px "JetBrains Mono"', '600 84px "JetBrains Mono"'],
  setup({ scene }) {
    stars = makePoints(starfield(1800, createRng('stars')), 0x7f9cc8, 0.4, 0.35);
    stars.material.fog = false;
    scene.add(stars, new THREE.AmbientLight(0x8090b0, 0.5));
    const key = new THREE.DirectionalLight(0xe8f4ff, 1.3);
    key.position.set(-8, 14, 12);
    scene.add(key);
  },
  everyFrame(t) {
    if (stars) stars.rotation.y = t * 0.003;
  },
  scenes: [intro, shannon, son, image, mathews, shader, livecoding, universel, ia, miroir, outro],
});
