'use strict';
// #2372 PAL-REPLACE across frames: the Palette's "Replace" with the scope "whole layer" or "selected layers" on a native object project. Baseline 1065e9d8
// palette-panel.js replaceAcrossFrames: every stored frame of the active layer (or of the selected layers) has every matching fill, stroke, remembered texture
// stroke (preTextureStroke) and gradient stop replaced, in ONE undo step, and a toast says how many. Natively that is ONE `object.vector.recolour` sent by the
// real NemoNativeSelectionStyle.recolourLayers through the real vector adapter, command and contract modules to a fake native owner that applies the engine's
// rules (native-engine/src/object_vector_recolour.rs) to a document, compared here with the baseline function run in a vm on the same document.
const test = require('node:test'), assert = require('node:assert/strict');
const vm = require('node:vm'), path = require('node:path'), { execFileSync } = require('node:child_process');
const Style = require('../src/js/adapters/native-selection-style.js');
const Steps = require('../src/js/adapters/native-selection-steps.js');
const Vector = require('../src/js/adapters/native-object-vector.js');
const { fixture } = require('./helpers/native-palette-fixture.cjs');

const ROOT = path.join(__dirname, '..');
const clone = (v) => JSON.parse(JSON.stringify(v));
const tick = () => new Promise((done) => setTimeout(done, 0));
const settle = async () => { for (let i = 0; i < 8; i++) await tick(); };

// ---- the baseline function, verbatim from the frozen baseline -------------------------------------------------------------------------------------------------
const BASELINE = (() => {
  const source = execFileSync('git', ['show', '1065e9d8:src/js/palette-panel.js'], { cwd: ROOT, encoding: 'utf8' });
  const slice = source.slice(source.indexOf('  function colorsEqual('), source.indexOf('  function replaceColor('));
  assert.ok(slice.includes('function replaceAcrossFrames(') && slice.includes('function replaceInStrokeDict('), 'the baseline slice holds the function');
  return slice;
})();
// Runs baseline replaceAcrossFrames on a copy of `layers` with the given scope and layer selection: { count, layers, undo, after }.
function baseline(layers, scope, active, selection, from, to) {
  const ctx = { state: { layers: clone(layers), activeLayerIdx: active, currentFrame: 0 }, _layerSel: selection, undo: 0,
    localStorage: { getItem: () => scope, setItem() {} }, window: {} };
  ctx.saveAllLayerFrames = () => {}; ctx.pushUndoLayers = () => { ctx.undo++; }; ctx.loadFrame = () => {}; ctx.updateUI = () => {};
  vm.createContext(ctx);
  const res = vm.runInContext(BASELINE + ';replaceAcrossFrames(' + JSON.stringify(from) + ',' + JSON.stringify(to) + ')', ctx);
  return { count: res.count, layers: res.layers, undo: ctx.undo, after: clone(ctx.state.layers) };
}

// ---- a fake native owner: the document, the engine's recolour rules, one history entry per applied request -----------------------------------------------------
function key(hex) { const h = typeof hex === 'string' ? hex.toLowerCase() : ''; return /^#[0-9a-f]{8}$/.test(h) && h.endsWith('ff') ? h.slice(0, 7) : h; }
// object_vector_recolour.rs over stroke dictionaries: fill, stroke (only a real one), preTextureStroke and gradient stops count once each; a mask and a bitmap brush
// anchor are left alone; a locked layer (or an unknown one) refuses the whole request.
function engineRecolour(layers, uids, from, to) {
  for (const uid of uids) { const l = layers.find((x) => x.uid === uid); if (!l) return { code: 'not_found' }; if (l.locked) return { code: 'unavailable' }; }
  let count = 0;
  const next = clone(layers), a = key(from), swap = (o, k) => { if (o[k] && key(o[k]) === a) { o[k] = to; count++; } };
  for (const l of next.filter((x) => uids.includes(x.uid))) for (const f of l.frames) for (const sd of f.strokes) {
    if (sd.isMask || sd.bitmapBrush) continue;
    swap(sd, 'fillColor'); if (sd.hasRealStroke !== false) swap(sd, 'strokeColor'); swap(sd, 'preTextureStroke');
    if (sd.fillGradient) sd.fillGradient.stops.forEach((st) => swap(st, 'color'));
  }
  return { count, next };
}
function owner(layers, options = {}) {
  const o = { layers: clone(layers), revision: 0, history: [], requests: [], refuse: options.refuse || null };
  let serial = 0;
  o.info = () => ({ instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: o.revision, documentSnapshotId: 's' + o.revision,
    layers: o.layers.map((l) => ({ layerUid: l.uid })) });
  o.undo = () => { o.layers = o.history.pop(); o.revision++; };
  async function dispatch(request) {
    o.requests.push(clone(request));
    const response = { apiVersion: 2, requestId: request.requestId, instanceId: 'i', documentId: 'd', contentRevision: o.revision, ok: true };
    const body = request.payload.recolour, done = o.refuse ? { code: o.refuse } : engineRecolour(o.layers, body.layerUids, body.from, body.to);
    if (done.code) return Object.assign(response, { ok: false, error: { code: done.code, message: 'Vector edit request refused.' } });
    if (done.count) { o.history.push(o.layers); o.layers = done.next; o.revision++; }
    return Object.assign(response, { contentRevision: o.revision,
      result: { applied: done.count > 0, historyEntriesAdded: done.count > 0 ? 1 : 0, operation: 'recolour', strokeId: body.layerUids[0], recoloured: done.count } });
  }
  o.session = { info: o.info, isActive: () => true, blocksLegacy: () => true, requestId: () => 'vector-' + (++serial),
    runResourceCommand: (action) => Promise.resolve().then(() => action({ dispatch, reconcile: async () => o.info() })) };
  return o;
}
// The app as recolourLayers sees it: the real Style, steps and vector adapter, the presented pin of the owner, a toast sink.
function host(o, extra) {
  const notices = [], root = Object.assign({ state: { tool: 'select', activeLayerIdx: 0 }, selectedPaths: [], notices, showToast: (t) => notices.push(t), updateUI() {},
    NemoNativeSelectionSteps: Steps, NemoNativeObjectVector: Vector, NemoNativeObjectProject: { desktop: () => o.session },
    NemoNativeSelectOverlay: { show() {}, selectionContext: () => 'ctx' },
    NemoSelectCanvasIntent: { presentedState: () => ({ pin: o.info(), presentation: { frame: 0 } }), presentedSettled: async () => null,
      layerList: (_root, pin) => pin.layers, pickContext: () => 'ctx' } }, extra);
  return root;
}
const stroke = (fill, strokeColor, extra) => Object.assign({ fillColor: fill, strokeColor, hasRealStroke: !!strokeColor }, extra);
// Three layers; L1 has three stored frames (frame 1 held: no stored strokes of its own), L2 one, L3 one.
function doc() {
  return [
    { uid: 'L1', frames: [{ strokes: [stroke('#ff0000', '#112233'), stroke('#778899', '#ff0000')] }, { strokes: [] },
      { strokes: [stroke('#ff0000', null), stroke(null, '#ff0000', { preTextureStroke: '#ff0000' })] },
      { strokes: [stroke('#00ff00', null, { fillGradient: { stops: [{ color: '#ff0000' }, { color: '#0000ffcc' }] } })] }] },
    { uid: 'L2', frames: [{ strokes: [stroke('#ff0000', '#ff0000'), stroke('#FF0000', null)] }] },
    { uid: 'L3', frames: [{ strokes: [stroke('#ff000080', '#123456')] }] },
  ];
}
const baseLayers = (layers) => layers.map((l) => ({ frames: l.frames }));
const nativeLayers = (o) => o.layers.map((l) => ({ frames: l.frames }));

test('the whole-layer scope recolours every stored frame of the active layer like the baseline: same count, same document, ONE request and ONE undo entry', async () => {
  for (const [from, to] of [['#ff0000', '#00aa00'], ['#FF0000', '#00aa0080'], ['#112233', '#ffffff'], ['#ff000080', '#000000']]) {
    for (const active of [0, 1, 2]) {
      const o = owner(doc()), root = host(o, { state: { tool: 'select', activeLayerIdx: active } });
      const base = baseline(baseLayers(doc()), 'layer', active, [], from, to);
      const res = await Style.recolourLayers(root, from, to, [active]);
      assert.equal(res.count, base.count, `${from} on layer ${active}: count`);
      assert.equal(res.status, base.count ? 'applied' : 'nomatch');
      assert.deepEqual(nativeLayers(o), base.after, `${from} on layer ${active}: the same stored strokes`);
      assert.equal(o.requests.length, 1, 'one native request');
      assert.deepEqual(o.requests[0].payload, { command: 'object.vector.recolour', recolour: { contextId: 'scene-root', layerUids: [o.layers[active].uid], from: from.toLowerCase(), to: to.toLowerCase() } });
      assert.equal(o.history.length, base.undo && base.count ? 1 : 0, 'one undo entry when something changed');
      if (base.count) { o.undo(); assert.deepEqual(nativeLayers(o), baseLayers(doc()), 'one undo restores every frame'); }
    }
  }
});

test('the selected-layers scope lists every selected layer in ONE request; fill only, stroke only and both match the baseline', async () => {
  for (const [selection, from] of [[[0, 1], '#ff0000'], [[0, 2], '#123456'], [[1], '#ff0000'], [[0, 1, 2], '#ff000080']]) {
    const o = owner(doc()), base = baseline(baseLayers(doc()), 'selection', 0, selection, from, '#abcdef');
    const res = await Style.recolourLayers(host(o), from, '#abcdef', selection);
    assert.deepEqual([res.count, res.layers], [base.count, base.layers], `${selection} ${from}`);
    assert.deepEqual(nativeLayers(o), base.after);
    assert.deepEqual(o.requests.map((r) => r.payload.recolour.layerUids), [selection.map((i) => o.layers[i].uid)]);
  }
});

test('a colour not present sends one request, changes nothing, adds no undo entry and reports no match', async () => {
  const o = owner(doc()), res = await Style.recolourLayers(host(o), '#0a0b0c', '#ffffff', [0, 1]);
  assert.equal(baseline(baseLayers(doc()), 'selection', 0, [0, 1], '#0a0b0c', '#ffffff').count, 0);
  assert.deepEqual([res.status, res.count, o.history.length, o.revision], ['nomatch', 0, 0, 0]);
  assert.deepEqual(nativeLayers(o), baseLayers(doc()));
});

test('a locked layer refuses the whole request with a notice and nothing written; a hidden layer is recoloured', async () => {
  const locked = doc(); locked[1].locked = true;
  const o = owner(locked), root = host(o), res = await Style.recolourLayers(root, '#ff0000', '#000000', [0, 1]);
  assert.equal(res.status, 'unavailable'); assert.equal(o.revision, 0); assert.deepEqual(nativeLayers(o), baseLayers(doc()), 'not half applied: layer 0 untouched too');
  assert.match(root.notices.at(-1), /locked/);
  const hidden = doc(); hidden[1].visible = false;
  const h = owner(hidden), done = await Style.recolourLayers(host(h), '#ff0000', '#000000', [1]);
  assert.equal(done.count, baseline(baseLayers(doc()), 'layer', 1, [], '#ff0000', '#000000').count);
});

test('a refused request leaves the document as it was and says so; a stale origin sends nothing', async () => {
  const o = owner(doc(), { refuse: 'stale_revision' }), root = host(o), res = await Style.recolourLayers(root, '#ff0000', '#000000', [0]);
  assert.equal(res.status, 'unavailable'); assert.equal(root.notices.at(-1), 'The colours could not be replaced.');
  assert.deepEqual(nativeLayers(o), baseLayers(doc()));
  const s = owner(doc()), stale = host(s);
  stale.NemoSelectCanvasIntent.presentedState = () => ({ pin: { ...s.info(), contentRevision: 7 }, presentation: { frame: 0 } });
  const r = await Style.recolourLayers(stale, '#ff0000', '#000000', [0]);
  assert.deepEqual([r.status, s.requests.length], ['stale', 0]); assert.match(stale.notices.at(-1), /document changed/);
});

test('contract limits: 64 layers go in one request, 65 are refused before sending; an invalid colour or the same colour sends nothing', async () => {
  const many = Array.from({ length: 65 }, (_, n) => ({ uid: 'L' + n, frames: [{ strokes: [stroke('#ff0000', null)] }] }));
  const o = owner(many), all = Array.from({ length: 65 }, (_, n) => n);
  const refused = await Style.recolourLayers(host(o), '#ff0000', '#000000', all);
  assert.deepEqual([refused.status, o.requests.length], ['too_large', 0]);
  const ok = await Style.recolourLayers(host(o), '#ff0000', '#000000', all.slice(0, 64));
  assert.deepEqual([ok.status, ok.count, ok.layers, o.requests.length, o.history.length], ['applied', 64, 64, 1, 1]);
  for (const [from, to] of [['red', '#000000'], ['#ff0000', '#00'], ['#00ff00', '#00FF00']]) {
    const p = owner(doc()), res = await Style.recolourLayers(host(p), from, to, [0]);
    assert.equal(p.requests.length, 0, `${from} -> ${to}`); assert.ok(['invalid', 'nomatch'].includes(res.status));
  }
});

test('native differences from the baseline: an opaque alpha byte is the same colour; masks, bitmap brush anchors and a stroke that is not real are left alone', async () => {
  const layers = [{ uid: 'L1', frames: [{ strokes: [stroke('#ff0000ff', null), stroke('#ff0000', null, { isMask: true }), stroke(null, '#ff0000', { bitmapBrush: {} }),
    { fillColor: null, strokeColor: '#ff0000', hasRealStroke: false }] }] }];
  const o = owner(layers), res = await Style.recolourLayers(host(o), '#ff0000', '#000000', [0]);
  assert.equal(res.count, 1, 'only the opaque fill');
  assert.equal(baseline(baseLayers(layers), 'layer', 0, [], '#ff0000', '#000000').count, 3, 'the baseline compared exact strings and rewrote masks, anchors and hidden strokes');
});

// ---- the palette: the scope picks the command and the toast --------------------------------------------------------------------------------------------------
function unit(result, selection) {
  const asked = [];
  const h = fixture({ metadata: { palettes: [{ id: 'p', name: 'P', colors: ['#ff0000', '#0000ff', '#00ff00'] }], activePaletteIdx: 0 },
    extend(root) {
      root.NemoNativeSelectionStyle = {
        recolourLayer: async (r, from, to) => { asked.push(['frame', from, to]); return result; },
        recolourLayers: async (r, from, to, idxs) => { asked.push(clone(['frames', from, to, Array.from(idxs)])); return result; } };
      root._layerSel = selection;
    } });
  const scope = h.elements['palette-replace-scope'];
  scope.options = ['frame', 'layer', 'selection'].map((value) => ({ value, disabled: true, title: '' }));
  return { h, asked, scope };
}
const replace = async (h) => { h.elements['btn-palette-replace'].fire('click'); h.swatches()[0].fire('click'); h.swatches()[1].fire('click'); await h.settled(); await settle(); };

test('palette: the three scopes are enabled; "layer" asks for the active layer and "selection" for the selected layers, and the toast names the layers', async () => {
  const layer = unit({ status: 'applied', count: 5, layers: 1 }, [0, 2]); await layer.h.ready();
  assert.deepEqual(layer.scope.options.map((o) => o.disabled), [false, false, false]);
  layer.h.root.state.activeLayerIdx = 2; layer.scope.value = 'layer';
  await replace(layer.h);
  assert.deepEqual(layer.asked, [['frames', '#ff0000', '#0000ff', [2]]]);
  assert.equal(layer.h.notices.at(-1), '5 colour(s) replaced');
  const sel = unit({ status: 'applied', count: 7, layers: 2 }, [0, 2]); await sel.h.ready();
  sel.h.root._layerSel = [0, 2]; // the projection selects the active row on open; the user then Shift-selects a second layer
  sel.scope.value = 'selection'; await replace(sel.h);
  assert.deepEqual(sel.asked, [['frames', '#ff0000', '#0000ff', [0, 2]]]);
  assert.equal(sel.h.notices.at(-1), '7 colour(s) replaced (2 layers)', 'baseline: count, suffix, and the layer count with the layers word');
  const none = unit({ status: 'nomatch', count: 0 }, []); await none.h.ready();
  none.h.root.state.activeLayerIdx = 0; none.h.root._layerSel = []; none.scope.value = 'selection'; await replace(none.h);
  assert.deepEqual(none.asked, [['frames', '#ff0000', '#0000ff', [0]]], 'no selected layer: the active one');
  assert.equal(none.h.notices.at(-1), 'No match in the chosen scope');
  assert.equal(none.h.edits().length, 0, 'the palette itself is untouched');
});
