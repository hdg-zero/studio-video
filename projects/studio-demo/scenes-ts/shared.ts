/** Point cloud shared by the opening and the closing: scattered dust that gathers into a play button. */
import { makePoints, samplePoints, smooth, type Rng } from '@studio/runtime';
import * as THREE from 'three';

const N = 16000;

const play = (ctx: CanvasRenderingContext2D, w: number, h: number): void => {
  ctx.beginPath();
  ctx.moveTo(w * 0.38, h * 0.2);
  ctx.lineTo(w * 0.68, h * 0.5);
  ctx.lineTo(w * 0.38, h * 0.8);
  ctx.closePath();
  ctx.fill();
};

export interface Morph {
  points: THREE.Points<THREE.BufferGeometry, THREE.PointsMaterial>;
  /** `k = 0`: scattered dust, `k = 1`: the play button. */
  pose(k: number, t: number): void;
}

export function buildMorph(parent: THREE.Object3D, rng: Rng): Morph {
  const opts = { width: 900, height: 500, sizeX: 34, sizeY: 19, depth: 0.6 };
  const a = new Float32Array(N * 3);
  for (let i = 0; i < N; i++) {
    const r = 14 + rng() * 22;
    const th = rng() * Math.PI * 2;
    a.set([Math.cos(th) * r, Math.sin(th) * r * 0.6, (rng() - 0.5) * 30], i * 3);
  }
  const b = samplePoints(play, N, rng, opts);
  const delay = Float32Array.from({ length: N }, () => rng() * 0.35);
  const pts = makePoints(new Float32Array(a), 0xffb35c, 0.1, 0.5);
  pts.material.fog = false;
  parent.add(pts);
  const attr = pts.geometry.getAttribute('position') as THREE.BufferAttribute;
  const out = attr.array as Float32Array;
  return {
    points: pts,
    pose(k, t) {
      for (let i = 0; i < N; i++) {
        const j = i * 3;
        const w = smooth(delay[i] ?? 0, (delay[i] ?? 0) + 0.65, k);
        const swirl = Math.sin(w * Math.PI) * 1.6;
        for (let c = 0; c < 3; c++) out[j + c] = (a[j + c] ?? 0) * (1 - w) + (b[j + c] ?? 0) * w;
        out[j + 2] = (out[j + 2] ?? 0) + swirl * Math.sin(i * 12.9 + t);
      }
      attr.needsUpdate = true;
    },
  };
}
