'use strict';
// #2373: Safety zones and Clip to canvas on a native object project are pure view overlays: drawn from the native presentation
// view, no engine command, no revision change, never in an export, baseline geometry at every zoom. "Show transparency" is a pure
// view FLAG of the preview request: the engine paints the checker behind the artwork, so the module draws nothing for it.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path');
const Intent = require('../src/js/adapters/select-canvas-intent.js');
const Aids = require('../src/js/adapters/native-view-aids-ui.js');

function el(tag) {
  return { tag, attrs: {}, style: {}, children: [], removed: false,
    setAttribute(k, v) { this.attrs[k] = String(v); },
    appendChild(c) { this.children.push(c); c.parentNode = this; return c; },
    get nextSibling() { const p = this.parentNode, i = p ? p.children.indexOf(this) : -1; return i < 0 ? null : p.children[i + 1] || null; },
    insertBefore(c, ref) { const i = ref ? this.children.indexOf(ref) : -1; if (i < 0) this.children.push(c); else this.children.splice(i, 0, c); c.parentNode = this; return c; },
    remove() { this.removed = true; if (this.parentNode) this.parentNode.children = this.parentNode.children.filter((c) => c !== this); } };
}
function harness(transform = [1, 0, 0, 1, 0, 0], native = true) {
  const body = el('body'), frames = [], calls = [], previews = [];
  const pin = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 7, documentSnapshotId: 'native-object:d:7', canvasW: 1920, canvasH: 1080, layers: [] };
  let presentation = { ...pin, owner: 'native', status: 'presented', contextId: 'scene-root', frame: 0 };
  const rect = { left: 10, top: 20, width: 960, height: 540 };
  // #canvas-area: the canvas, then the chrome drawn over it (frame info, zoom pills); the Labs floating tool bar is a fixed sibling (z 6).
  const area = el('div'), canvas = el('canvas'), info = el('div'), floatBar = el('div');
  canvas.getBoundingClientRect = () => rect; floatBar.style.zIndex = '6';
  area.appendChild(canvas); area.appendChild(info); body.appendChild(area); body.appendChild(floatBar);
  // Any engine route (a command, a write, a read of the document) is recorded: a view aid must use none of them.
  // renderPreview is the one sanctioned route (a presentation request, no command): it is recorded apart from the forbidden ones.
  const session = new Proxy({ info: () => pin, isActive: () => true, blocksLegacy: () => true, readPresentedObjectSession: () => ({ ...pin, presentation }),
    renderPreview: (frame) => { previews.push(frame); return Promise.resolve(); } },
    { get(t, k) { if (k in t) return t[k]; return (...a) => { calls.push(String(k)); }; } });
  const classes = new Set();
  const button = { classList: { toggle: (c, on) => { if (on) classes.add(c); else classes.delete(c); } } };
  const root = { state: { canvasClip: false, safetyZones: false, previewAlphaBg: false, currentFrame: 5 },
    document: { body, getElementById: () => canvas, createElementNS: (_n, tag) => el(tag) },
    requestAnimationFrame: (fn) => frames.push(fn),
    NemoNativeObjectProject: { desktop: () => (native ? session : null) },
    NemoNativeViewportUnderlay: { canvasMapping: { transform: () => transform } },
    NemoSelectCanvasIntent: Intent, NemoNativeViewAids: Aids };
  return { root, body, rect, button, classes, calls, previews, pin, area, canvas, info, floatBar,
    setView: (t) => { transform = t; presentation = { ...presentation }; },
    tick: () => frames.splice(0).forEach((fn) => fn()),
    svgs: () => area.children.concat(body.children).filter((c) => c.tag === 'svg') };
}
const nums = (s) => s.split(/[ ,]+/).map(Number);

test('toggles send no engine command and leave the content revision untouched', () => {
  const h = harness();
  for (const kind of ['safety', 'clip', 'alpha', 'safety', 'clip', 'alpha']) assert.equal(Aids.toggle(h.root, kind, h.button), true);
  assert.deepEqual(h.calls, []);
  assert.equal(h.pin.contentRevision, 7);
  assert.equal(h.svgs().length, 0); // all three turned off again
  assert.deepEqual(h.previews, [5, 5]); // only the two alpha toggles asked for a preview, at the current playhead
  assert.deepEqual([h.root.state.canvasClip, h.root.state.safetyZones, h.root.state.previewAlphaBg], [false, false, false]);
});

test('the button mirrors the flag and the legacy path keeps the click when no native object project is presented', () => {
  const h = harness();
  Aids.toggle(h.root, 'safety', h.button);
  assert.ok(h.classes.has('active'));
  Aids.toggle(h.root, 'safety', h.button);
  assert.ok(!h.classes.has('active'));
  const legacy = harness([1, 0, 0, 1, 0, 0], false);
  assert.equal(Aids.toggle(legacy.root, 'safety', legacy.button), false);
  assert.equal(legacy.root.state.safetyZones, false);
  assert.equal(legacy.svgs().length, 0);
});

for (const [name, V] of [['fit', [1, 0, 0, 1, 0, 0]], ['zoom 2 panned', [2, 0, 0, 2, -300, 120]], ['zoom 0.25', [0.25, 0, 0, 0.25, 700, 400]]]) {
  test(`safety zones at ${name} sit at the baseline 5% and 10% insets, 1 screen px, 200/255 alpha`, () => {
    const h = harness(V);
    Aids.toggle(h.root, 'safety', h.button);
    const [svg] = h.svgs();
    assert.equal(svg.attrs.viewBox, '0 0 1920 1080');
    assert.equal(svg.style.pointerEvents, 'none');
    assert.equal(svg.style.position, 'fixed');
    assert.deepEqual([svg.style.left, svg.style.top, svg.style.width, svg.style.height], ['10px', '20px', '960px', '540px']);
    const [action, title] = svg.children;
    const map = (x, y) => [V[0] * x + V[2] * y + V[4], V[1] * x + V[3] * y + V[5]];
    const exp = (p) => [map(1920 * p, 1080 * p), map(1920 * (1 - p), 1080 * p), map(1920 * (1 - p), 1080 * (1 - p)), map(1920 * p, 1080 * (1 - p))];
    assert.deepEqual(action.attrs.points.split(' ').map(nums), exp(0.05));
    assert.deepEqual(title.attrs.points.split(' ').map(nums), exp(0.1));
    assert.equal(action.attrs.stroke, 'rgb(255,210,0)');
    assert.equal(title.attrs.stroke, 'rgb(255,90,90)');
    assert.equal(Number(action.attrs['stroke-opacity']), 200 / 255);
    assert.equal(action.attrs['vector-effect'], 'non-scaling-stroke');
    assert.equal(action.attrs['stroke-width'], '1');
    assert.equal(action.attrs.fill, 'none');
  });
  test(`clip at ${name} covers everything outside the artboard in the baseline colour`, () => {
    const h = harness(V);
    Aids.toggle(h.root, 'clip', h.button);
    const [svg] = h.svgs(), band = svg.children[0];
    assert.equal(band.attrs.fill, 'rgb(35,35,48)');
    assert.equal(band.attrs['fill-rule'], 'evenodd');
    const [outer, inner] = band.attrs.d.split('Z').filter(Boolean).map((s) => s.replace(/[ML]/g, ' ').trim().split(/\s+/).map(Number));
    assert.deepEqual(outer, [-100000, -100000, 100000, -100000, 100000, 100000, -100000, 100000]);
    const map = (x, y) => [V[0] * x + V[2] * y + V[4], V[1] * x + V[3] * y + V[5]];
    assert.deepEqual(inner, [].concat(map(0, 0), map(1920, 0), map(1920, 1080), map(0, 1080)));
    assert.equal(svg.style.zIndex, 'auto'); // under the Select overlay (z 20) and the canvas chrome, like the baseline layer order
  });
}

test('Clip bands cover the whole canvas area, where the native surface shows off-page artwork as the baseline pasteboard does', () => {
  const h = harness([0.4, 0, 0, 0.4, 576, 324]), areaRect = { left: 0, top: 0, width: 980, height: 600 };
  h.area.getBoundingClientRect = () => areaRect;
  h.root.document.getElementById = (id) => (id === 'canvas-area' ? h.area : h.canvas);
  Aids.toggle(h.root, 'clip', h.button);
  const [svg] = h.svgs();
  assert.deepEqual([svg.style.left, svg.style.top, svg.style.width, svg.style.height], ['0px', '0px', '980px', '600px']);
  // Same composition units as the document box (1920 / 960 = 2 per CSS px), shifted to the area's corner.
  assert.deepEqual(nums(svg.attrs.viewBox), [-20, -40, 1960, 1200]);
});

test('"Show transparency" only flips the view flag and asks for a preview: no overlay, no command, nothing for an export to contain', () => {
  const h = harness([2, 0, 0, 2, -300, 120]);
  assert.equal(Aids.toggle(h.root, 'alpha', h.button), true);
  assert.equal(h.root.state.previewAlphaBg, true);
  assert.ok(h.classes.has('active'));
  assert.equal(h.svgs().length, 0, 'the checker is engine pixels behind the artwork, not an SVG over the canvas');
  assert.deepEqual(h.previews, [5]);
  assert.deepEqual(h.calls, []);
  assert.equal(h.pin.contentRevision, 7);
  Aids.notify(h.root); h.tick();
  assert.equal(h.svgs().length, 0, 'a view change redraws no checker either');
  assert.equal(Aids.toggle(h.root, 'alpha', h.button), true);
  assert.equal(h.root.state.previewAlphaBg, false);
  assert.ok(!h.classes.has('active'));
  assert.deepEqual(h.previews, [5, 5]);
  // a native project that is not active asks for nothing; the flag still flips for the next preview
  const idle = harness();
  idle.root.NemoNativeObjectProject.desktop = () => ({ isActive: () => false, info: () => idle.pin, readPresentedObjectSession: () => ({ ...idle.pin, presentation: {} }) });
  Aids.toggle(idle.root, 'alpha', idle.button);
  assert.deepEqual(idle.previews, []);
  const src = fs.readFileSync(path.join(__dirname, '../src/js/adapters/native-view-aids-ui.js'), 'utf8');
  assert.ok(!/checkerGrid|fill-opacity.*CHECK|CHECK_PX/.test(src));
});

test('an aid follows the view: a pan/zoom presentation redraws in place on the next frame, and is dropped without a presentation', () => {
  const h = harness();
  Aids.toggle(h.root, 'safety', h.button);
  const first = h.svgs()[0];
  h.setView([2, 0, 0, 2, 10, 10]);
  Aids.notify(h.root);
  assert.equal(h.svgs()[0], first); // not yet: the redraw is queued
  h.tick();
  assert.equal(first.removed, true);
  assert.equal(h.svgs().length, 1);
  assert.deepEqual(nums(h.svgs()[0].children[0].attrs.points.split(' ')[0]), [2 * 96 + 10, 2 * 54 + 10]);
  h.root.NemoNativeObjectProject = { desktop: () => null };
  Aids.notify(h.root); h.tick();
  assert.equal(h.svgs().length, 0);
});

test('aids on from a loaded project draw when the presentation arrives and stack in baseline order', () => {
  const h = harness();
  Object.assign(h.root.state, { canvasClip: true, safetyZones: true, previewAlphaBg: true });
  Aids.notify(h.root); h.tick();
  const [under, over] = h.svgs();
  assert.deepEqual(under.children.map((c) => c.tag), ['path']); // the clip mask only: the checker is drawn by the engine
  assert.equal(over.children.length, 2);
  assert.ok(Number(over.style.zIndex) > 20); // safety above the selection handles, as in the baseline
});

test('Clip to canvas stays under the canvas chrome: the floating tool bar and the frame info are not clipped with the page', () => {
  const h = harness([0.4, 0, 0, 0.4, 300, 200]);
  Aids.toggle(h.root, 'clip', h.button);
  const [svg] = h.svgs();
  // Seated right after the canvas with no stacking layer of its own: the chrome that follows the canvas, and every positive z-index
  // (the Labs floating tool bar at 6), paints over the bands, as over the baseline's scene-item bands.
  assert.equal(svg.parentNode, h.area);
  assert.deepEqual(h.area.children.map((n) => [h.canvas, svg, h.info].indexOf(n)), [0, 1, 2]);
  assert.equal(svg.style.zIndex, 'auto');
  assert.ok(Number(h.floatBar.style.zIndex) > 0);
  Aids.toggle(h.root, 'clip', h.button);
  assert.deepEqual(h.area.children.map((n) => [h.canvas, h.info].indexOf(n)), [0, 1], 'turning Clip off removes the bands');
});

test('export stays unaffected: the module is DOM-only, outside every export path, and registered once', () => {
  const src = fs.readFileSync(path.join(__dirname, '../src/js/adapters/native-view-aids-ui.js'), 'utf8');
  assert.ok(!/invoke|tauri|\bcommand\(|submit|writeDocument|exportFrame/i.test(src.replace(/\/\*[\s\S]*?\*\//, '')));
  for (const f of ['export.js', 'rive-export.js']) {
    const p = path.join(__dirname, '../src/js', f);
    if (fs.existsSync(p)) assert.ok(!/NemoNativeViewAids/.test(fs.readFileSync(p, 'utf8')), f);
  }
  const html = fs.readFileSync(path.join(__dirname, '../src/index.html'), 'utf8');
  assert.equal(html.split('js/adapters/native-view-aids-ui.js').length - 1, 1);
});

test('the three toolbar buttons delegate to the native aids before the legacy flag-flip, and the repaint paths notify them', () => {
  const read = (f) => fs.readFileSync(path.join(__dirname, '../src/js', f), 'utf8');
  const tl = read('timeline.js');
  for (const [id, kind, legacy] of [['btn-clip', 'clip', 'setCanvasClip'], ['btn-safety', 'safety', 'setSafetyZones']]) {
    const line = tl.split('\n').find((l) => l.includes(`getElementById('${id}').addEventListener`));
    assert.ok(line.indexOf(`NemoNativeViewAids.toggle(window,'${kind}'`) > 0 && line.indexOf(`NemoNativeViewAids.toggle(window,'${kind}'`) < line.indexOf(legacy), id);
  }
  const at = tl.indexOf("_btnAlphaBg.addEventListener('click'");
  assert.ok(tl.indexOf("toggle(window,'alpha'", at) > at && tl.indexOf("toggle(window,'alpha'", at) < tl.indexOf('state.previewAlphaBg=!state.previewAlphaBg', at));
  assert.match(read('adapters/native-viewport-underlay.js'), /NemoNativeViewAids/);
  assert.match(read('adapters/native-object-project.js'), /NemoNativeViewAids/);
});
