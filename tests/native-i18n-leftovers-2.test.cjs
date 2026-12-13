'use strict';
// Second pass on leftover language labels: the AE camera help text (a literal "&gt;"), the camera Save dialog title, "Masque (Draw/Pen/Shape)",
// "Scene" (legacy tab strip and native tab strip), "Fit" (zoom pill and its menu), and the Settings profile role hints. Every caller is the real
// production module or the very source lines of the legacy file; the SM is the real runtime over the real tables.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const SRC = path.join(__dirname, '..', 'src', 'js'), AD = path.join(SRC, 'adapters');
const read = (...p) => fs.readFileSync(path.join(...p), 'utf8');
const Runtime = require('../src/js/adapters/i18n-runtime.js');
const LANGS = ['en', 'fr', 'ja', 'es'];

function baseTables() {
  let captured = null; const sandbox = { window: { NemoI18nRuntime: { install(_, I) { captured = I; } } }, document: {}, localStorage: {} };
  vm.runInNewContext(read(SRC, 'i18n.js'), sandbox); return captured;
}
function loadedNative() {
  const window = {}, sandbox = { window };
  for (const f of ['i18n-native.js', 'i18n-native-ui.js', 'i18n-native-text.js', 'i18n-native-select.js', 'i18n-native-labels.js']) vm.runInNewContext(read(AD, f), sandbox);
  return window.NemoNativeI18nNative || window.NemoI18nNative;
}
function page(lang, elements) {
  const node = { style: {}, classList: { toggle() {}, add() {}, remove() {} }, setAttribute() {}, addEventListener() {} };
  const root = { state: { language: lang }, SM: {}, NemoI18nNative: loadedNative() }, store = { 'nemo-lang': lang };
  const doc = { readyState: 'complete', querySelectorAll: (sel) => (elements || []).filter((e) => sel === '[data-i18n]' && e.attrs['data-i18n']), getElementById: () => null,
    querySelector: () => null, documentElement: node, body: node, addEventListener() {} };
  Runtime.install({ root, document: doc, state: () => root.state, storage: () => ({ getItem: (k) => store[k], setItem: (k, v) => { store[k] = v; } }) }, baseTables());
  return root.SM;
}

test('the AE camera help text carries a real ">" in every language, never an HTML entity', () => {
  for (const lang of LANGS) {
    const text = page(lang).t('expAeCameraHint');
    assert.ok(text.includes('File > Scripts > Run Script File…'), `${lang}: ${text}`);
    assert.ok(!/&(gt|amp|lt);/.test(text), lang);
  }
  assert.match(page('fr').t('expAeCameraHint'), /^Génère un script \.jsx/);
});

test('the AE camera help element on the real page shows ">" once the runtime has applied the text (textContent, so no entity decoding)', () => {
  const html = read(SRC, '..', 'index.html'), m = html.match(/<div[^>]*id="exp-ae-camera-hint"[^>]*>/);
  assert.ok(m && /data-i18n="expAeCameraHint"/.test(m[0]));
  const el = { attrs: { 'data-i18n': 'expAeCameraHint' }, textContent: '', getAttribute(k) { return this.attrs[k]; } };
  const SM = page('fr', [el]); SM.applyI18n && SM.applyI18n();
  assert.ok(el.textContent.includes('File > Scripts > Run Script File…'), el.textContent);
});

// ---- the Save dialog title: the real ae-camera-export.js, real exportAECamera
async function saveTitle(lang) {
  const titles = [], window = {
    NemoNativeMainAeCameraExport: { create: () => ({ read: async () => ({ ok: true, script: '// jsx', keyCount: 2 }) }) }, SMExport: undefined, SMKitsu: null };
  const ctx = { window, state: {}, SM: page(lang), exportNativeOpacity: {}, exportTauriAvailable: () => true,
    exportPickSaveFile: async (title) => { titles.push(title); return '/tmp/x.jsx'; }, exportWriteText: async () => {}, TextEncoder, Blob, URL, document: {} };
  vm.runInNewContext(read(SRC, 'ae-camera-export.js'), ctx);
  const r = await window.SMExport.exportAECamera(); assert.equal(r.ok, true); return titles[0];
}
test('the camera Save dialog title goes through SM.t keyed on the English sentence', async () => {
  assert.equal(await saveTitle('en'), 'Export camera to After Effects');
  assert.equal(await saveTitle('fr'), 'Exporter la caméra vers After Effects');
  assert.equal(await saveTitle('ja'), 'After Effectsにカメラを書き出す');
  assert.equal(await saveTitle('es'), 'Exportar la cámara a After Effects');
});

test('the mask label names the tools in the tool language, like the Shadow label', () => {
  const want = { en: 'Mask (Draw/Pen/Shape)', fr: 'Masque (Dessin/Plume/Forme)' };
  for (const [lang, text] of Object.entries(want)) assert.equal(page(lang).t('maskModeLabel'), text, lang);
  for (const lang of ['fr', 'ja', 'es']) assert.ok(!/Draw|Pen|Shape/.test(page(lang).t('maskModeLabel')), lang);
  assert.equal(page('fr').t('shadowModeLabel'), 'Ombre (Dessin/Plume/Forme)');
});

// ---- "Scene": the legacy tab strip (real renderSymbolTabs lines) and the native tab strip (real adapter)
function fakeEl(tag) { return { tag, children: [], className: '', textContent: '', innerHTML: '', appendChild(c) { this.children.push(c); }, addEventListener() {}, setAttribute() {} }; }
test('the "Scene" tab is translated on the legacy strip and the native strip, English otherwise', () => {
  const src = read(SRC, 'timeline.js'), body = src.match(/function renderSymbolTabs\(\)\{[\s\S]*?\n\}/)[0];
  const legacy = (SM) => {
    const bar = fakeEl('div'), doc = { getElementById: () => bar, createElement: fakeEl };
    vm.runInNewContext(body + ';renderSymbolTabs();', { SM, document: doc, window: {}, state: { openSymbolTabs: [], symbols: {} } }); return bar.children[0].textContent;
  };
  const Native = require('../src/js/adapters/native-component-context.js');
  const native = (SM) => {
    const bar = fakeEl('div'), host = { SM, document: { createElement: fakeEl },
      NemoNativeObjectProject: { desktop: () => ({ blocksLegacy: () => true, isActive: () => true, info: () => null }) },
      NemoNativeObjectComponent: { desktop: () => ({ workspaceNow: () => ({ activeContextId: null, openTabs: [] }) }) } };
    assert.equal(Native.renderTabs(host, bar), true); return bar.children[0].textContent;
  };
  for (const [lang, text] of Object.entries({ en: 'Scene', fr: 'Scène', ja: 'シーン', es: 'Escena' })) {
    assert.equal(legacy(page(lang)), text, `legacy ${lang}`); assert.equal(native(page(lang)), text, `native ${lang}`);
  }
  assert.equal(legacy({ t: (k) => k }), 'Scene'); assert.equal(native({}), 'Scene');
});

// ---- "Fit": the zoom pill (applied by the runtime from its data-i18n) and the Fit/zoom menu (real timeline.js lines)
test('"Fit" is translated on the zoom pill and in its menu, with the sibling "Reset View (100%)"', () => {
  const html = read(SRC, '..', 'index.html'), pill = html.match(/<div class="zoom-pill" id="canvas-fit-btn">[\s\S]*?<\/div>/)[0];
  assert.match(pill, /<span data-i18n="Fit">Fit<\/span>/); assert.match(pill, /zoom-caret/);
  const menu = (SM) => {
    const src = read(SRC, 'timeline.js'), line = src.split('\n').filter((l) => /\{label:SM\.t\('(Fit|Reset View \(100%\))'\)/.test(l)).map((l) => l.trim());
    assert.equal(line.length, 2);
    return JSON.parse(vm.runInNewContext(`JSON.stringify([${line.join('').replace(/,$/, '')}].map(function(i){return i.label;}))`, { SM, window: { SM: {} } }));
  };
  assert.deepEqual(menu(page('en')), ['Fit', 'Reset View (100%)']);
  assert.deepEqual(menu(page('fr')), ['Ajuster', 'Réinitialiser la vue (100 %)']);
  assert.deepEqual(menu(page('ja')), ['フィット', 'ビューをリセット（100%）']);
  assert.deepEqual(menu(page('es')), ['Ajustar', 'Restablecer vista (100 %)']);
  for (const lang of LANGS) {
    const el = { attrs: { 'data-i18n': 'Fit' }, textContent: 'Fit', getAttribute(k) { return this.attrs[k]; } };
    const SM = page(lang, [el]); SM.applyI18n && SM.applyI18n();
    assert.equal(el.textContent, { en: 'Fit', fr: 'Ajuster', ja: 'フィット', es: 'Ajustar' }[lang], lang);
  }
});

// ---- Settings: the profile role hint, through the real adapter and the real SM.t
test('the profile role hint is English for English and translated for fr/ja/es, on open and on a role change', () => {
  const UI = require('../src/js/adapters/settings-preferences-ui.js');
  const run = (lang, role, changeTo) => {
    const SM = page(lang), els = {}, mk = (id) => (els[id] = { id, value: '', dataset: {}, style: {}, textContent: '', listeners: {}, addEventListener(e, f) { this.listeners[e] = f; } });
    ['profile-name', 'profile-color', 'profile-color-well', 'profile-role', 'profile-role-hint', 'profile-email'].forEach(mk);
    const profile = { name: 'A', email: '', color: '#112233', role };
    const ports = { document: { getElementById: (id) => els[id] || null }, readProfile: () => profile, setHex8Input() {}, translate: (k) => SM.t(k),
      wireColorSwatches() {}, setProfileField(k, v) { profile[k] = v; }, saveProfile() {}, producerToolAllowed: () => true, setTool() {} };
    const ui = UI.create(ports); ui.syncProfileFields();
    if (!changeTo) return els['profile-role-hint'].textContent;
    ui.initProfileFields(); els['profile-role'].value = changeTo; els['profile-role'].listeners.change.call(els['profile-role']); return els['profile-role-hint'].textContent;
  };
  assert.equal(run('en', 'animator'), "Edits its own strokes. Editing another profile's stroke creates a correction to Accept/Reject.");
  assert.equal(run('fr', 'animator'), 'Modifie ses propres traits. Modifier le trait d’un autre profil crée une correction à accepter ou rejeter.');
  assert.match(run('ja', 'animator'), /承認\/却下/); assert.match(run('es', 'animator'), /aceptar o rechazar/);
  for (const role of ['animator', 'supervisor', 'producer']) {
    const en = run('en', role); assert.ok(!/[éèà]|Édite/.test(en), en);
    for (const lang of ['fr', 'ja', 'es']) assert.notEqual(run(lang, role), en, `${lang} ${role}`);
  }
  assert.equal(run('es', 'animator', 'producer'), 'Solo lectura + comentarios. Las herramientas de dibujo y edición están desactivadas.');
  assert.equal(run('fr', 'animator', 'bogus'), '');
});

// ---- every export Save dialog title: the real exportPickSaveFile and the real call-site literals of export.js
test('the export Save dialog titles are English keys, translated by the real exportPickSaveFile (no French literal left)', async () => {
  const src = read(SRC, 'export.js'), fn = src.match(/async function exportPickSaveFile\([\s\S]*?\n\}/)[0];
  const titles = [...src.matchAll(/exportPickSaveFile\('([^']+)'/g)].map((m) => m[1]);
  assert.deepEqual([...new Set(titles)].sort(), ['Export as GIF', 'Export as Lottie JSON', 'Export as MP4', 'Export as ProRes']);
  assert.ok(!/exportPickSaveFile\('Exporter/.test(src) && !/title:title\|\|'Enregistrer'/.test(src));
  const want = { en: ['Export as GIF', 'Save'], fr: ['Exporter en GIF', 'Enregistrer'], ja: ['GIFとして書き出す', '保存'], es: ['Exportar como GIF', 'Guardar'] };
  for (const [lang, [gif, dflt]] of Object.entries(want)) {
    const seen = [], ctx = { SM: page(lang), exportTauri: () => ({ dialog: { save: async (o) => { seen.push(o.title); return '/x'; } } }) };
    const pick = vm.runInNewContext(fn + ';exportPickSaveFile', ctx);
    await pick('Export as GIF', 'a.gif', []); await pick(undefined, 'b', []); await pick('Chemin déjà traduit', 'c', []);
    assert.deepEqual(seen, [gif, dflt, 'Chemin déjà traduit'], lang);
  }
  for (const t of ['Export as MP4', 'Export as ProRes', 'Export as Lottie JSON']) for (const lang of ['fr', 'ja', 'es']) assert.notEqual(page(lang).t(t), t, `${lang} ${t}`);
  assert.equal(page('fr').t('Export as ProRes'), 'Exporter en ProRes');
});

test('the propagate-colour tooltip carries a real "&" in every language, never an entity', () => {
  for (const lang of LANGS) {
    const text = page(lang).t('propagateColorTitle');
    assert.ok(/ink & paint/.test(text), `${lang}: ${text}`); assert.ok(!/&amp;/.test(text), lang);
  }
});
