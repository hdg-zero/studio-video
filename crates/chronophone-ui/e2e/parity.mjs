// UI parity: the same scenarios on the TypeScript front-end (`packages/ui/dist` of the TypeScript
// studio) and on the Rust front-end (`ui/dist`), each served by `studio ui` on its own copy
// of the same projects. Only the front-end differs, so everything it produces must match:
//
// - the requests that change something (method, path, JSON body);
// - capsule.json as written, byte for byte (key order included);
// - the text of the page at each checkpoint, once the documented wording changes are applied;
// - the screenshots, within a small tolerance (relative times, documented wording).
//
// The assistant runs against a fake OpenRouter on 127.0.0.1 (scripted answers, never the real,
// paid API), through a second server on the same projects started with a test key: the other
// scenarios keep the screens of a studio without key.
//
// Run by `cargo xtask ui-parity`, which builds both binaries first. Environment:
// STUDIO_ORACLE_HOME (the TypeScript studio, built, with its node_modules: its Playwright is
// used), CHRONOPHONE_BIN (the release binary), STUDIO_CHROMIUM (optional browser executable),
// UI_PARITY_OUT (folder for screenshots and the report, default target/ui-parity).

import { spawn, execFileSync } from 'node:child_process';
import http from 'node:http';
import { createRequire } from 'node:module';
import { cp, mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '../../..');
const oracle = process.env.STUDIO_ORACLE_HOME;
const bin = process.env.CHRONOPHONE_BIN ?? path.join(repo, 'target/release/chronophone');
if (!oracle) {
  console.error('✗ STUDIO_ORACLE_HOME doit désigner le studio TypeScript (construit, avec node_modules)');
  process.exit(1);
}
const { chromium } = createRequire(path.join(oracle, 'package.json'))('playwright');

/** Wording the Rust front-end changes on purpose (docs/adr/0021-interface-web-en-rust.md). */
const WORDING = [
  ['Diagnostic en cours (Chromium, GPU, ffmpeg, Python)…', 'Diagnostic en cours (GPU, ffmpeg, compilateur Rust)…'],
  [
    'Rendu sur CPU : environ 1 image/s par worker. Voir docs/performance.md pour activer le GPU sous Arch Linux.',
    'Rendu sur rasteriseur logiciel : nettement plus lent. Voir docs/performance.md pour activer le GPU sous Arch Linux.',
  ],
  ['nombre de navigateurs', 'nombre de workers'],
  ['Rendu WebGL', 'Rendu'],
  ['Navigateurs en parallèle', 'Workers en parallèle'],
  ['CPU (SwiftShader)', 'CPU (rasteriseur logiciel)'],
  [' · WebGL : ', ' · rendu : '],
  // the tool's name (ADR 0023)
  ['Studio vidéo', 'Chronophone'],
];

/** Where both sides keep their projects. */
const base = await mkdtemp(path.join(tmpdir(), 'ui-parity-'));

/** Text that changes with the time of the run. */
const normalise = (text) =>
  text
    .replace(/à l’instant|il y a \d+ (minutes?|heures?|jours?)|hier|avant-hier/g, '<quand>')
    .replace(/\b\d\d:\d\d:\d\d\b/g, '<heure>')
    .replace(/[ \t]+\n/g, '\n');

const canon = (side, text) => {
  let t = normalise(text)
    .split(`${base}/${side}/`)
    .join('<dossier>/')
    .replace(/ · \d+(,\d)? s\n/g, ' · <durée>\n')
    .replace(/[0-9a-f]{16}\.so\b/g, '<bibliothèque>.so')
    .replace(/ en \d+s \([\d.]+ i\/s\)/g, ' en <durée> (<débit>)')
    .replace(/ · audio (oui|non) · \d+s$/gm, ' · audio $1 · <durée>');
  if (side === 'ts') {
    for (const [a, b] of WORDING) t = t.split(a).join(b);
    t = t.replace(/\bstudio (?=(new|short|projects|status|tts|voices|voicecheck|timeline|music|stills|build|preview|render|make|check|clean|doctor|schema|ui|help)\b)/g, 'chronophone ');
  }
  return t;
};

async function freePort() {
  const net = await import('node:net');
  return new Promise((resolve) => {
    const s = net.createServer().listen(0, '127.0.0.1', () => {
      const { port } = s.address();
      s.close(() => resolve(port));
    });
  });
}

/**
 * A fake OpenRouter: the model list, and a scripted answer per question (the last user message).
 * Each answer is streamed in small pieces, then its usage.
 */
const ANSWERS = [
  [
    /^Relis toute la narration/,
    'Le surtitre peut annoncer le sujet.\n\n```studio-edits\n{"edits":[{"op":"set","path":"kicker","value":"Proposé par l’assistant"}]}\n```\n\nValidez pour l’appliquer.',
  ],
  [/^Bonjour/, '**Bonjour** ! Je peux :\n\n- relire la narration ;\n- écrire une scène, avec `define_scene`.\n\n1. un\n2. deux'],
];
async function fakeOpenRouter() {
  const server = http.createServer((req, res) => {
    if (req.url.endsWith('/models')) {
      res.end(JSON.stringify({ data: [{ id: 'anthropic/claude-sonnet-9', name: 'Sonnet 9', created: 2, pricing: { prompt: '0.000003', completion: '0.000015' } }] }));
      return;
    }
    let body = '';
    req.on('data', (c) => (body += c));
    req.on('end', () => {
      const messages = JSON.parse(body).messages;
      const question = [...messages].reverse().find((m) => m.role === 'user')?.content ?? '';
      const text = ANSWERS.find(([re]) => re.test(question))?.[1] ?? 'Rien à proposer.';
      res.writeHead(200, { 'content-type': 'text/event-stream' });
      for (let i = 0; i < text.length; i += 24)
        res.write(`data: ${JSON.stringify({ model: 'anthropic/claude-sonnet-9', choices: [{ delta: { content: text.slice(i, i + 24) } }] })}\n\n`);
      const usage = { prompt_tokens: 1000, completion_tokens: 50, prompt_tokens_details: { cached_tokens: 800 }, cost: 0.001 };
      res.end(`data: ${JSON.stringify({ choices: [{ delta: {}, finish_reason: 'stop' }], usage })}\n\ndata: [DONE]\n\n`);
    });
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  return { server, url: `http://127.0.0.1:${server.address().port}` };
}

/** Starts `studio ui`; resolves once it listens. */
async function serve(name, root, env) {
  const port = await freePort();
  const server = spawn(bin, ['ui', '--port', String(port)], { env, cwd: root, stdio: ['ignore', 'ignore', 'pipe'] });
  await new Promise((resolve, reject) => {
    let seen = '';
    server.stderr.on('data', (d) => {
      seen += d;
      if (seen.includes('interface : http')) resolve();
    });
    server.on('exit', (c) => reject(new Error(`${name} : serveur arrêté (${c}) : ${seen}`)));
  });
  return { server, url: `http://127.0.0.1:${port}` };
}

/** A side: its projects folder, its server, and a server with a key for the assistant. */
async function setup(name, dist, base, openrouter) {
  const root = path.join(base, name);
  const projects = path.join(root, 'projects');
  await mkdir(projects, { recursive: true });
  const env = { ...process.env, STUDIO_PROJECTS: projects, STUDIO_UI_DIST: dist, NO_COLOR: '1' };
  for (const k of ['OPENROUTER_API_KEY', 'OR_KEY', 'key_or', 'BRAVE_API_KEY', 'TAVILY_API_KEY', 'STUDIO_AI_MODEL']) delete env[k];
  execFileSync(bin, ['new', 'demo', '--title', 'Démo de l’interface'], { env, cwd: root, stdio: 'ignore' });
  await mkdir(path.join(projects, 'demo/media'), { recursive: true });
  await cp(path.join(repo, 'projects/studio-demo/media/fractale.jpg'), path.join(projects, 'demo/media/fractale.jpg'));
  const main = await serve(name, root, env);
  const ai = await serve(`${name} (assistant)`, root, {
    ...env,
    OPENROUTER_API_KEY: 'test-only',
    OPENROUTER_BASE_URL: openrouter.url,
    NO_PROXY: '127.0.0.1',
    no_proxy: '127.0.0.1',
  });
  return { name, root, projects, servers: [main.server, ai.server], url: main.url, aiUrl: ai.url };
}

const capsule = (side, project = 'demo') => readFile(path.join(side.projects, project, 'capsule.json'), 'utf8');

// —— helpers on a page ——
const saved = async (page) => {
  await page.waitForTimeout(1000);
  await page.waitForFunction(() => /Enregistré/.test(document.querySelector('.save-state')?.textContent ?? ''), null, {
    timeout: 10_000,
  });
};
const seg = (page, i) => page.locator(`#seg-${i}`);
const field = (scope, label) => scope.locator('label').filter({ has: scope.page().locator(`span:text-is("${label}")`) });
const settingsField = (page, label) =>
  page.locator('label.field').filter({ has: page.locator(`.field-label:text-is("${label}")`) });
const menu = async (page, i, which, item) => {
  await seg(page, i).locator('.menu').nth(which).locator('> button').click();
  await seg(page, i).locator(`.menu-list button:has-text("${item}")`).click();
};
/** Waits for the dock to show `label · project` ended; fails unless it is done. */
async function jobDone(page, label) {
  const handle = await page.waitForFunction(
    (l) => {
      const t = document.querySelector('.dock-bar')?.textContent ?? '';
      const m = t.match(new RegExp(`${l} · (terminé|échec|annulé)(.*)`));
      return m && `${m[1]}${m[2]}`;
    },
    label,
    { timeout: 300_000 },
  );
  const end = await handle.jsonValue();
  if (!end.startsWith('terminé')) throw new Error(`${label} : ${end}`);
}

/** The scenarios; `snap(label)` records what must match. */
const SCENARIOS = [
  async function accueil({ page, snap }) {
    await page.goto('/#/');
    await page.waitForSelector('.project-card');
    await page.waitForSelector('.checks li.ok', { timeout: 60_000 });
    await snap('accueil');
    await page.click('button.new-project');
    await page.fill('.new-project-form input', 'Ma capsule d’essai');
    await page.selectOption('.new-project-form select', 'vertical');
    await snap('nouveau projet, formulaire');
    await page.click('.new-project-form button[type=submit]');
    await page.waitForFunction(() => location.hash === '#/ma-capsule-d-essai/ecrire');
    await page.waitForSelector('.segment');
    await snap('nouveau projet, créé', 'ma-capsule-d-essai');
  },

  async function ecrire({ page, snap }) {
    await page.goto('/#/demo/ecrire');
    await page.waitForSelector('#seg-2');
    await seg(page, 0).locator('textarea').fill('Pourquoi le ciel est-il bleu ?');
    await seg(page, 0).locator('.segment-meta input').nth(0).fill('Le ciel <small>bleu</small>');
    await seg(page, 0).locator('.segment-meta input').nth(1).fill('Optique');
    await seg(page, 1).locator('.mood-select select').selectOption('suspense');
    await saved(page);
    await snap('écrire, champs');
    await menu(page, 0, 1, 'Insérer un segment après');
    await page.waitForTimeout(200);
    await page.keyboard.type('Un segment ajouté.');
    await menu(page, 3, 1, 'Monter');
    await saved(page);
    await snap('écrire, insertion et déplacement');
    page.once('dialog', (d) => d.accept());
    await menu(page, 3, 1, 'Supprimer');
    await saved(page);
    await snap('écrire, suppression');
  },

  async function plans({ page, snap }) {
    await page.goto('/#/demo/ecrire');
    await page.waitForSelector('#seg-2');
    await seg(page, 0).locator('.visual-types button:has-text("Chiffre")').click();
    await field(seg(page, 0), 'Valeur').locator('input').fill('42');
    await field(seg(page, 0), 'Après').locator('input').fill('%');
    await field(seg(page, 0), 'Légende').locator('input').fill('des photons');
    await seg(page, 1).locator('.visual-types button:has-text("Liste")').click();
    await field(seg(page, 1), 'Points (un par ligne, 7 au plus)').locator('textarea').fill('un\ndeux\n\n trois ');
    await field(seg(page, 1), 'Numérotés').locator('input').check();
    await seg(page, 2).locator('.visual-types button:has-text("Graphique")').click();
    await field(seg(page, 2), 'Données (« étiquette : valeur », une par ligne)').locator('textarea').fill('Afrique : 2 140,5\nEurope : 12');
    await field(seg(page, 2), 'Forme').locator('select').selectOption('line');
    await saved(page);
    await snap('plans sans code');
    await seg(page, 2).locator('.visual-types button:has-text("Image")').click();
    await field(seg(page, 2), 'Mouvement').locator('select').selectOption('pan-left');
    await field(seg(page, 2), 'Cadrage').locator('select').selectOption('contain');
    await seg(page, 1).locator('.visual-types button:has-text("Scène 3D")').click();
    await saved(page);
    await page.waitForSelector('#seg-2 img.media-thumb');
    await snap('plans, image et retour à la scène');
  },

  async function erreurs({ page, snap }) {
    await page.goto('/#/demo/ecrire');
    await page.waitForSelector('#seg-2');
    await seg(page, 0).locator('input.segment-id').fill('Mauvais Id');
    await page.waitForFunction(() => /Erreurs à corriger/.test(document.querySelector('.save-state')?.textContent ?? ''), null, {
      timeout: 10_000,
    });
    await snap('capsule invalide');
    await seg(page, 0).locator('input.segment-id').fill('accroche');
    await saved(page);
    await snap('capsule corrigée');
  },

  async function reglages({ page, snap }) {
    await page.goto('/#/demo/reglages');
    await page.waitForSelector('.settings-section');
    await settingsField(page, 'Titre').locator('input').fill('Le ciel bleu');
    await settingsField(page, 'Accent').locator('input').fill('#ff3366');
    await settingsField(page, 'Halo (bloom)').locator('input').evaluate((el) => {
      el.value = '1.25';
      el.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await settingsField(page, 'Anticrénelage').locator('select').selectOption('4');
    await settingsField(page, 'Images/s').locator('input').fill('24');
    await settingsField(page, 'Lecture estimée (car./s)').locator('input').fill('15.5');
    await saved(page);
    await settingsField(page, 'Lecture estimée (car./s)').locator('input').fill('');
    await saved(page);
    await snap('réglages');
    await page.goto('/#/demo/musique');
    await page.waitForSelector('.mood-track');
    await settingsField(page, 'Tonique').locator('select').selectOption('60');
    await settingsField(page, 'Mode').locator('select').selectOption('true');
    await settingsField(page, 'Musique').locator('input').uncheck();
    await settingsField(page, 'Musique').locator('input').check();
    await saved(page);
    await snap('réglages de la musique');
    await page.goto('/#/demo/voix');
    await page.click('button:has-text("Changer de voix")');
    await settingsField(page, 'Requêtes en parallèle').locator('input').fill('2');
    await saved(page);
    await snap('réglages de la voix');
  },

  async function etapes({ page, snap }) {
    await page.goto('/#/demo/voix');
    await page.click('button:has-text("Continuer sans voix")');
    await jobDone(page, 'Timeline · demo');
    await snap('voix : durées estimées');
    await page.goto('/#/demo/musique');
    await page.click('.step-actions button');
    await jobDone(page, 'Musique · demo');
    await page.waitForSelector('audio.audio');
    await snap('musique composée');
    await page.goto('/#/demo/verifier');
    await page.waitForFunction(
      () =>
        /(WebGL|rendu) : /.test(document.querySelector('.preview p.small')?.textContent ?? '') ||
        document.querySelector('.stage-error'),
      null,
      { timeout: 120_000 },
    );
    const stageError = await page.locator('.stage-error').count();
    if (stageError) console.error(`    erreur de l’aperçu : ${await page.locator('.stage-error pre').innerText()}`);
    const bar = await page.locator('.scrubber').boundingBox();
    await page.mouse.click(bar.x + bar.width / 2, bar.y + bar.height / 2);
    await page.keyboard.press('ArrowRight');
    await snap('aperçu, déplacement');
    await page.click('.step-actions button');
    await jobDone(page, 'Planche · demo');
    await page.waitForSelector('.sheet-tile');
    await page.locator('.sheet-tile').nth(1).click();
    await snap('planche contact');
    await page.goto('/#/demo/exporter');
    await page.click('.render-form summary');
    await page.click('.render-form .chip:has-text("accroche")');
    await page.click('.render-form button:has-text("Brouillon avec ces options")');
    await jobDone(page, 'Rendu brouillon · demo');
    await page.waitForSelector('video.player');
    await snap('rendu partiel');
    await page.click('.dock-bar button:has-text("Journal")');
    await page.waitForSelector('.job-list li');
    await snap('journal', 'demo', '.dock');
  },

  async function assistant({ page, snap, side }) {
    await page.goto(`${side.aiUrl}/#/demo/ecrire`);
    await page.waitForSelector('#seg-0');
    if (!(await page.locator('aside.assistant').count())) await page.click('.project-heading button:has-text("Assistant")');
    await page.waitForSelector('.assistant-suggestions .suggestion');
    await page.waitForFunction(() => document.querySelector('.assistant-model input')?.placeholder === 'anthropic/claude-sonnet-9');
    await snap('assistant, conversation vide', 'demo', 'aside.assistant');
    await page.click('.assistant-suggestions .suggestion:has-text("Relire la narration")');
    await page.waitForSelector('.proposal .proposal-option');
    await page.waitForSelector('.msg-model');
    await snap('assistant, proposition vérifiée', 'demo', 'aside.assistant');
    await page.locator('.proposal-option input').uncheck();
    await page.click('.proposal button:has-text("Valider")');
    await page.waitForSelector('.proposal-done');
    await page.waitForFunction(() => !document.querySelector('.toast'), null, { timeout: 10_000 });
    await snap('assistant, proposition appliquée', 'demo', 'aside.assistant');
    await page.click('.proposal button:has-text("Annuler ces modifications")');
    await page.waitForFunction(() => /Annulé/.test(document.querySelector('.proposal-head')?.textContent ?? ''));
    await page.waitForFunction(() => !document.querySelector('.toast'), null, { timeout: 10_000 });
    await snap('assistant, proposition annulée', 'demo', 'aside.assistant');
    await page.fill('.assistant-input textarea', 'Bonjour, que sais-tu faire ?');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => document.querySelectorAll('.msg-model').length === 2);
    await snap('assistant, réponse en Markdown', 'demo', 'aside.assistant');
    // kept in this browser: a reload shows the same conversation
    await page.reload();
    await page.waitForFunction(() => document.querySelectorAll('.msg-model').length === 2);
    await snap('assistant, conversation gardée', 'demo', 'aside.assistant');
  },
];

/** Runs every scenario on one side. */
async function run(browser, side, out) {
  const context = await browser.newContext({ baseURL: side.url, viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  const requests = [];
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => m.type() === 'error' && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
  page.on('request', (r) => {
    const url = new URL(r.url());
    if (r.method() === 'GET' || !url.pathname.startsWith('/api/')) return;
    let body = r.postData();
    try {
      body = body ? JSON.parse(body) : null;
    } catch {
      body = `${body.length} octets`;
    }
    // undo keys and job ids are random
    if (body) body = JSON.parse(JSON.stringify(body).replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, '<id>'));
    requests.push({ method: r.method(), path: url.pathname.replace(/[0-9a-f-]{36}/, '<id>') + url.search, body });
  });
  const snaps = [];
  let n = 0;
  for (const scenario of SCENARIOS) {
    const snap = async (label, project = 'demo', scope = '.main') => {
      await page.waitForTimeout(300);
      const text = await page.locator(scope).first().innerText();
      const file = path.join(out, `${side.name}-${String(++n).padStart(2, '0')}.png`);
      await page.screenshot({ path: file });
      snaps.push({ label, text: canon(side.name, text), capsule: await capsule(side, project), file });
    };
    const t0 = Date.now();
    await scenario({ page, snap, side });
    console.error(`  ${side.name} · ${scenario.name} (${((Date.now() - t0) / 1000).toFixed(1)} s)`);
  }
  await context.close();
  return { snaps, requests, errors };
}

/** Share of pixels that differ between two screenshots (computed in the browser). */
async function pixelDiff(browser, a, b) {
  const page = await browser.newPage();
  const [da, db] = await Promise.all([readFile(a), readFile(b)]);
  const ratio = await page.evaluate(
    async ([x, y]) => {
      const load = async (b64) => {
        const img = new Image();
        img.src = `data:image/png;base64,${b64}`;
        await img.decode();
        const c = new OffscreenCanvas(img.width, img.height);
        const g = c.getContext('2d');
        g.drawImage(img, 0, 0);
        return g.getImageData(0, 0, img.width, img.height);
      };
      const [p, q] = await Promise.all([load(x), load(y)]);
      if (p.width !== q.width || p.height !== q.height) return 1;
      let diff = 0;
      for (let i = 0; i < p.data.length; i += 4) {
        const d = Math.max(
          Math.abs(p.data[i] - q.data[i]),
          Math.abs(p.data[i + 1] - q.data[i + 1]),
          Math.abs(p.data[i + 2] - q.data[i + 2]),
        );
        if (d > 24) diff++;
      }
      return diff / (p.width * p.height);
    },
    [da.toString('base64'), db.toString('base64')],
  );
  await page.close();
  return ratio;
}

/** First line where two texts differ, for the report. */
function firstDiff(a, b) {
  const la = a.split('\n');
  const lb = b.split('\n');
  for (let i = 0; i < Math.max(la.length, lb.length); i++)
    if (la[i] !== lb[i]) return `ligne ${i + 1}\n    ts : ${JSON.stringify(la[i])}\n    rs : ${JSON.stringify(lb[i])}`;
  return '';
}

const out = process.env.UI_PARITY_OUT ?? path.join(repo, 'target/ui-parity');
await mkdir(out, { recursive: true });
const openrouter = await fakeOpenRouter();
const sides = [
  await setup('ts', path.join(oracle, 'packages/ui/dist'), base, openrouter),
  await setup('rs', path.join(repo, 'ui/dist'), base, openrouter),
];
const browser = await chromium.launch(process.env.STUDIO_CHROMIUM ? { executablePath: process.env.STUDIO_CHROMIUM } : {});
let failures = 0;
const fail = (msg) => {
  failures++;
  console.error(`✗ ${msg}`);
};
try {
  const [ts, rs] = [await run(browser, sides[0], out), await run(browser, sides[1], out)];
  for (const [name, r] of [
    ['ts', ts],
    ['rs', rs],
  ])
    for (const e of r.errors) fail(`${name} : erreur dans la page : ${e}`);
  const report = [];
  for (let i = 0; i < Math.max(ts.snaps.length, rs.snaps.length); i++) {
    const a = ts.snaps[i];
    const b = rs.snaps[i];
    if (!a || !b) {
      fail(`point de contrôle ${i + 1} absent d’un côté`);
      continue;
    }
    const ratio = await pixelDiff(browser, a.file, b.file);
    report.push(`${String(i + 1).padStart(2)} ${a.label.padEnd(36)} pixels différents : ${(100 * ratio).toFixed(2)} %`);
    if (a.text !== b.text) fail(`« ${a.label} » : texte différent, ${firstDiff(a.text, b.text)}`);
    if (a.capsule !== b.capsule) fail(`« ${a.label} » : capsule.json différent\n${firstDiff(a.capsule, b.capsule)}`);
    if (ratio > 0.02) fail(`« ${a.label} » : captures trop différentes (${(100 * ratio).toFixed(2)} %)`);
  }
  if (ts.requests.length !== rs.requests.length)
    fail(`requêtes : ${ts.requests.length} côté TypeScript, ${rs.requests.length} côté Rust`);
  for (let i = 0; i < Math.min(ts.requests.length, rs.requests.length); i++) {
    const a = ts.requests[i];
    const b = rs.requests[i];
    if (a.method !== b.method || a.path !== b.path || !isDeepStrictEqual(a.body, b.body))
      fail(`requête ${i + 1} : ts ${a.method} ${a.path} ${JSON.stringify(a.body)}\n    rs ${b.method} ${b.path} ${JSON.stringify(b.body)}`);
  }
  report.push(`${ts.requests.length} requêtes de modification comparées, ${ts.snaps.length} points de contrôle`);
  await writeFile(path.join(out, 'rapport.txt'), `${report.join('\n')}\n`);
  console.error(report.join('\n'));
  console.error(`captures : ${out}`);
} finally {
  await browser.close();
  for (const s of sides) for (const server of s.servers) server.kill();
  openrouter.server.close();
  await rm(base, { recursive: true, force: true }).catch(() => undefined);
}
if (failures) {
  console.error(`✗ parité de l’interface : ${failures} écart(s)`);
  process.exit(1);
}
console.error('✓ parité de l’interface : mêmes requêtes, même capsule.json, mêmes textes');
