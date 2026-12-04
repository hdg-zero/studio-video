// Renders scenes.json with three.js r160 in Chromium (SwiftShader WebGL2), set up like the
// TypeScript runtime (HalfFloat MSAA target, UnrealBloomPass, OutputPass with ACES): writes
// oracle/<name>.png. Run from a folder with playwright, three@0.160 and @fontsource installed:
//   cp scene-oracle.mjs <oracle>/ && node <oracle>/scene-oracle.mjs <this folder>
import { chromium } from 'playwright';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, dirname, extname } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = process.argv[2];
const root = dirname(fileURLToPath(import.meta.url));
const spec = JSON.parse(readFileSync(join(here, 'scenes.json'), 'utf8'));
const fonts = ['space-grotesk/600.css', 'jetbrains-mono/400.css']
  .map((f) => readFileSync(join(root, 'node_modules/@fontsource', f), 'utf8')
    .replace(/url\(\.\/([^)]+)\)/g, (_, p) => `url(/fontsource/${dirname(f)}/${p})`)).join('\n');

const browser = await chromium.launch({ args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist'] });
const page = await browser.newPage();
page.on('console', (m) => console.log('[page]', m.text()));
const types = { '.js': 'text/javascript', '.woff2': 'font/woff2', '.woff': 'font/woff', '.html': 'text/html' };
await page.route('http://oracle.local/**', (route) => {
  const url = new URL(route.request().url());
  let file;
  if (url.pathname === '/') return route.fulfill({ contentType: 'text/html', body: `<!doctype html><style>${fonts}</style>
<script type="importmap">{"imports":{"three":"/three/build/three.module.js","three/addons/":"/three/examples/jsm/"}}</script>` });
  if (url.pathname.startsWith('/three/')) file = join(root, 'node_modules', url.pathname);
  else if (url.pathname.startsWith('/fontsource/')) file = join(root, 'node_modules/@fontsource', url.pathname.slice(12));
  else return route.abort();
  return route.fulfill({ path: file, contentType: types[extname(file)] ?? 'application/octet-stream' });
});
await page.goto('http://oracle.local/');
const images = await page.evaluate(async (spec) => {
  const THREE = await import('three');
  const { EffectComposer } = await import('three/addons/postprocessing/EffectComposer.js');
  const { RenderPass } = await import('three/addons/postprocessing/RenderPass.js');
  const { UnrealBloomPass } = await import('three/addons/postprocessing/UnrealBloomPass.js');
  const { OutputPass } = await import('three/addons/postprocessing/OutputPass.js');
  await document.fonts.load('600 64px "Space Grotesk"', 'Vidéo');
  await document.fonts.load('400 64px "JetBrains Mono"', 'code');
  const dot = () => {
    const c = document.createElement('canvas'); c.width = c.height = 64;
    const g = c.getContext('2d'); const gr = g.createRadialGradient(32, 32, 0, 32, 32, 32);
    gr.addColorStop(0, 'rgba(255,255,255,1)'); gr.addColorStop(0.3, 'rgba(255,255,255,.7)'); gr.addColorStop(1, 'rgba(255,255,255,0)');
    g.fillStyle = gr; g.fillRect(0, 0, 64, 64); return new THREE.CanvasTexture(c);
  };
  const geometry = ([kind, ...a]) => ({
    box: () => new THREE.BoxGeometry(...a), sphere: () => new THREE.SphereGeometry(...a), plane: () => new THREE.PlaneGeometry(...a),
    icosahedron: () => new THREE.IcosahedronGeometry(...a), torusKnot: () => new THREE.TorusKnotGeometry(...a),
    torus: () => new THREE.TorusGeometry(...a),
  })[kind]();
  const material = (m) => {
    const p = {};
    for (const k of ['color', 'opacity', 'transparent', 'depthWrite', 'wireframe', 'roughness', 'metalness', 'emissive', 'emissiveIntensity', 'flatShading', 'size', 'sizeAttenuation', 'vertexColors', 'fog'])
      if (m[k] !== undefined) p[k] = m[k];
    if (m.side === 'double') p.side = THREE.DoubleSide;
    if (m.side === 'back') p.side = THREE.BackSide;
    if (m.blending === 'additive') p.blending = THREE.AdditiveBlending;
    if (m.map === 'dot') p.map = dot();
    return new ({ basic: THREE.MeshBasicMaterial, lambert: THREE.MeshLambertMaterial, standard: THREE.MeshStandardMaterial,
      line: THREE.LineBasicMaterial, points: THREE.PointsMaterial })[m.type](p);
  };
  const place = (o, s) => {
    if (s.position) o.position.set(...s.position);
    if (s.rotation) o.rotation.set(...s.rotation);
    if (s.scale) o.scale.set(...s.scale);
  };
  const out = {};
  for (const s of spec.scenes) {
    const renderer = new THREE.WebGLRenderer({ antialias: false, preserveDrawingBuffer: true });
    renderer.setPixelRatio(s.pixelRatio);
    renderer.setSize(s.width, s.height);
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = s.look.exposure;
    const scene = new THREE.Scene();
    scene.background = new THREE.Color(s.look.background);
    scene.fog = new THREE.FogExp2(s.look.background, s.look.fog);
    const camera = new THREE.PerspectiveCamera(s.camera.fov, s.width / s.height, 0.05, 500);
    camera.position.set(...s.camera.position);
    camera.lookAt(...s.camera.lookAt);
    for (const l of s.lights) {
      const light = l.type === 'ambient' ? new THREE.AmbientLight(l.color, l.intensity)
        : l.type === 'hemisphere' ? new THREE.HemisphereLight(l.sky, l.ground, l.intensity)
        : l.type === 'directional' ? new THREE.DirectionalLight(l.color, l.intensity)
        : new THREE.PointLight(l.color, l.intensity, l.distance, l.decay);
      if (l.position) light.position.set(...l.position);
      scene.add(light);
    }
    for (const o of s.objects) {
      let obj;
      if (o.type === 'mesh') obj = new THREE.Mesh(geometry(o.geometry), material(o.material));
      else if (o.type === 'instanced') {
        obj = new THREE.InstancedMesh(geometry(o.geometry), material(o.material), o.instances.length);
        const d = new THREE.Object3D();
        o.instances.forEach((it, i) => { place(d, it); d.updateMatrix(); obj.setMatrixAt(i, d.matrix); obj.setColorAt(i, new THREE.Color(it.color)); });
      } else if (o.type === 'sprite') {
        const h = 90; const c = document.createElement('canvas'); const g = c.getContext('2d');
        g.font = o.font; const w = Math.ceil(g.measureText(o.text).width) + 20;
        c.width = w; c.height = h; g.font = o.font; g.fillStyle = o.color; g.textBaseline = 'middle'; g.fillText(o.text, 10, h / 2);
        obj = new THREE.Sprite(new THREE.SpriteMaterial({ map: new THREE.CanvasTexture(c), transparent: true, depthWrite: false }));
        obj.scale.set((w / h) * o.size, o.size, 1);
      } else {
        const g = new THREE.BufferGeometry();
        g.setAttribute('position', new THREE.BufferAttribute(new Float32Array(o.positions), 3));
        if (o.colors) g.setAttribute('color', new THREE.BufferAttribute(new Float32Array(o.colors), 3));
        obj = new ({ points: THREE.Points, line: THREE.Line, lineSegments: THREE.LineSegments, lineLoop: THREE.LineLoop })[o.type](g, material(o.material));
      }
      place(obj, o);
      scene.add(obj);
    }
    const target = new THREE.WebGLRenderTarget(s.width * s.pixelRatio, s.height * s.pixelRatio, { type: THREE.HalfFloatType, samples: s.msaa });
    const composer = new EffectComposer(renderer, target);
    composer.setPixelRatio(s.pixelRatio);
    composer.setSize(s.width, s.height);
    composer.addPass(new RenderPass(scene, camera));
    composer.addPass(new UnrealBloomPass(new THREE.Vector2(s.width, s.height), s.look.bloom, 0.6, 0.55));
    composer.addPass(new OutputPass());
    composer.render();
    out[s.name] = renderer.domElement.toDataURL('image/png');
    renderer.dispose();
  }
  return out;
}, spec);
for (const [name, url] of Object.entries(images)) writeFileSync(join(here, 'oracle', `${name}.png`), Buffer.from(url.split(',')[1], 'base64'));
console.log('ok', Object.keys(images));
await browser.close();
