'use strict';
// Native i18n batch 4: the Select tool's refusals, the shape / text / Motion panels, the native project file and component-context
// notices, the Rive refusals, the export format labels and the native-only timeline / project-tab notices. A native-only sentence is its
// own SM.t key (adapters/i18n-native-select.js); English is the sentence itself. Every surface below runs through the production wiring:
// the toast sink is the real timeline.js showToast, the Motion panel's translate shape is its real tr(key, fallback), and the helpers that
// live inside a module (say / toast / tabAddNotice) are the module's own source text, not a stub of SM.t.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const SRC = path.join(__dirname, '..', 'src', 'js'), AD = path.join(SRC, 'adapters');
const Select = require('../src/js/adapters/i18n-native-select.js'), Text = require('../src/js/adapters/i18n-native-text.js'),
  Controls = require('../src/js/adapters/i18n-native-ui.js'), Native = require('../src/js/adapters/i18n-native.js'),
  Runtime = require('../src/js/adapters/i18n-runtime.js');
const read = (...p) => fs.readFileSync(path.join(...p), 'utf8');
function baseTables() {
  let captured = null; const sandbox = { window: { NemoI18nRuntime: { install(_, I) { captured = I; } } }, document: {}, localStorage: {} };
  vm.runInNewContext(read(SRC, 'i18n.js'), sandbox); return captured;
}
function loadedNative() {
  const window = {}, sandbox = { window };
  for (const f of ['i18n-native.js', 'i18n-native-ui.js', 'i18n-native-text.js', 'i18n-native-select.js']) vm.runInNewContext(read(AD, f), sandbox);
  return window.NemoI18nNative;
}
// The real runtime over the real tables, in one language: the SM object a page has.
function sm(lang) {
  const node = { style: {}, classList: { toggle() {}, add() {}, remove() {} }, setAttribute() {}, addEventListener() {} };
  const root = { state: { language: lang }, SM: {}, NemoI18nNative: loadedNative() };
  const doc = { readyState: 'complete', querySelectorAll: () => [], getElementById: () => null, querySelector: () => null, documentElement: node, body: node, addEventListener() {} };
  Runtime.install({ root, document: doc, state: () => root.state, storage: () => ({ getItem: () => lang, setItem() {} }) }, baseTables());
  return { t: root.SM.t };
}
// The page's toast sink: the real showToast line of timeline.js, bound to the given SM (undefined: no table loaded).
function toastSink(SM) {
  const line = read(SRC, 'timeline.js').match(/^function showToast\(m\)\{.*\}$/m)[0], shown = [];
  const el = { classList: { add() {}, remove() {} } }; Object.defineProperty(el, 'textContent', { set(v) { shown.push(v); } });
  const show = vm.runInNewContext(line + ';showToast', { window: { SM }, SM, document: { getElementById: () => el }, clearTimeout() {}, setTimeout() {} });
  return { shown, show };
}
// A host as the adapters see it: SM and showToast the way the page wires them. 'none' = no table at all, 'miss' = a table without the row.
function host(lang, extra) {
  const SM = lang === 'none' ? undefined : lang === 'miss' ? { t: (k) => k } : sm(lang), sink = toastSink(SM);
  return Object.assign({ SM, showToast: sink.show, toasts: sink.shown }, extra);
}
const FR = (key) => Select.fr[key];
const slots = (s) => (s.match(/\{[a-z]+\}/g) || []).sort();

function corpus() {
  const files = fs.readdirSync(AD).filter((f) => /^native-.*\.js$/.test(f)).map((f) => path.join(AD, f))
    .concat(['project.js', 'timeline.js', 'export.js', 'ae-camera-export.js'].map((f) => path.join(SRC, f)));
  return files.map((f) => fs.readFileSync(f, 'utf8')).join('\n');
}

test('batch 4 rows: fr, ja and es list the same sentences, keep their slots, and collide with no other table', () => {
  assert.deepEqual(Object.keys(Select), ['fr', 'ja', 'es']);
  const keys = Object.keys(Select.fr).sort(), base = baseTables(), source = corpus();
  assert.ok(keys.length >= 80, 'rows: ' + keys.length);
  for (const lang of ['fr', 'ja', 'es']) {
    assert.deepEqual(Object.keys(Select[lang]).sort(), keys, lang + ' lists the same sentences as fr');
    for (const key of keys) {
      const value = Select[lang][key];
      assert.ok(typeof value === 'string' && value.trim(), lang + ': ' + key);
      if (key !== 'GIF') assert.notEqual(value, key, lang + ' translates ' + key);
      assert.deepEqual(slots(value), slots(key), lang + ' keeps the slots of ' + key);
    }
  }
  for (const key of keys) {
    for (const lang of ['en', 'fr', 'ja', 'es']) assert.equal(Object.prototype.hasOwnProperty.call(base[lang], key), false, 'i18n.js ' + lang + ' has ' + key);
    for (const other of [Native, Controls, Text]) for (const lang of Object.keys(other)) assert.equal(Object.prototype.hasOwnProperty.call(other[lang], key), false, 'another table has ' + key + ' (' + lang + ')');
    assert.ok(source.includes("'" + key + "'"), 'no native file shows ' + key);
  }
});

test('loaded as index.html loads them, the rows reach SM.t in every language and English stays the sentence', () => {
  const extra = loadedNative();
  assert.equal(extra.fr['Nothing changed.'], Native.fr['Nothing changed.'], 'the earlier rows are kept');
  const key = 'The style could not be applied.';
  for (const [lang, want] of [['en', key], ['fr', FR(key)], ['ja', Select.ja[key]], ['es', Select.es[key]]]) assert.equal(sm(lang).t(key), want);
  const window = { NemoI18nNative: { fr: { [key]: 'KEEP' } } };
  vm.runInNewContext(read(AD, 'i18n-native-select.js'), { window, module: undefined });
  assert.equal(window.NemoI18nNative.fr[key], 'KEEP'); assert.equal(window.NemoI18nNative.ja[key], Select.ja[key]);
});

const selPath = (data) => ({ data: Object.assign({ nativeStableTarget: { contextId: 'scene-root' }, nativeLayerIndex: 0, strokeId: 's' + Math.random() }, data) });
const many = (n, data) => Array.from({ length: n }, () => selPath(data));
const NOW = { state: { tool: 'select' } };

test('the Select transform refusals show the fr sentence through the real toast sink, with slots filled, and English without a table', async () => {
  const Gesture = require('../src/js/adapters/native-select-gesture.js');
  const run = async (lang, sel, m) => { const h = host(lang); const out = await Gesture.commitMatrix(h, sel, m, {}); return [out, h.toasts[0]]; };
  const flat = [0, 0, 0, 0, 0, 0];
  let [out, said] = await run('fr', [selPath({ nativeRole: 'text' })], flat);
  assert.equal(out, 'refused'); assert.equal(said, 'L’aplatissement du texte n’est pas encore disponible sur les projets natifs.');
  assert.equal((await run('fr', [selPath({ nativeRole: 'raster' })], flat))[1], FR('Flattening images is not available on native projects yet.'));
  assert.equal((await run('fr', [selPath({ nativeRole: 'raster' }), selPath({ nativeRole: 'text' })], flat))[1], FR('Flattening text and images is not available on native projects yet.'));
  assert.equal((await run('fr', [selPath({ nativeRole: 'odd' })], [1, 0, 0, 1, 0, 0]))[1], FR('Transforming this item is not available on native projects yet.'));
  assert.equal((await run('fr', many(16385, { nativeRole: 'plain' }), [1, 0, 0, 1, 0, 0]))[1], 'Trop d’éléments à transformer en une fois (16384 au maximum).');
  assert.equal((await run('ja', many(16385, { nativeRole: 'plain' }), [1, 0, 0, 1, 0, 0]))[1], '一度に変形できる項目が多すぎます（最大 16384 件）。');
  for (const lang of ['none', 'miss', 'en']) assert.equal((await run(lang, many(16385, { nativeRole: 'plain' }), [1, 0, 0, 1, 0, 0]))[1], 'Too many items to transform at once (16384 at most).');
  assert.equal((await run('none', [selPath({ nativeRole: 'text' })], flat))[1], 'Flattening text is not available on native projects yet.');
});

test('delete, reorder and restyle: the slotted "too many" sentence is translated and filled, then English without a table', async () => {
  const Delete = require('../src/js/adapters/native-selection-delete.js'), Order = require('../src/js/adapters/native-selection-order.js'), Style = require('../src/js/adapters/native-selection-style.js');
  const Labs = { desktop: () => ({}) };
  const wire = (lang, n) => host(lang, Object.assign({ selectedPaths: many(n, { nativeRole: 'plain' }), NemoNativeObjectLabs: Labs,
    NemoSelectCanvasIntent: { objectProject: () => true, pickContext: () => 'c' }, NemoNativeSelectOverlay: { selectionContext: () => 'c' },
    NemoNativeSelectionSteps: { valid: () => ({ a: 1 }), alone: () => 'x' } }, NOW));
  const cases = [['delete', (h) => Delete.removeSelection(h), 16385, 'Trop d’éléments à supprimer en une fois (16384 au maximum).', 'Too many items to delete at once (16384 at most).'],
    ['order', (h) => Order.order(h, 'front'), 16385, 'Trop d’éléments à réordonner en une fois (16384 au maximum).', 'Too many items to reorder at once (16384 at most).'],
    ['restyle', (h) => Style.apply(h, { fill: '#112233' }), 16385, 'Trop d’éléments dont modifier le style en une fois (16384 au maximum).', 'Too many items to restyle at once (16384 at most).']];
  for (const [name, go, n, fr, en] of cases) {
    let h = wire('fr', n); const outcome = await go(h); assert.equal(typeof outcome === 'object' ? outcome.status : outcome, name === 'restyle' ? 'too_large' : 'refused', name); assert.equal(h.toasts[0], fr, name);
    for (const lang of ['none', 'miss']) { h = wire(lang, n); await go(h); assert.equal(h.toasts[0], en, name + ' ' + lang); }
  }
});

test('boolean refusals: the vector-only sentence and the refusal() sentences are whole sentences, translated and filled', async () => {
  const Boolean_ = require('../src/js/adapters/native-selection-boolean.js');
  const wire = (lang, role) => host(lang, { NemoNativeObjectProject: { desktop: () => ({ blocksLegacy: () => true }) }, NemoSelectCanvasIntent: {},
    selectedPaths: [selPath({ nativeRole: role }), selPath({ nativeRole: 'plain' })] });
  let h = wire('fr', 'raster'); assert.deepEqual(await Boolean_.combine(h, 'unite'), { status: 'refused' });
  assert.equal(h.toasts[0], 'Les opérations booléennes exigent des formes vectorielles : les images ne peuvent pas être combinées.');
  h = wire('es', 'text'); await Boolean_.apply(h, 'unite'); assert.equal(h.toasts[0], Select.es['Boolean operations need vector shapes — text cannot be combined.']);
  h = wire('none', 'raster'); await Boolean_.combine(h, 'unite'); assert.equal(h.toasts[0], 'Boolean operations need vector shapes — images cannot be combined.');
  // refusal() is private: its sentences are the literals of the module and each has all three translations.
  const source = read(AD, 'native-selection-boolean.js');
  for (const s of ['The document changed — nothing was combined.', 'Too many shapes selected — select fewer shapes.', 'Too many shapes for one boolean operation ({max} at most).', 'Too many shapes for one combine group ({max} at most).', 'Combine could not be applied: {message}', 'Boolean operation could not be applied.', 'The selection changed — nothing was changed.'])
    assert.ok(source.includes("'" + s + "'") && Select.fr[s] && Select.ja[s] && Select.es[s], s);
  assert.match(source, /notice\(host, refusal\(out \|\| \{\}, combine\), \{ message: out && out\.message \}\)/);
});

test('the shape and text settings panels, the shape tree and the layer range keep their sentences whole and routed', () => {
  const text = read(AD, 'native-text-props-panel.js'), refusals = vm.runInNewContext('(' + text.match(/var REFUSALS = (\{.*\});/)[1] + ')');
  const t = sm('fr').t;
  for (const [code, sentence] of Object.entries(refusals)) assert.ok(t(sentence) !== sentence || Text.fr[sentence] || Native.fr[sentence], code + ': ' + sentence);
  assert.equal(t(refusals.blank), 'Le texte ne peut pas être vide.'); assert.equal(t(refusals.number), 'Saisissez un nombre valide.');
  const h = host('fr'); h.showToast('That setting does not belong to text.'); assert.equal(h.toasts[0], 'Ce réglage n’appartient pas au texte.');
  const para = read(AD, 'native-parametric-panel.js');
  assert.match(para, /notice\(root, result && result\.status === 'stale' \? 'The shape could not be changed: the document moved on\.' : 'The shape could not be changed\.'\)/);
  assert.equal(host('fr').SM.t('The shape could not be changed: the document moved on.'), 'La forme n’a pas pu être modifiée : le document a changé entre-temps.');
  // The shape tree panel text goes through its say(key, fallback); the group edit failures go through the toast sink.
  const tree = read(AD, 'native-shape-tree-ui.js');
  assert.equal((tree.match(/message\(say\('The elements could not be read just now\.', 'The elements could not be read just now\.'\)\)/g) || []).length, 2);
  const say = vm.runInNewContext('(' + tree.match(/const say = (\(key, fallback\) => \{.*\});/)[1].replace(/win\.SM/g, 'SM') + ')', { SM: sm('fr') });
  assert.equal(say('The elements could not be read just now.', 'x'), 'Les éléments n’ont pas pu être lus à cet instant.');
  assert.equal(say('A sentence nobody translated.', 'English stays'), 'English stays');
  assert.equal(host('fr').SM.t('The group could not be renamed.'), 'Le groupe n’a pas pu être renommé.');
  const range = read(AD, 'native-layer-range-desktop.js');
  assert.match(range, /fail='The playhead could not move to this frame\.'/);
});

test('the Motion panel asks its real tr(key, fallback): fr sentence, the English fallback on a miss, English with no port', () => {
  const src = read(AD, 'native-motion-property-panel.js');
  const trSrc = src.match(/function tr\(keyName,fallback\)\{.*\}/)[0];
  const make = (translate) => vm.runInNewContext('(function(ports){' + trSrc + ';return tr;})', {})({ translate });
  const t = sm('fr').t, tr = make((k) => t(k)), miss = make((k) => k), none = make(undefined), boom = make(() => { throw new Error('x'); });
  for (const s of ['Native properties are unavailable.', 'Loading properties…', 'This Motion filter is unavailable.', 'Expression could not be baked.', 'Native selection did not confirm.', 'Property read cancelled.']) {
    assert.equal(tr(s, s), Select.fr[s], s); assert.equal(miss(s, s), s); assert.equal(none(s, s), s); assert.equal(boom(s, s), s);
    assert.match(src, new RegExp("notify\\(tr\\('" + s.replace(/[.…]/g, '\\$&') + "','" + s.replace(/[.…]/g, '\\$&') + "'\\)\\)"), 'the notice asks tr: ' + s);
  }
  assert.equal(tr('Offset Position', 'Offset Position'), 'Décalage de position');
  assert.equal(tr('propEffRadius', 'Radius'), 'Rayon', 'a base id keeps its base translation');
  assert.match(src, /tr\(fallback\[0\]\|\|fallback\[1\],fallback\[1\]\)/);
  assert.match(src, /notify\(tr\('This Motion reveal is unavailable\.'/);
});

test('the native project file, the component context and the project tabs translate and fill their slotted sentences', () => {
  const file = read(AD, 'native-object-project-file.js'), sayText = file.match(/function say\(root,s,fallback,vars\)\{.*\}/)[0];
  const say = vm.runInNewContext('(' + sayText + ')'), root = { SM: sm('fr') };
  assert.equal(say(root, 'Opened: {name}', null, { name: 'a.json' }), 'Ouvert : a.json');
  assert.equal(say(root, 'Saved: {name}', null, { name: 'a' }), 'Enregistré : a');
  assert.equal(say(root, 'Could not open native project: {error}', null, { error: 'boom' }), 'Impossible d’ouvrir le projet natif : boom');
  assert.equal(say(root, 'Save Project As'), 'Enregistrer le projet sous');
  assert.equal(say(root, 'btnCancel', 'Cancel'), baseTables().fr.btnCancel, 'the base id keeps working');
  assert.equal(say({}, 'Opened: {name}', null, { name: 'a.json' }), 'Opened: a.json'); assert.equal(say({ SM: { t: (k) => k } }, 'Save failed: {error}', null, { error: 'x' }), 'Save failed: x');
  assert.equal(say({ SM: { t() { throw new Error('x'); } } }, 'Session resumed'), 'Session resumed');
  assert.match(file, /say\(root,'Could not close the project: \{error\}',null,\{error:error\.message\|\|error\}\)/);
  const comp = read(AD, 'native-component-context.js');
  const toast = vm.runInNewContext('(function(){' + comp.match(/  function toast\(host, text, vars\) \{.*\}/)[0] + comp.match(/  function t\(host, key, fallback\) \{.*\}/)[0] + ';return {toast:toast,t:t};})()');
  for (const [lang, want] of [['fr', 'Contexte du composant natif : introuvable'], ['none', 'Native component context: introuvable'], ['miss', 'Native component context: introuvable']]) {
    const h = host(lang); toast.toast(h, 'Native component context: {reason}', { reason: 'introuvable' }); assert.equal(h.toasts[0], want, lang);
  }
  assert.equal(toast.t(host('fr'), 'This component could not be refreshed and may be out of date. Exit, close it or click a layer to try again.', 'x'), Select.fr['This component could not be refreshed and may be out of date. Exit, close it or click a layer to try again.']);
  // project.js: the tab notice line is the file's own text, run with the page's SM.
  const proj = read(SRC, 'project.js'), fn = proj.match(/function tabAddNotice\(message\)\{[\s\S]*?return false;\}/)[0];
  const run = (SM, message) => { const box = { style: {}, setAttribute() {} }; const ctx = { SM, tabAdmissionMessage: box, document: { getElementById: () => ({ appendChild() {} }), createElement: () => box }, Object };
    vm.runInNewContext(fn + ';tabAddNotice(' + JSON.stringify(message) + ')', ctx); return box.textContent; };
  assert.equal(run(sm('fr'), 'New project unavailable — native admission was denied.'), 'Nouveau projet indisponible : l’admission native a été refusée.');
  assert.equal(run(sm('fr'), ''), ''); assert.equal(run({ t: (k) => k }, 'Switching project tabs is unavailable in this build.'), 'Switching project tabs is unavailable in this build.');
});

test('the Rive refusals are translated through the module, with {n} filled, and stay English without a table', async () => {
  const Rive = require('../src/js/adapters/native-main-rive-export.js'), had = Object.getOwnPropertyDescriptor(globalThis, 'SM');
  const make = (authority, range) => Rive.create({ authority: () => authority, available: () => true, range: () => range || { start: 0, end: 0 } });
  const exportRive = async () => ({ status: 'failed', externalEffectDisposition: 'indeterminate' });
  try {
    globalThis.SM = sm('fr');
    assert.equal((await make({ isActive: () => false }).run({})).error, 'L’export Rive n’est pas encore disponible pour les projets natifs.');
    assert.equal((await make({ isActive: () => true, exportRive }, { start: 0, end: 2000 }).run({})).error, 'L’export Rive natif est limité à 1200 images par plan de travail ; raccourcissez la zone de travail.');
    assert.equal((await make({ isActive: () => true, exportRive }).run({})).error, 'L’export Rive a échoué (Rive Editor peut contenir un plan de travail partiel.)');
    assert.deepEqual(await make({ isActive: () => true, exportRive: async () => ({ status: 'cancelled', externalEffectDisposition: 'indeterminate' }) }).run({}), { cancelled: true, partial: true, note: ' (Rive Editor peut contenir un plan de travail partiel.)' });
    for (const none of [undefined, { t: (k) => k }]) {
      globalThis.SM = none;
      assert.equal((await make({ isActive: () => true, exportRive }).run({})).error, 'Rive export failed (Rive Editor may hold a partial artboard.)');
      assert.equal((await make({ isActive: () => true, exportRive }, { start: 0, end: 2000 }).run({})).error, 'Native Rive export is limited to 1200 frames per artboard; shorten the work area.');
    }
  } finally { if (had) Object.defineProperty(globalThis, 'SM', had); else delete globalThis.SM; }
});

test('export refusals translate the format label too: no "L’export MP4 video" in French, English unchanged without a table', async () => {
  const src = read(SRC, 'export.js');
  const harness = (SM, tauri) => {
    const native = { blocksLegacy: () => true, isActive: () => true };
    const window = { NemoNativeOpacityCutover: native }; if (tauri) window.__TAURI__ = {};
    const legacy = (n) => () => { throw new Error('legacy renderer reached: ' + n); };
    const ctx = { window, SM, state: { fps: 24, waIn: 2, waOut: 4, canvasW: 320, canvasH: 180 }, console, setTimeout, atob, Date, Math, Promise, JSON, Array, Object, String, Error, Uint8Array,
      document: { getElementById: () => null, createElement: legacy('createElement'), addEventListener() {} }, paper: new Proxy({}, { get: (_t, k) => legacy('paper.' + String(k)) }),
      SMEngineBridge: new Proxy({}, { get: (_t, k) => legacy('SMEngineBridge.' + String(k)) }), saveAllLayerFrames: legacy('saveAllLayerFrames') };
    vm.createContext(ctx); vm.runInContext(src, ctx, { filename: 'export.js' }); return window.SMExport;
  };
  const errorOf = async (E, entry, arg) => JSON.parse(JSON.stringify(await E[entry](arg))).error;
  const F = harness(sm('fr'), false);
  assert.equal(await errorOf(F, 'exportMP4', {}), 'L’export vidéo MP4 d’un projet natif n’est disponible que dans l’application de bureau Nemo.');
  assert.equal(await errorOf(F, 'exportGIF', {}), 'L’export GIF d’un projet natif n’est disponible que dans l’application de bureau Nemo.');
  assert.equal(await errorOf(F, 'exportProRes', {}), 'L’export vidéo ProRes d’un projet natif n’est disponible que dans l’application de bureau Nemo.');
  const T = harness(sm('fr'), true);
  assert.equal(await errorOf(T, 'exportMP4', { scale: 13 }), 'L’export vidéo MP4 d’un projet natif est limité à 4096 px par côté (demandé : 4160x2340).');
  assert.equal(await errorOf(T, 'exportPNGSequence', { scale: 13 }), 'L’export séquence PNG d’un projet natif est limité à 4096 px par côté (demandé : 4160x2340).');
  assert.equal(await errorOf(harness(sm('ja'), true), 'exportProRes', { scale: Infinity }), 'ネイティブプロジェクトの ProResビデオ 書き出しには、0 より大きい有限のスケールが必要です。');
  assert.equal(await errorOf(harness(undefined, true), 'exportMP4', { scale: 13 }), 'MP4 video export of a native project is limited to 4096 px per side (4160x2340 requested).');
});
