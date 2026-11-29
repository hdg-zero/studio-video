// A language model (a cloud of points) streams text into an editor; the program it writes builds
// an object that appears beside it.
import * as THREE from 'three';
import { defineScene, lerp, makePoints, smooth } from '@studio/runtime';
import { BLUE, codePanel, MINT } from './shared.js';

const CODE = [
  '# écrit par le modèle',
  'from studio import scene, noeud',
  '',
  'forme = noeud(p=2, q=3)',
  'scene.ajoute(forme)',
  'scene.anime(rotation=0.2)',
  'scene.rendu("video.mp4")',
];
const N = 1800;
const FLOW = 300;

export default defineScene('ia', ({ group, camera, bloom, fog, rng }) => {
  const brainC = new THREE.Vector3(-3.6, -0.9, 0);
  const base = new Float32Array(N * 3);
  for (let i = 0; i < N; i++) {
    const a = rng() * Math.PI * 2;
    const c = 2 * rng() - 1;
    const r = 1.6 * Math.cbrt(rng());
    const s = Math.sqrt(1 - c * c);
    base.set([Math.cos(a) * s * r, c * r * 0.85, Math.sin(a) * s * r], i * 3);
  }
  const brainPos = base.slice();
  const brain = makePoints(brainPos, BLUE, 0.07, 0.8);
  group.add(brain);

  const panel = codePanel(CODE, 6.2);
  panel.mesh.position.set(2.0, 0.3, 0);
  group.add(panel.mesh);

  const flowPos = new Float32Array(FLOW * 3);
  const flow = makePoints(flowPos, MINT, 0.09, 0.9);
  group.add(flow);
  const seeds = Float32Array.from({ length: FLOW * 2 }, () => rng());

  const knot = new THREE.Mesh(
    new THREE.TorusKnotGeometry(0.9, 0.28, 160, 16, 2, 3),
    new THREE.MeshStandardMaterial({ color: 0x1d5446, emissive: MINT, emissiveIntensity: 0.35, roughness: 0.4, metalness: 0.4 }),
  );
  knot.position.set(7.2, 0.3, 0);
  group.add(knot);
  const wire = new THREE.Mesh(
    knot.geometry,
    new THREE.MeshBasicMaterial({ color: MINT, wireframe: true, transparent: true, opacity: 0.25 }),
  );
  knot.add(wire);

  const target = new THREE.Vector3(panel.mesh.position.x - 2.9, panel.mesh.position.y, 0);
  return ({ u, len, t, voiceAt }) => {
    for (let i = 0; i < N; i++) {
      const w = 1 + 0.04 * Math.sin(t * 2 + i * 0.37);
      brainPos.set(
        [brainC.x + (base[i * 3] ?? 0) * w, brainC.y + (base[i * 3 + 1] ?? 0) * w, brainC.z + (base[i * 3 + 2] ?? 0) * w],
        i * 3,
      );
    }
    brain.geometry.getAttribute('position').needsUpdate = true;
    brain.rotation.y = 0;

    const typing = smooth(voiceAt + 5, voiceAt + 13, u);
    panel.show(typing, Math.floor(u * 2.5) % 2 === 0 || typing < 1);
    const streaming = smooth(voiceAt + 4, voiceAt + 5, u) * (1 - smooth(voiceAt + 13, voiceAt + 14, u));
    for (let i = 0; i < FLOW; i++) {
      const f = (t * 0.6 + (seeds[i * 2] ?? 0)) % 1;
      const y0 = ((seeds[i * 2 + 1] ?? 0) - 0.5) * 1.2;
      flowPos.set(
        [lerp(brainC.x + 1.2, target.x, f), lerp(brainC.y + y0, target.y + y0 * 0.6, f) + Math.sin(f * Math.PI) * 0.5, 0],
        i * 3,
      );
    }
    flow.geometry.getAttribute('position').needsUpdate = true;
    flow.material.opacity = 0.9 * streaming;

    const built = smooth(voiceAt + 12.5, voiceAt + 14.5, u);
    knot.scale.setScalar(Math.max(0.0001, built));
    knot.rotation.set(t * 0.3, t * 0.45, 0);

    const k = smooth(0, len, u);
    camera.position.set(lerp(0.8, 2.0, k), lerp(0.8, 0.2, k), lerp(13.5, 12.5, k));
    camera.lookAt(lerp(0.9, 1.6, k), -0.3, 0);
    fog.density = 0.006;
    bloom.strength = 0.7;
  };
});
