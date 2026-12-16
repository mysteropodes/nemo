'use strict';
// Leftover language labels on native projects: "(not saved)" (project.js), "<tool> — Options" (timeline.js props header), the native
// AE camera and Rive export refusals, and the "Select frames" button's refresh on a language switch. Every caller below is the real
// production source (module, or the very source line of the legacy file); the SM is the real runtime over the real tables.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const SRC = path.join(__dirname, '..', 'src', 'js'), AD = path.join(SRC, 'adapters');
const read = (...p) => fs.readFileSync(path.join(...p), 'utf8');
const Runtime = require('../src/js/adapters/i18n-runtime.js'), Selection = require('../src/js/adapters/native-frame-cell-selection.js');
const Rive = require('../src/js/adapters/native-main-rive-export.js'), Camera = require('../src/js/adapters/native-main-ae-camera-export.js');

function baseTables() {
  let captured = null; const sandbox = { window: { NemoI18nRuntime: { install(_, I) { captured = I; } } }, document: {}, localStorage: {} };
  vm.runInNewContext(read(SRC, 'i18n.js'), sandbox); return captured;
}
function loadedNative() {
  const window = {}, sandbox = { window };
  for (const f of ['i18n-native.js', 'i18n-native-ui.js', 'i18n-native-text.js', 'i18n-native-select.js', 'i18n-native-labels.js']) vm.runInNewContext(read(AD, f), sandbox);
  return window.NemoNativeI18nNative || window.NemoI18nNative;
}
// The real runtime, language switchable at run time exactly like SM.setLanguage; applyI18n runs the SM.afterI18n hooks.
function page(lang) {
  const node = { style: {}, classList: { toggle() {}, add() {}, remove() {} }, setAttribute() {}, addEventListener() {} };
  const root = { state: { language: lang }, SM: {}, NemoI18nNative: loadedNative() }, store = { 'nemo-lang': lang };
  const doc = { readyState: 'complete', querySelectorAll: () => [], getElementById: () => null, querySelector: () => null, documentElement: node, body: node, addEventListener() {} };
  Runtime.install({ root, document: doc, state: () => root.state, storage: () => ({ getItem: (k) => store[k], setItem: (k, v) => { store[k] = v; } }) }, baseTables());
  return root.SM;
}
function withSM(SM, fn) {
  const had = Object.getOwnPropertyDescriptor(globalThis, 'SM');
  if (SM === undefined) delete globalThis.SM; else globalThis.SM = SM;
  const restore = () => { if (had) Object.defineProperty(globalThis, 'SM', had); else delete globalThis.SM; };
  let r; try { r = fn(); } catch (e) { restore(); throw e; }
  if (r && typeof r.then === 'function') return r.finally(restore);
  restore(); return r;
}

// ---- the title / status label: the real getCurrentLabel and updateCurrentLabel lines of project.js
function projectLabel(SM, name) {
  const src = read(SRC, 'project.js');
  const upd = src.match(/function updateCurrentLabel\(\)\{[\s\S]*?\n  \}/)[0], get = src.match(/function getCurrentLabel\(\)\{[\s\S]*?\n  \}/)[0];
  const el = { textContent: '', title: '' };
  const f = vm.runInNewContext(`var currentPath=null,currentName=${JSON.stringify(name)};${upd};${get};({upd:updateCurrentLabel,get:getCurrentLabel})`,
    { SM, document: { getElementById: () => el } });
  f.upd(); return { menu: f.get(), panel: el.textContent };
}
test('"(not saved)" is translated in the title/status label and the menu label, English without a table', () => {
  const want = { en: 'Untitled 2 (not saved)', fr: 'Untitled 2 (non enregistré)', ja: 'Untitled 2 （未保存）', es: 'Untitled 2 (sin guardar)' };
  for (const [lang, text] of Object.entries(want)) {
    const r = projectLabel(page(lang), 'Untitled 2'); assert.deepEqual(r, { menu: text, panel: text }, lang);
  }
  assert.equal(projectLabel({ t: (k) => k }, 'A').menu, 'A (not saved)');
});

// ---- the props header: the real two lines of timeline.js
test('"<tool> — Options" is translated for every tool and for Rig, through the real timeline.js lines', () => {
  const lines = read(SRC, 'timeline.js').split('\n').filter((l) => /hdrText=SM\.t\('\{tool\} — Options'\)/.test(l)).map((l) => l.trim());
  assert.equal(lines.length, 2);
  const labels = read(SRC, 'timeline.js').match(/^var TOOL_LABELS=\{.*\};$/m)[0];
  const header = (SM, tool) => vm.runInNewContext(`var hdrText,state={tool:${JSON.stringify(tool)}};${labels};${lines[1]};hdrText`, { SM });
  const rig = (SM) => vm.runInNewContext(`var hdrText;${lines[0]};hdrText`, { SM });
  assert.equal(header(page('en'), 'draw'), 'Draw — Options');
  assert.equal(header(page('fr'), 'draw'), 'Dessin — Options');
  assert.equal(header(page('ja'), 'draw'), '描画 — オプション');
  assert.equal(header(page('es'), 'fillbrush'), 'Pincel de relleno — Opciones');
  for (const tool of ['draw', 'pen', 'eraser', 'fillbrush', 'line', 'rect', 'ellipse', 'fill']) for (const lang of ['fr', 'ja', 'es']) {
    const h = header(page(lang), tool), english = header(page('en'), tool).split(' — ')[0];
    assert.ok(!h.includes(english) || english === 'Rectangle' || english === 'Ellipse', `${lang} ${tool}: ${h}`);
  }
  assert.equal(rig(page('fr')), 'Rig — Options'); assert.equal(rig(page('es')), 'Rig — Opciones'); assert.equal(rig(page('ja')), 'リグ — オプション');
  assert.equal(header({ t: (k) => k }, 'pen'), '{tool} — Options'.replace('{tool}', 'Pen'));
});

// ---- the native AE camera refusals, through the real adapter and the real contract over a fake native owner
const PIN = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 7, documentSnapshotId: 's7' };
function cameraRead({ refused, session = true }) {
  const info = { ...PIN }, presentation = { ...PIN, contextId: undefined };
  delete presentation.contextId;
  const context = { readPresentedObjectSession: () => ({ presentation }), dispatch: async (r) => ({ apiVersion: 2, requestId: r.requestId, instanceId: 'i', documentId: 'd',
    contentRevision: 7, ok: true, result: { instanceId: 'i', documentId: 'd', atRevision: 7, documentSnapshotId: 's7', contextId: 'scene-root',
      result: { kind: 'aeCameraScriptRefused', reason: 'noActiveCamera' } } }) };
  const owner = { isActive: () => true, info: () => info, requestId: () => 'r1', runResourceQuery: async (fn) => fn(context) };
  return Camera.create({ authority: () => true, currentSession: () => (session ? owner : { isActive: () => true, info: () => info }) }).read();
}
test('the native AE camera refusals are translated by the real adapter; English without a table', async () => {
  const noCam = { fr: 'Aucun calque caméra actif — rien à exporter.', ja: '有効なカメラレイヤーがありません — 書き出す内容がありません。',
    es: 'No hay ninguna capa de cámara activa: nada que exportar.', en: 'No active camera layer — nothing to export.' };
  for (const [lang, text] of Object.entries(noCam)) {
    await withSM(page(lang), async () => {
      assert.deepEqual(await cameraRead({ refused: true }), { ok: false, error: text }, lang);
      const unavailable = await cameraRead({ session: false });
      assert.equal(unavailable.unavailable, true);
      assert.equal(lang === 'en' ? unavailable.error.startsWith('After Effects camera export') : !/^After Effects camera export/.test(unavailable.error), true, unavailable.error);
    });
  }
  await withSM(undefined, async () => assert.equal((await cameraRead({ refused: true })).error, noCam.en));
});

// ---- the native Rive refusals, run through the real adapter
test('the Rive desktop-only, progress and unreachable messages are translated; English without a table', async () => {
  const run = (available, exportRive) => Rive.create({ authority: () => ({ isActive: () => true, exportRive }), available: () => available, range: () => ({ start: 0, end: 1 }) }).run;
  const unreachable = async () => { throw Object.assign(new Error('refused'), { details: { reason: 'rive_editor_unavailable' } }); };
  for (const [lang, desk, conn, unr] of [
    ['fr', 'Disponible uniquement dans l’app Nemo (pas dans l’aperçu navigateur).', 'Connexion à Rive Editor…', 'Impossible de joindre Rive Editor'],
    ['ja', 'Nemoアプリでのみ利用できます（ブラウザプレビューでは利用できません）。', 'Rive Editorに接続中…', 'Rive Editorに接続できません'],
    ['es', 'Solo disponible en la app Nemo (no en la vista previa del navegador).', 'Conectando con Rive Editor…', 'No se puede conectar con Rive Editor'],
    ['en', 'Only available in the Nemo app (not in the browser preview).', 'Connecting to Rive Editor…', 'Cannot reach Rive Editor']]) {
    await withSM(page(lang), async () => {
      assert.deepEqual(await run(false, async () => ({}))({}), { ok: false, error: desk }, lang);
      const lines = []; const r = await run(true, unreachable)({ onRiveProgress: (l) => lines.push(l) });
      assert.deepEqual(lines, [conn], lang); assert.ok(r.error.startsWith(unr) && r.error.endsWith('refused'), r.error);
      assert.ok(lang === 'en' || !/Open Rive|then try again|Ouvre /.test(r.error), r.error);
    });
  }
  await withSM(undefined, async () => assert.equal((await run(false, async () => ({}))({})).error, 'Only available in the Nemo app (not in the browser preview).'));
});

// ---- "Select frames": the real mount, the real runtime, a real language switch
test('the Select frames button follows a language switch (strip reused, and while selection mode is on)', () => {
  const source = read(__dirname, 'native-frame-cell-selection.test.cjs');
  const a = source.indexOf('// BEGIN REUSABLE NATIVE CELL HEADER FIXTURE'), b = source.indexOf('// END REUSABLE NATIVE CELL HEADER FIXTURE');
  const make = vm.compileFunction(source.slice(a, b) + '\nreturn selectionHarness;', ['assert', 'Selection'])(assert, Selection);
  const SM = page('es'), before = SM.afterI18n.length;
  withSM(SM, () => {
    const h = make({ selectionMode: false }), button = () => h.strip().children[4];
    assert.equal(SM.afterI18n.length, before + 1, 'one refresh hook per owner');
    assert.equal(button().textContent, 'Seleccionar fotogramas');
    SM.setLanguage('en'); assert.equal(button().textContent, 'Select frames', 'the previous language no longer sticks');
    assert.match(button().title, /^Select frame cells/);
    SM.setLanguage('fr'); assert.equal(button().textContent, 'Sélectionner des images');
    assert.notEqual(button().title, 'Select frame cells for the selected layer bounds; normal ruler clicks move the playhead');
    // a frame tick (frameOnly) keeps the node: the label stays current
    h.ports.frameOnly = true; h.mount(); assert.equal(button().textContent, 'Sélectionner des images');
    button().fire('click'); assert.equal(button().textContent, 'Terminer la sélection');
    SM.setLanguage('ja'); assert.notEqual(button().textContent, 'Terminer la sélection'); assert.equal(button().attributes['aria-pressed'], 'true');
    SM.setLanguage('en'); assert.equal(button().textContent, 'Done selecting');
    assert.equal(h.strip().attributes['aria-label'].startsWith('Frame selection mode'), true);
    Selection.retire(h.root); assert.equal(SM.afterI18n.length, before, 'retire removes the hook');
    SM.setLanguage('es');
  });
});

// ---- "(not saved)" is read on render: project.js has no hook and the only live reader (the burger menu) calls getCurrentLabel on each open
test('the "(not saved)" label is re-read on every menu open, so a language switch needs no hook', () => {
  assert.ok(!/afterI18n/.test(read(SRC, 'project.js')) && !/watchLanguage/.test(read(AD, 'project-native-save.js')));
  const open = read(SRC, 'timeline.js').match(/label:\(window\.SMProject&&window\.SMProject\.getCurrentLabel\)\?window\.SMProject\.getCurrentLabel\(\)/);
  assert.ok(open, 'menu row calls the getter at open time');
});

// ---- the native Save As dialog title goes through SM.t
test('the native Save Project As dialog title follows the language and falls back to English', () => {
  const src = read(AD, 'project-native-save.js');
  assert.ok(!/title:'Save Project As'/.test(src), 'no raw English title');
  const fn = src.match(/function saveTitle\(root\)\{[^\n]*\}/)[0];
  const title = (root) => vm.runInNewContext(`${fn};saveTitle(root)`, { root });
  assert.equal(title({ SM: page('en') }), 'Save Project As');
  assert.equal(title({ SM: page('fr') }), 'Enregistrer le projet sous');
  assert.equal(title({ SM: page('ja') }), 'プロジェクトを別名で保存');
  assert.equal(title({ SM: page('es') }), 'Guardar proyecto como');
  assert.equal(title({}), 'Save Project As');
  assert.equal(title({ SM: { t() { throw new Error('x'); } } }), 'Save Project As');
});

test('the export folder picker titles follow the language: the real exportPickDir and its PNG/TIFF/SVG callers', async () => {
  const src = read(SRC, 'export.js'), svg = read(AD, 'native-main-svg-export.js');
  assert.ok(!/Dossier de s|Choisir un dossier/.test(src + svg), 'no raw French picker title');
  const fn = src.match(/function exportNativeSay\(sentence,vars\)\{[\s\S]*?\n\}/)[0] + '\n' + src.match(/async function exportPickDir\(title\)\{[\s\S]*?\n\}/)[0];
  const titles = (src.match(/exportPickDir\('([^']+)'\)/g) || []).concat(svg.match(/ports\.pick\('([^']+)'\)/g) || []).map((s) => s.match(/'([^']+)'/)[1]);
  assert.deepEqual([...new Set(titles)].sort(), ['PNG sequence folder', 'SVG sequence folder', 'TIFF sequence folder']);
  const pick = async (lang, title) => { let seen = null; const ctx = { SM: lang ? page(lang) : undefined, window: { __TAURI__: { dialog: { open: async (o) => { seen = o.title; return null; } } } } };
    ctx.exportTauri = () => ctx.window.__TAURI__; await vm.runInNewContext(`${fn};exportPickDir(title)`, Object.assign(ctx, { title })); return seen; };
  assert.equal(await pick('en', 'PNG sequence folder'), 'PNG sequence folder');
  assert.equal(await pick('fr', 'PNG sequence folder'), 'Dossier de séquence PNG');
  assert.equal(await pick('fr', 'SVG sequence folder'), 'Dossier de séquence SVG');
  assert.equal(await pick('es', 'TIFF sequence folder'), 'Carpeta de la secuencia TIFF');
  assert.equal(await pick('ja', undefined), 'フォルダを選択');
  assert.equal(await pick('en', undefined), 'Choose a folder');
  assert.equal(await pick(null, 'PNG sequence folder'), 'PNG sequence folder', 'English without SM');
});
