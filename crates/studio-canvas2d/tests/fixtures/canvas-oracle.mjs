// Draws canvas-cases.json in Chromium with the capsules' @fontsource faces; writes oracle/*.png
// and oracle/measure.json. Run from a folder with playwright and @fontsource installed:
//   cp canvas-oracle.mjs <oracle>/ && node <oracle>/canvas-oracle.mjs <this folder>
import { chromium } from 'playwright';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = process.argv[2];
const root = dirname(fileURLToPath(import.meta.url));
const spec = JSON.parse(readFileSync(join(here, 'canvas-cases.json'), 'utf8'));
const faces = ['space-grotesk/300.css', 'space-grotesk/400.css', 'space-grotesk/500.css', 'space-grotesk/600.css',
  'space-grotesk/700.css', 'jetbrains-mono/400.css', 'jetbrains-mono/600.css'];
const css = faces.map((f) => {
  const file = join(root, 'node_modules/@fontsource', f);
  const base = pathToFileURL(dirname(file)).href + '/';
  return readFileSync(file, 'utf8').replace(/url\(\.\/([^)]+)\)/g, (_, p) => `url(${base}${p})`);
}).join('\n');
const page = await (await chromium.launch()).newPage();
await page.goto(pathToFileURL(join(here, 'canvas-cases.json')).href);
await page.setContent(`<style>${css}</style>`);
const result = await page.evaluate(async ({ spec }) => {
  for (const f of ['300', '400', '500', '600', '700']) await document.fonts.load(`${f} 20px "Space Grotesk"`, 'aéőệ—Å');
  for (const f of ['400', '600']) await document.fonts.load(`${f} 20px "JetBrains Mono"`, 'aé');
  const images = {};
  for (const c of spec.cases) {
    const canvas = document.createElement('canvas');
    canvas.width = c.width; canvas.height = c.height;
    const ctx = canvas.getContext('2d');
    for (const [name, ...a] of c.calls) {
      if (name === 'radial' || name === 'linear') {
        const g = name === 'radial' ? ctx.createRadialGradient(...a[0]) : ctx.createLinearGradient(...a[0]);
        for (const [o, col] of a[1]) g.addColorStop(o, col);
        ctx.fillStyle = g;
      } else if (typeof ctx[name] === 'function') ctx[name](...a);
      else ctx[name] = a[0];
    }
    images[c.name] = canvas.toDataURL('image/png');
  }
  const ctx = document.createElement('canvas').getContext('2d');
  const widths = spec.measure.map(([font, text]) => { ctx.font = font; return ctx.measureText(text).width; });
  return { images, widths };
}, { spec });
for (const [name, url] of Object.entries(result.images)) {
  writeFileSync(join(here, 'oracle', `${name}.png`), Buffer.from(url.split(',')[1], 'base64'));
}
writeFileSync(join(here, 'oracle', 'measure.json'), JSON.stringify(result.widths, null, 1) + '\n');
console.log('ok', Object.keys(result.images).length, 'images', result.widths);
process.exit(0);
