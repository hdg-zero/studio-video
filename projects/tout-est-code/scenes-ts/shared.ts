/**
 * Shared pieces: the palette, a code panel that types itself (`codePanel`), the same code drawn as
 * a point cloud (`codeCloud`) and a field of flickering ones and zeros (`binaryField`).
 */
import * as THREE from 'three';
import { hashString, type Rng, samplePoints } from '@studio/runtime';

export const MINT = 0x7cf0c8;
export const BLUE = 0x6fa8ff;
export const WARM = 0xffb36b;
export const PINK = 0xff7ab6;

export const MONO = '400 30px "JetBrains Mono"';
const MONO_BOLD = '600 30px "JetBrains Mono"';

const KEYWORDS = new Set([
  'for',
  'let',
  'const',
  'return',
  'import',
  'from',
  'def',
  'do',
  'end',
  'float',
  'vec2',
  'vec3',
  'live_loop',
  'sample',
  'play',
  'sleep',
  'export',
  'default',
]);

const C_TEXT = '#d8e3f0';
const C_KEY = '#7cf0c8';
const C_NUM = '#ffb36b';
const C_SYM = '#ff9ccb';
const C_COMMENT = '#6c7a90';

/** Colour of one token, a light syntax highlighting. */
function tokenColor(tok: string): string {
  if (KEYWORDS.has(tok)) return C_KEY;
  if (/^\d/.test(tok)) return C_NUM;
  if (/^:\w/.test(tok)) return C_SYM;
  return C_TEXT;
}

const LINE_H = 44;
const PAD = 36;

/** Draws the first `chars` characters of `lines` (with highlighting) on `ctx`, white text if `mono`. */
function drawCode(
  ctx: CanvasRenderingContext2D,
  lines: readonly string[],
  chars: number,
  mono: boolean,
  cursor: boolean,
): void {
  let left = chars;
  ctx.textBaseline = 'top';
  for (let l = 0; l < lines.length && left > 0; l++) {
    const line = lines[l] ?? '';
    const shown = line.slice(0, left);
    left -= line.length + 1;
    const y = PAD + l * LINE_H;
    let x = PAD;
    const comment = /^\s*(\/\/|#)/.test(line);
    ctx.font = MONO;
    if (comment) {
      ctx.fillStyle = mono ? '#fff' : C_COMMENT;
      ctx.fillText(shown, x, y);
      x += ctx.measureText(shown).width;
    } else {
      for (const tok of shown.match(/:\w+|[A-Za-z_]\w*|\d+\.?\d*|\s+|./g) ?? []) {
        ctx.font = KEYWORDS.has(tok) ? MONO_BOLD : MONO;
        ctx.fillStyle = mono ? '#fff' : tokenColor(tok);
        ctx.fillText(tok, x, y);
        x += ctx.measureText(tok).width;
      }
    }
    if (cursor && left <= 0) {
      ctx.fillStyle = mono ? '#fff' : C_KEY;
      ctx.fillRect(x + 2, y + 2, 16, 34);
    }
  }
}

export interface CodePanel {
  readonly mesh: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
  /** Total number of characters (newlines count as one). */
  readonly total: number;
  /** Shows the first `k ∈ [0, 1]` of the code; `cursor` draws a block cursor after the last character. */
  show(k: number, cursor: boolean, opacity?: number): void;
}

/** A dark editor window, `worldW` wide, whose code can be typed progressively. */
export function codePanel(lines: readonly string[], worldW = 6, widthPx = 1024): CodePanel {
  const heightPx = PAD * 2 + lines.length * LINE_H;
  const canvas = document.createElement('canvas');
  canvas.width = widthPx;
  canvas.height = heightPx;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('2D canvas unavailable');
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.anisotropy = 4;
  const mesh = new THREE.Mesh(
    new THREE.PlaneGeometry(worldW, (worldW * heightPx) / widthPx),
    new THREE.MeshBasicMaterial({ map: texture, transparent: true, fog: false, depthWrite: false }),
  );
  const total = lines.reduce((s, l) => s + l.length + 1, 0);
  let drawn = '';
  return {
    mesh,
    total,
    show(k, cursor, opacity = 1) {
      const chars = Math.round(Math.min(1, Math.max(0, k)) * total);
      mesh.material.opacity = opacity;
      const state = `${chars}:${cursor}`;
      if (state === drawn) return;
      drawn = state;
      ctx.clearRect(0, 0, widthPx, heightPx);
      ctx.fillStyle = 'rgba(8, 13, 22, 0.88)';
      ctx.beginPath();
      ctx.roundRect(2, 2, widthPx - 4, heightPx - 4, 22);
      ctx.fill();
      ctx.strokeStyle = 'rgba(124, 240, 200, 0.45)';
      ctx.lineWidth = 3;
      ctx.stroke();
      drawCode(ctx, lines, chars, false, cursor);
      texture.needsUpdate = true;
    },
  };
}

/** Points sampled on the glyphs of `lines`, in the same world frame as a `codePanel` of width `worldW`. */
export function codeCloud(lines: readonly string[], count: number, rng: Rng, worldW = 6, widthPx = 1024): Float32Array {
  const heightPx = PAD * 2 + lines.length * LINE_H;
  return samplePoints(
    (ctx) => {
      drawCode(
        ctx,
        lines,
        lines.reduce((s, l) => s + l.length + 1, 0),
        true,
        false,
      );
    },
    count,
    rng,
    { width: widthPx, height: heightPx, sizeX: worldW, sizeY: (worldW * heightPx) / widthPx, depth: 0.05 },
  );
}

/** Texture of a single glyph, white on transparent. */
function glyphTexture(ch: string): THREE.CanvasTexture {
  const canvas = document.createElement('canvas');
  canvas.width = 64;
  canvas.height = 96;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('2D canvas unavailable');
  ctx.font = '600 84px "JetBrains Mono"';
  ctx.fillStyle = '#fff';
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillText(ch, 32, 50);
  const t = new THREE.CanvasTexture(canvas);
  t.colorSpace = THREE.SRGBColorSpace;
  return t;
}

export interface BinaryField {
  readonly group: THREE.Group;
  /**
   * Poses the field at time `t`: digits drift toward +z at `speed`, flip `flip` times per second,
   * and are tinted between mint and blue. `opacity` fades the whole field.
   */
  pose(t: number, speed: number, flip: number, opacity: number): void;
}

/** `n` ones and zeros scattered in a box (`sx`, `sy`, depth `sz` ending at z = `zMax`). */
export function binaryField(rng: Rng, n: number, sx = 60, sy = 32, sz = 90, zMax = 12): BinaryField {
  const group = new THREE.Group();
  const geo = new THREE.PlaneGeometry(0.45, 0.68);
  const make = (ch: string): THREE.InstancedMesh =>
    new THREE.InstancedMesh(
      geo,
      new THREE.MeshBasicMaterial({
        map: glyphTexture(ch),
        transparent: true,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
        color: 0xffffff,
      }),
      n,
    );
  const zero = make('0');
  const one = make('1');
  group.add(zero, one);
  const base = Float32Array.from({ length: n * 5 }, () => rng());
  const m = new THREE.Matrix4();
  const q = new THREE.Quaternion();
  const p = new THREE.Vector3();
  const s = new THREE.Vector3();
  const hidden = new THREE.Vector3(0.0001, 0.0001, 0.0001);
  const c = new THREE.Color();
  const mint = new THREE.Color(MINT);
  const blue = new THREE.Color(BLUE);
  return {
    group,
    pose(t, speed, flip, opacity) {
      for (let i = 0; i < n; i++) {
        const b0 = base[i * 5] ?? 0;
        const b1 = base[i * 5 + 1] ?? 0;
        const b2 = base[i * 5 + 2] ?? 0;
        const b3 = base[i * 5 + 3] ?? 0;
        const b4 = base[i * 5 + 4] ?? 0;
        const z = zMax - ((((b2 * sz + t * speed * (0.6 + b4)) % sz) + sz) % sz);
        p.set((b0 - 0.5) * sx, (b1 - 0.5) * sy, z);
        const size = 0.7 + b3 * 0.9;
        s.set(size, size, size);
        const bit = hashString(`${i}-${Math.floor(t * flip * (0.5 + b3) + b4 * 7)}`) & 1;
        // fade near the far end and right in front of the camera
        const depth = (zMax - z) / sz;
        const fade = Math.min(1, depth * 8) * Math.min(1, (1 - depth) * 3);
        c.copy(mint).lerp(blue, b0).multiplyScalar(0.55 * fade * opacity);
        m.compose(p, q, s);
        zero.setMatrixAt(i, bit ? m.clone().scale(hidden) : m);
        one.setMatrixAt(i, bit ? m : m.clone().scale(hidden));
        zero.setColorAt(i, c);
        one.setColorAt(i, c);
      }
      for (const mesh of [zero, one]) {
        mesh.instanceMatrix.needsUpdate = true;
        if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true;
      }
    },
  };
}
