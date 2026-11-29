// A plane whose every pixel is computed by a small formula (a real fragment shader), next to that
// formula; a scanline sweeps down to reveal it.
import * as THREE from 'three';
import { defineScene, lerp, smooth } from '@studio/runtime';
import { codePanel } from './shared.js';

const CODE = [
  '// pour chaque pixel :',
  'vec2 p = uv * 3.0;',
  'float v = sin(p.x * 2.0 + t)',
  '        + sin(p.y * 3.0 - t)',
  '        + sin(length(p) * 4.0);',
  'color = palette(v);',
];

const FRAG = /* glsl */ `
  uniform float uTime;
  uniform float uReveal;
  varying vec2 vUv;
  vec3 palette(float v) {
    return 0.5 + 0.45 * cos(6.2831 * (vec3(0.0, 0.33, 0.67) + v * 0.18 + vec3(0.1, 0.2, 0.35)));
  }
  void main() {
    vec2 p = (vUv - 0.5) * vec2(16.0 / 9.0, 1.0) * 3.0;
    float t = uTime;
    float v = sin(p.x * 2.0 + t) + sin(p.y * 3.0 - t) + sin(length(p + vec2(sin(t * 0.3), 0.0)) * 4.0);
    vec3 col = palette(v) * 0.62;
    float line = 1.0 - vUv.y;
    float shown = step(line, uReveal);
    float edge = smoothstep(0.02, 0.0, abs(line - uReveal)) * (1.0 - step(1.0, uReveal));
    col = col * shown + vec3(0.5, 0.95, 0.8) * edge;
    gl_FragColor = vec4(col, 1.0);
  }
`;

export default defineScene('shader', ({ group, camera, bloom, fog }) => {
  const uTime = { value: 0 };
  const uReveal = { value: 0 };
  const mat = new THREE.ShaderMaterial({
    uniforms: { uTime, uReveal },
    vertexShader: /* glsl */ `varying vec2 vUv; void main() { vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
    fragmentShader: FRAG,
  });
  const screen = new THREE.Mesh(new THREE.PlaneGeometry(8, 4.5), mat);
  screen.position.set(3.6, 0.2, 0);
  screen.rotation.y = -0.18;
  group.add(screen);
  const frame = new THREE.LineSegments(
    new THREE.EdgesGeometry(new THREE.PlaneGeometry(8.12, 4.62)),
    new THREE.LineBasicMaterial({ color: 0x7cf0c8, transparent: true, opacity: 0.5 }),
  );
  frame.position.copy(screen.position);
  frame.rotation.copy(screen.rotation);
  group.add(frame);
  const panel = codePanel(CODE, 4.4);
  panel.mesh.position.set(-1.6, -1.6, 1.6);
  panel.mesh.rotation.y = 0.2;
  group.add(panel.mesh);
  return ({ u, len, t, voiceAt }) => {
    panel.show(smooth(voiceAt, voiceAt + 5, u), true);
    uTime.value = t * 0.8;
    uReveal.value = smooth(voiceAt + 3, voiceAt + 8, u) * 1.02;
    const k = smooth(0, len, u);
    const a = lerp(-0.25, 0.12, k);
    camera.position.set(2 + Math.sin(a) * 11, lerp(0.8, 0.2, k), Math.cos(a) * 11);
    camera.lookAt(lerp(2.0, 2.4, k), -0.2, 0);
    fog.density = 0.005;
    bloom.strength = 0.55;
  };
});
