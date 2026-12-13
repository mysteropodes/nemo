'use strict';
// #2371: the Curve editor on a native project. The real motion-graph.js, native-motion-graph(-model).js, native-motion-key-edit.js and
// native-motion-key-clipboard.js run in a vm over a fake native owner (key tracks, selection, history) whose writes are checked against the
// real public contracts (track edit: native-property-contract.js; key paste: native-object-rig-contract.js) and applied with the engine's
// semantics. The drawing is compared with the baseline editor drawing the same keys through the baseline evaluator (motion.js
// rawValueAtFrame, extracted). Each committed gesture is exactly one write, hence one history entry; a click writes nothing.
const test = require('node:test'), assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const Contract = require('../src/js/adapters/native-property-contract.js');
const Rig = require('../src/js/adapters/native-object-rig-contract.js');
const I18N = require('../src/js/adapters/i18n-native-text.js');
const SRC = (f) => fs.readFileSync(path.join(__dirname, '..', 'src/js', f), 'utf8');
const clone = (v) => JSON.parse(JSON.stringify(v));
const A = { contextId: 'scene-root', layerUid: 'A' };
const DEF = [{ x: 0, y: 0 }, { x: 0.25, y: 0.156 }, { x: 0.5, y: 0.5 }, { x: 0.75, y: 0.844 }, { x: 1, y: 1 }];
const EASE = [{ x: 0, y: 0 }, { x: 0.25, y: 0.09 }, { x: 0.5, y: 0.5 }, { x: 0.75, y: 0.91, tx: 0.1, ty: 0 }, { x: 1, y: 1 }];
const track = Contract.create({ exact: (v, req, opt) => { for (const k of req) if (!(k in v)) throw new TypeError('missing ' + k); for (const k of Object.keys(v)) if (!req.includes(k) && !(opt || []).includes(k)) throw new TypeError('extra ' + k); },
  revision() {}, objectUid() {}, frame() {}, id() {}, plain: (v) => !!v && typeof v === 'object' && !Array.isArray(v), has: (v, k) => Object.prototype.hasOwnProperty.call(v, k) });
const seed = () => [
  { target: A, property: 'position', keys: [{ frame: 2, v: [0, 0], curvePoints: clone(EASE), hIn: [0, 0], hOut: [30, -20] }, { frame: 12, v: [100, 50], hIn: [-10, 0], hOut: [0, 0], lockTo: 'in', color: '#e8b64c' }, { frame: 20, v: [40, 80] }] },
  { target: A, property: 'rotation', keys: [{ frame: 0, v: [0], hold: true }, { frame: 8, v: [90] }] }];

class El {
  constructor(id, doc) { this.id = id; this.doc = doc; this.listeners = {}; this.dataset = {}; this.style = {}; this.attrs = {}; this.title = ''; this.children = []; this.html = '';
    this.clientHeight = 300; this.clientWidth = 400; this.scrollLeft = 0;
    const set = new Set(); this.classList = { toggle: (c, on) => { (on === undefined ? !set.has(c) : on) ? set.add(c) : set.delete(c); }, contains: (c) => set.has(c), add: (c) => set.add(c), remove: (c) => set.delete(c) }; }
  addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  removeAttribute(k) { delete this.attrs[k]; }
  appendChild(c) { c.parentNode = this; this.children.push(c); if (c.id) this.doc.nodes.set(c.id, c); return c; }
  contains(x) { for (let n = x; n; n = n.parentNode) if (n === this) return true; return false; }
  querySelector(sel) { return sel === 'svg' ? { getBoundingClientRect: () => ({ left: 0, top: 0 }) } : sel === '.mg-legend' ? { style: {} } : null; }
  get innerHTML() { return this.html; }
  set innerHTML(v) { this.html = v; }
}
function base(native) {
  const doc = { capture: {}, bubble: {}, nodes: new Map(),
    addEventListener(type, fn, cap) { const t = cap ? doc.capture : doc.bubble; (t[type] = t[type] || []).push(fn); },
    getElementById(id) { return doc.nodes.get(id) || null; }, createElement() { return new El(null, doc); } };
  ['btn-mgraph', 'frame-grid', 'fg-wrap'].forEach((id) => doc.nodes.set(id, new El(id, doc)));
  const toasts = [];
  const win = { document: doc, FC: 10, showToast: (m) => toasts.push(m), NemoNativeSelectionStyle: { native: () => native }, addEventListener() {},
    SM: { t: (k) => k }, state: { totalFrames: 24, currentFrame: 5, layers: [] }, console, TextEncoder, requestAnimationFrame: (f) => f() };
  win.window = win;
  const ctx = vm.createContext(win);
  ['animation/curve.js', 'adapters/native-inspector-unavailable.js', 'adapters/native-motion-key-clipboard.js', 'adapters/native-motion-key-edit.js',
    'motion-graph.js', 'adapters/native-motion-graph-model.js', 'adapters/native-motion-graph.js'].forEach((f) => vm.runInContext(SRC(f), ctx, { filename: f }));
  (doc.bubble.DOMContentLoaded || []).forEach((fn) => fn());
  return { win, doc, toasts, ctx };
}
// The fake native owner: key tracks, the shared key selection and a history of snapshots (one entry per applied write).
function world(options = {}) {
  const w = base(true), win = w.win;
  const eng = { tracks: seed(), sel: new Set(), history: [], writes: [], readable: true, failPaste: false };
  const id = (t, f) => t.property + '|' + f;
  const findTrack = (target, property) => eng.tracks.find((t) => t.target.layerUid === target.layerUid && t.property === property);
  function view() {
    if (!eng.readable) return null;
    const v = { pin: { contentRevision: eng.history.length }, frame: win.state.currentFrame,
      tracks: eng.tracks.map((t) => ({ target: t.target, property: t.property, items: t.keys.map((k) => Object.assign(clone(k), { selected: eng.sel.has(id(t, k.frame)) })) })) };
    Object.defineProperties(v, { isCurrent: { value: () => true }, selectKeys: { value(keys) {
      if (!Array.isArray(keys) || keys.some((a) => !findTrack(a.target.target, a.target.property) || !findTrack(a.target.target, a.target.property).keys.some((k) => k.frame === a.frame))) return false;
      eng.sel = new Set(keys.map((a) => a.target.property + '|' + a.frame)); win.NemoNativeLayerRangeDesktop.refreshKeys(); return true;
    } } });
    return v;
  }
  function commit() { eng.history.push(clone(eng.tracks)); return { applied: true, historyEntriesAdded: 1 }; }
  const ports = {
    readKeyTimelines: view, localKeys: () => [...eng.sel].sort(), translate: (k, f) => f, notify: (m) => win.showToast(m),
    context: () => ({ frame: win.state.currentFrame, layers: ['A'], active: A }),
    async reopen(target, property, frames) { eng.tracks.filter((t) => t.property === property).forEach((t) => { t.keys.forEach((k) => eng.sel.delete(id(t, k.frame))); frames.forEach((f) => eng.sel.add(id(t, f))); }); },
    async editPropertyTrack(payload) {
      track.trackPayload(clone(payload)); eng.writes.push(clone(payload));
      assert.equal(payload.action.kind, 'shift');
      payload.selections.forEach((s) => { const t = findTrack(s.target, s.property); t.keys.find((k) => k.frame === s.frame).frame += payload.action.delta; t.keys.sort((a, b) => a.frame - b.frame); });
      return commit();
    },
    async pasteKeys(payload) {
      // Validated as the transport sees it (a plain JSON object of this realm, not the vm's).
      Rig.payload('command.document.object.property.keys.paste', clone(payload)); eng.writes.push(clone(payload));
      if (eng.failPaste) throw new Error('refused');
      payload.tracks.forEach((p) => { const t = findTrack(p.target, p.property); p.keys.forEach((k) => {
        const at = payload.frame + k.dt, old = t.keys.find((o) => o.frame === at);
        if (!old) throw new Error('the graph only overwrites keys it shows');
        old.v = k.v.slice(); old.curvePoints = k.curvePoints ? clone(k.curvePoints) : clone(DEF);
        if (k.hold === true) old.hold = true; else if ('hold' in old) old.hold = false; // engine: handles, lock and tint stay
      }); });
      return commit();
    } };
  const editor = win.NemoNativeMotionKeyEdit.createEditor(ports);
  if (!options.noOwner) win.NemoNativeMotionKeyEdit.install(w.doc, { ownsNativeMotion: () => true, hasSelection: () => eng.sel.size > 0, edit: (a, o) => editor.edit(a, o) });
  // Inside the vm, `window` is the contextified global, not the sandbox object: the editor keys its state by that one.
  const inner = vm.runInContext('globalThis', w.ctx);
  win.NemoNativeLayerRangeDesktop = { keyTracks: () => view(), refreshKeys: () => win.NemoNativeMotionGraph.keysChanged(inner) };
  win.SMMotion = { propLabel: (p) => 'L:' + p, getKeySelection() { throw new Error('legacy selection read'); }, rawValueAtFrame() { throw new Error('legacy value read'); } };
  return Object.assign(w, { eng, graph: () => w.doc.nodes.get('motion-graph'), st: () => win.NemoNativeMotionGraph._test.state(inner) });
}
const flush = () => new Promise((r) => setImmediate(r));
function circle(w, cls, attrs) { // the drawn handle as a target element, located from the painted SVG
  const html = w.graph().html, re = new RegExp('<circle class="' + cls + '" ([^>]*)>', 'g');
  for (const m of html.matchAll(re)) {
    const data = Object.fromEntries([...m[1].matchAll(/data-(\w)="(\d+)"/g)].map((x) => [x[1], x[2]]));
    if (Object.keys(attrs).every((k) => data[k] === String(attrs[k]))) {
      const el = new El(null, w.doc); el.classList.add(cls); el.dataset = data; el.parentNode = w.graph();
      return { el, x: +/cx="([-\d.]+)"/.exec(m[1])[1], y: +/cy="([-\d.]+)"/.exec(m[1])[1] };
    }
  }
  throw new Error('no ' + cls + ' ' + JSON.stringify(attrs));
}
async function drag(w, h, dx, dy, mods = {}) {
  const ev = (x, y) => Object.assign({ target: h.el, clientX: x, clientY: y, preventDefault() {}, stopPropagation() {} }, mods);
  w.doc.capture.mousedown.forEach((fn) => fn(ev(h.x, h.y)));
  if ((dx || dy) && !mods.direct) w.doc.bubble.mousemove.forEach((fn) => fn(ev(h.x + dx / 2, h.y + dy / 2)));
  if (dx || dy) { w.doc.bubble.mousemove.forEach((fn) => fn(ev(h.x + dx, h.y + dy))); }
  w.doc.bubble.mouseup.forEach((fn) => fn(ev(h.x + dx, h.y + dy)));
  for (let i = 0; i < 6; i++) await flush();
}
// The baseline evaluator, extracted from motion.js (it lives inside a 13k-line IIFE).
function baselineRaw() {
  const src = SRC('motion.js'), cut = (from, to) => src.slice(src.indexOf(from), src.indexOf(to, src.indexOf(from)));
  const body = cut('function segmentIndexAtFrame(', '\n\n  // The value of') + cut('function rawValueAtFrame(', '\n  // ---- Expression engine');
  return vm.runInNewContext('(function(){' + body + 'return rawValueAtFrame;})()', {
    trackFor: (ld, prop) => ld.motion[prop], staticValue: () => [0], DEFAULT_CURVE: DEF, evalCurvePoints: require('../src/js/animation/curve.js').evalCurvePoints });
}

test('native: Shift+F3 / the button open the native editor over the hidden grid, from the native key read only', () => {
  const w = world();
  assert.equal(w.doc.nodes.get('btn-mgraph').attrs['aria-disabled'], undefined, 'no unavailable mark');
  assert.equal(w.win.SMMotionGraph.toggle(), true);
  assert.equal(w.doc.nodes.get('frame-grid').style.visibility, 'hidden');
  assert.equal(w.doc.nodes.get('btn-mgraph').classList.contains('on'), true);
  const html = w.graph().html;
  assert.equal((html.match(/class="mg-key"/g) || []).length, 3 * 2 + 2, 'every key of every dimension');
  assert.equal((html.match(/class="mg-ease"/g) || []).length, 3 * 2, 'the waypoints of the authored curve, per dimension');
  assert.match(html, /L:position&nbsp;X.*L:position&nbsp;Y.*L:rotation/);
  assert.deepEqual(w.toasts, []);
  assert.equal(w.win.SMMotionGraph.toggle(), false);
  assert.equal(w.doc.nodes.get('frame-grid').style.visibility, '');
  assert.equal(w.graph().style.display, 'none');
  const b = w.doc.nodes.get('btn-mgraph');
  b.listeners.click[0].call(b, {}); assert.equal(w.win.SMMotionGraph.isOn(), true, 'click');
  b.listeners.contextmenu[0].call(b, { preventDefault() {} }); assert.equal(w.win.SMMotionGraph.mode(), 'speed', 'right-click swaps');
  assert.equal((w.graph().html.match(/mg-key/g) || []).length, 0, 'no key handles on the speed graph (baseline)');
  b.listeners.click[0].call(b, { altKey: true }); assert.equal(w.win.SMMotionGraph.isFrozen(), true, 'Alt+click freezes');
  assert.match(w.graph().html, /mgraphFrozen/);
  assert.equal(w.eng.history.length, 0);
});

test('native drawing equals the baseline editor drawing the same keys (curves, keys, waypoints)', () => {
  const w = world();
  w.win.SMMotionGraph.toggle(true);
  const native = w.graph().html.split('</svg>')[0];
  const legacy = base(false), raw = baselineRaw();
  legacy.win.state.layers = [{ motion: Object.fromEntries(seed().map((t) => [t.property, { keys: t.keys }])) }];
  legacy.win._motionExpandedLayer = 0;
  legacy.win.SMMotion = { getKeySelection: () => [], hasExpression: () => false, propLabel: (p) => p, rawValueAtFrame: raw, valueAtFrame: raw };
  legacy.win.SMMotionGraph.toggle(true);
  const old = legacy.doc.nodes.get('fg-wrap').children.find((c) => c.html).html.split('</svg>')[0];
  assert.equal(native, old);
  for (const mode of ['speed']) { w.win.SMMotionGraph.setMode(mode); legacy.win.SMMotionGraph.setMode(mode); }
  assert.equal(w.graph().html.split('</svg>')[0], legacy.doc.nodes.get('fg-wrap').children.find((c) => c.html).html.split('</svg>')[0]);
});

test('a key dragged vertically writes its value once (one key paste at its frame); handles, lock and tint stay; one history entry', async () => {
  const w = world();
  w.win.SMMotionGraph.toggle(true);
  const h = circle(w, 'mg-key', { t: 1, k: 1 }); // position Y of the key at frame 12
  const perPx = (w.st().rg.max - w.st().rg.min) / w.st().innerH;
  await drag(w, h, 0, -40);
  assert.equal(w.eng.history.length, 1);
  assert.deepEqual(w.eng.writes, [{ command: 'object.property.keys.paste', frame: 12, tracks: [{ target: A, property: 'position', keys: [{ dt: 0, v: [100, 50 + 40 * perPx] }] }] }]);
  const k = w.eng.tracks[0].keys[1];
  assert.deepEqual([k.v[0], k.hIn, k.hOut, k.lockTo, k.color], [100, [-10, 0], [0, 0], 'in', '#e8b64c']);
  assert.deepEqual([...w.eng.sel], ['position|12'], 'the clicked key is the selection (baseline)');
  assert.equal(w.win.NemoNativeMotionKeyEdit.hasClip(), false, 'the user key clipboard is not touched');
  assert.equal(w.st().model[1].keys[1].v[1], 50 + 40 * perPx, 'read after write: the graph redraws from the engine read');
});

test('a hold key keeps its hold; an authored curve is written back unchanged with the value', async () => {
  const w = world();
  w.win.SMMotionGraph.toggle(true);
  await drag(w, circle(w, 'mg-key', { t: 2, k: 0 }), 0, 30);
  assert.equal(w.eng.writes[0].tracks[0].keys[0].hold, true);
  assert.equal(w.eng.tracks[1].keys[0].hold, true);
  w.eng.sel.clear(); w.win.NemoNativeLayerRangeDesktop.refreshKeys(); // back to every open row
  await drag(w, circle(w, 'mg-key', { t: 0, k: 0 }), 0, 10);
  assert.deepEqual(w.eng.writes[1].tracks[0].keys[0].curvePoints, EASE, 'tangents included');
  assert.equal(w.eng.history.length, 2);
});

test('a key dragged horizontally is ONE shift of that key alone; the selection comes back around it; a clash moves nothing', async () => {
  const w = world();
  w.win.SMMotionGraph.toggle(true);
  await drag(w, circle(w, 'mg-key', { t: 0, k: 2 }), 0, 0); // select position@20 (the graph then shows position only, baseline scope)
  await drag(w, circle(w, 'mg-key', { t: 0, k: 1 }), 0, 0, { shiftKey: true }); // add position@12
  assert.deepEqual([...w.eng.sel].sort(), ['position|12', 'position|20']);
  assert.equal(w.eng.history.length, 0, 'selecting writes nothing');
  await drag(w, circle(w, 'mg-key', { t: 0, k: 1 }), -30, 1);
  assert.equal(w.eng.history.length, 1);
  assert.deepEqual(w.eng.writes, [{ command: 'object.property.track.edit', selections: [{ target: A, property: 'position', frame: 12 }], action: { kind: 'shift', delta: -3 } }]);
  assert.deepEqual(w.eng.tracks[0].keys.map((k) => k.frame), [2, 9, 20], 'the other selected key did not move (baseline moves the grabbed key)');
  assert.deepEqual([...w.eng.sel].sort(), ['position|20', 'position|9']);
  await drag(w, circle(w, 'mg-key', { t: 0, k: 1 }), -70, 0, { direct: true }); // onto the key at frame 2
  await drag(w, circle(w, 'mg-key', { t: 0, k: 2 }), 100, 0, { direct: true }); // past the last frame (23)
  assert.equal(w.eng.history.length, 1, 'refused moves write nothing');
});

test('an ease waypoint dragged writes the key curve once: that point moves (ordered, tangent dropped), the others stay', async () => {
  const w = world();
  w.win.SMMotionGraph.toggle(true);
  const h = circle(w, 'mg-ease', { t: 0, s: 0, w: 3 });
  await drag(w, h, -20, 15);
  assert.equal(w.eng.history.length, 1);
  const sent = w.eng.writes[0];
  assert.equal(sent.frame, 2);
  const cps = sent.tracks[0].keys[0].curvePoints;
  assert.deepEqual(sent.tracks[0].keys[0].v, [0, 0]);
  assert.deepEqual([cps[0], cps[1], cps[2], cps[4]], [EASE[0], EASE[1], EASE[2], EASE[4]]);
  assert.ok(Math.abs(cps[3].x - (0.75 - 20 / 100)) < 1e-9, 'x follows the drag over a 10-frame segment');
  assert.equal('tx' in cps[3], false);
  await drag(w, circle(w, 'mg-ease', { t: 0, s: 0, w: 1 }), 500, 0);
  const pts = w.eng.writes[1].tracks[0].keys[0].curvePoints;
  assert.ok(pts[1].x < pts[2].x && pts[1].x <= pts[2].x - 0.02 + 1e-12, 'a waypoint never passes its neighbour');
  assert.equal(w.eng.history.length, 2);
});

test('a click with no move writes nothing; a refused write says so once and changes nothing; no owner is unavailable', async () => {
  const w = world();
  w.win.SMMotionGraph.toggle(true);
  await drag(w, circle(w, 'mg-ease', { t: 0, s: 0, w: 2 }), 0, 0);
  assert.equal(w.eng.writes.length, 0);
  w.eng.failPaste = true;
  const before = clone(w.eng.tracks);
  await drag(w, circle(w, 'mg-key', { t: 0, k: 0 }), 0, 25);
  assert.equal(w.eng.history.length, 0);
  assert.deepEqual(w.eng.tracks, before);
  assert.deepEqual(w.toasts, ['The curve edit was refused.']);
  const n = world({ noOwner: true });
  n.win.SMMotionGraph.toggle(true);
  await drag(n, circle(n, 'mg-key', { t: 0, k: 0 }), 0, 25);
  assert.deepEqual([n.eng.writes.length, n.eng.history.length], [0, 0]);
  assert.deepEqual(n.toasts, ['The curve editor cannot write these keys right now.']);
});

test('no readable key row: an empty graph that says how to get curves, in the interface language', () => {
  const w = world();
  w.eng.readable = false;
  w.win.SM.t = (k) => I18N.fr[k] || k;
  w.win.SMMotionGraph.toggle(true);
  assert.match(w.graph().html, /Ouvrez les clés d’une propriété pour afficher sa courbe ici\./);
  assert.equal((w.graph().html.match(/mg-key/g) || []).length, 0);
  for (const lang of ['fr', 'ja', 'es']) for (const k of ['Open the keys of a property to draw its curve here.', 'The curve editor cannot write these keys right now.', 'The curve edit was refused.']) assert.ok(I18N[lang][k], lang + ' ' + k);
});

test('selected keys scope the graph to their properties (baseline rule); the read is refreshed when the timeline repaints its keys', async () => {
  const w = world();
  w.win.SMMotionGraph.toggle(true);
  await drag(w, circle(w, 'mg-key', { t: 2, k: 1 }), 0, 0);
  assert.doesNotMatch(w.graph().html, /L:position/);
  assert.match(w.graph().html, /L:rotation/);
  w.eng.sel.clear(); w.win.NemoNativeLayerRangeDesktop.refreshKeys();
  assert.match(w.graph().html, /L:position/);
});
