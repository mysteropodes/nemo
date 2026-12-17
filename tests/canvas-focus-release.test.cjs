'use strict';
// A press on the canvas releases the focus of a panel field. The installed-app defect: type 12 in Frames, press on an empty canvas
// area and draw a rectangle; the canvas tools cancel pointerdown (WebKit then skips the focus change), Frames stayed focused, and
// Edit > Undo ran the field's text undo (Frames back to 120, the rectangle kept) instead of the app history.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const { extractFunction } = require('./fixtures/lib/sandbox.cjs');
const Release = require('../src/js/adapters/canvas-focus-release.js');
const Menu = require('../src/js/adapters/edit-menu-history.js');
const ProjectLength = require('../src/js/adapters/native-project-length.js');

const ROOT = path.resolve(__dirname, '..');
const read = (file) => fs.readFileSync(path.join(ROOT, file), 'utf8');

// A small DOM: a tree with contains/closest, focus/blur that fire change once for an uncommitted value, and a dispatcher that runs
// window capture, document capture, then the capture listeners of each ancestor, honouring stopImmediatePropagation.
function dom() {
  const listeners = new Map(), log = [];
  const on = (node, type, fn, capture) => { const k = node; if (!listeners.has(k)) listeners.set(k, []); listeners.get(k).push({ type, fn, capture: capture === true || !!(capture && capture.capture) }); };
  const matches = (el, sel) => sel.split(',').some((s) => {
    s = s.trim();
    if (s === 'a[href]') return el.tagName === 'A' && el.href;
    if (s === '[contenteditable]') return el.contentEditableAttr === true;
    if (s === '[tabindex]') return el.tabIndexAttr === true;
    return el.tagName === s.toUpperCase();
  });
  function el(tagName, parent, extra = {}) {
    const node = Object.assign({ tagName, parent, children: [], isContentEditable: false, value: '', type: tagName === 'INPUT' ? 'text' : undefined }, extra);
    node.contains = (other) => { for (let n = other; n; n = n.parent) if (n === node) return true; return false; };
    node.closest = (sel) => { for (let n = node; n && n !== doc; n = n.parent) if (matches(n, sel)) return n; return null; };
    node.addEventListener = (type, fn, capture) => on(node, type, fn, capture);
    node.focus = () => { if (doc.activeElement !== node) { if (doc.activeElement.blur) doc.activeElement.blur(); doc.activeElement = node; node.committed = node.value; } };
    node.blur = () => {
      if (doc.activeElement !== node) return;
      doc.activeElement = body; log.push(['blur', node.id]);
      if (node.value !== node.committed) { node.committed = node.value; fire(node, 'change'); }
    };
    node.commit = () => { if (node.value !== node.committed) { node.committed = node.value; fire(node, 'change'); } };
    if (parent) parent.children.push(node);
    return node;
  }
  function fire(node, type) { (listeners.get(node) || []).filter((l) => l.type === type).forEach((l) => l.fn.call(node, { type, target: node })); }
  const doc = { getElementById: (id) => byId[id] || null, addEventListener: (type, fn, capture) => on(doc, type, fn, capture), execCommand(kind) { log.push(['execCommand', kind]); return true; } };
  const win = { document: doc, addEventListener: (type, fn, capture) => on(win, type, fn, capture) };
  const body = el('BODY', null); doc.activeElement = body; doc.body = body;
  const byId = {};
  const add = (tag, parent, id, extra) => (byId[id] = el(tag, parent, Object.assign({ id }, extra)));
  const area = add('DIV', body, 'canvas-area');
  const canvas = add('CANVAS', area, 'drawing-canvas');
  const rust = add('CANVAS', area, 'rust-canvas');
  const zoomPill = add('DIV', area, 'zoom-pill');
  const zoom = add('INPUT', zoomPill, 'zoom-scrub', { type: 'number', value: '100' });
  const panel = add('DIV', body, 'timeline');
  const frames = add('INPUT', panel, 'tl-total', { type: 'number', value: '120' });
  const slider = add('INPUT', panel, 'p-opacity-range', { type: 'range', value: '50' });
  const check = add('INPUT', panel, 'p-check', { type: 'checkbox' });
  const colour = add('INPUT', panel, 'p-colour', { type: 'color' });
  const select = add('SELECT', panel, 'p-mask-mode');
  const note = add('TEXTAREA', panel, 'note');
  const button = add('BUTTON', panel, 'btn');
  function pointerdown(target) {
    const event = { type: 'pointerdown', target, button: 0, defaultPrevented: false, stopped: false,
      preventDefault() { this.defaultPrevented = true; }, stopImmediatePropagation() { this.stopped = true; }, stopPropagation() { this.stopped = true; } };
    const chain = []; for (let n = target; n; n = n.parent) chain.unshift(n);
    for (const node of [win, doc, ...chain]) {
      for (const l of (listeners.get(node) || [])) { if (l.type === 'pointerdown' && l.capture && !event.stopped) l.fn(event); }
      if (event.stopped) break;
    }
    return event;
  }
  return { win, doc, body, area, canvas, rust, zoom, frames, slider, check, colour, select, note, button, pointerdown, log };
}

// The production undo / redo of tweens.js against a fake native owner (as in edit-menu-history.test.cjs).
function appHistory() {
  const native = [], legacy = [];
  const sb = { state: { undoStack: [{ type: 'layers' }], redoStack: [], undoLabels: [], redoLabels: [] }, showToast(m) { legacy.push(m); }, SM: { t: (k) => k } };
  sb.window = sb;
  sb.NemoNativeOpacityCutover = { blocksLegacy: () => true, isActive: () => true,
    historyFromUi(kind) { native.push(kind); return Promise.resolve({ status: 'applied-presented' }); } };
  sb.layersSnapshotNow = () => { legacy.push('snapshot'); return {}; };
  sb.restoreLayersSnapshot = () => legacy.push('restore');
  const tweens = read('src/js/tweens.js');
  vm.runInNewContext(`${extractFunction(tweens, 'undo')}\n${extractFunction(tweens, 'redo')}`, sb);
  return { native, legacy, SM: { undo: sb.undo, redo: sb.redo } };
}

// The page as installed: the release adapter, the menu adapter, the Frames change listener (timeline.js) on the real project-length
// adapter, and canvas tools that cancel their press the way shape-bridge.js (canvas-area capture) and rig-widget.js (document capture) do.
function page() {
  const d = dom(), history = appHistory(), menu = {}, edits = [], shapes = [];
  d.win.SM = history.SM;
  d.win.__TAURI__ = { event: { listen(name, fn) { menu[name] = fn; return Promise.resolve(() => {}); } } };
  const length = { state: { totalFrames: 120 }, document: { getElementById: () => null },
    NemoNativeProjectSettingsController: { edit(v) { edits.push(v); return Promise.resolve({ status: 'applied-presented' }); } } };
  d.frames.addEventListener('change', function () { ProjectLength.setTotalFrames(length, String(parseInt(this.value, 10))); });
  d.area.addEventListener('pointerdown', (e) => { shapes.push(d.doc.activeElement.id || d.doc.activeElement.tagName); e.stopImmediatePropagation(); e.preventDefault(); }, { capture: true });
  const released = Release.install(d.win), api = Menu.install(d.win);
  return { ...d, history, menu, edits, shapes, released, api };
}

test('the canvas tools cancel their press, which is why the browser left the focus in the field', () => {
  // shape-bridge.js (a rectangle on a native project) and select-bridge.js consume pointerdown on #canvas-area in capture.
  const shape = read('src/js/shape-bridge.js');
  assert.match(extractFunction(shape, 'onDown'), /e\.stopImmediatePropagation\(\);\s*e\.preventDefault\(\);/);
  assert.match(shape, /target\.addEventListener\('pointerdown', onDown, \{ capture: true \}\);/);
  assert.match(read('src/js/select-bridge.js'), /target\.addEventListener\('pointerdown', function \(e\) \{ if \(!nativePointerEvent\('down', e\)\) onDown\(e\); \}, \{ capture: true \}\);/);
});

test('Frames typed then a rectangle drawn: the press commits Frames once and Edit > Undo undoes the drawing, not the text', async () => {
  const p = page();
  p.frames.focus(); p.frames.value = '12';
  const press = p.pointerdown(p.rust);
  assert.equal(press.defaultPrevented, true, 'the canvas tool still cancels its press');
  assert.equal(p.doc.activeElement, p.body);
  assert.deepEqual(p.shapes, ['BODY'], 'the drawing tool starts with no field focused');
  await Promise.resolve();
  assert.deepEqual(p.edits, [{ kind: 'setTotalFrames', frames: 12 }], 'the typed value is committed exactly once');
  p.menu['menu-undo']();
  assert.deepEqual(p.history.native, ['undo']); assert.deepEqual(p.history.legacy, []);
  assert.equal(p.log.filter((x) => x[0] === 'execCommand').length, 0, 'no text undo');
  assert.equal(p.frames.value, '12');
  // Further presses and a later blur do not commit the same value again.
  p.pointerdown(p.canvas); p.frames.focus(); p.frames.blur(); p.pointerdown(p.canvas);
  await Promise.resolve();
  assert.deepEqual(p.edits, [{ kind: 'setTotalFrames', frames: 12 }]);
});

test('a field already committed with Enter is only blurred: no second change event', async () => {
  const p = page();
  p.frames.focus(); p.frames.value = '48'; p.frames.commit();
  await Promise.resolve(); assert.equal(p.edits.length, 1);
  p.pointerdown(p.canvas); await Promise.resolve();
  assert.equal(p.doc.activeElement, p.body); assert.equal(p.edits.length, 1);
});

test('the release runs before a document-capture tool that stops the press (rig widget, image mesh)', () => {
  const p = page(); let seen = null;
  p.doc.addEventListener('pointerdown', (e) => { seen = p.doc.activeElement; e.stopImmediatePropagation(); e.preventDefault(); }, { capture: true });
  p.note.focus(); p.pointerdown(p.canvas);
  assert.equal(seen, p.body); assert.equal(p.doc.activeElement, p.body);
});

test('a focused text field with no canvas press keeps its own text undo from the menu', () => {
  const p = page();
  for (const field of [p.frames, p.note]) {
    field.focus(); p.menu['menu-undo'](); p.menu['menu-redo']();
    assert.equal(p.doc.activeElement, field);
  }
  assert.deepEqual(p.log.filter((x) => x[0] === 'execCommand').map((x) => x[1]), ['undo', 'redo', 'undo', 'redo']);
  assert.deepEqual(p.history.native, []);
});

test('presses outside the canvas, on a control inside it, or inside the focused field are left to the browser', () => {
  const p = page();
  p.frames.focus(); p.pointerdown(p.button); assert.equal(p.doc.activeElement, p.frames, 'a panel press is the browser\'s');
  p.zoom.focus(); p.pointerdown(p.zoom); assert.equal(p.doc.activeElement, p.zoom, 'a press in the focused zoom field');
  p.frames.focus(); p.log.length = 0; p.pointerdown(p.zoom); assert.equal(p.log.some((x) => x[0] === 'blur' && x[1] === 'tl-total'), false, 'a control in the canvas area');
  assert.equal(Release.fieldToRelease(p.doc, null), null);
  assert.equal(Release.fieldToRelease(null, p.canvas), null);
  p.frames.focus(); assert.equal(Release.fieldToRelease(p.doc, p.area), p.frames, 'the empty canvas area itself');
  p.body.focus = undefined; p.doc.activeElement = p.body; assert.equal(Release.fieldToRelease(p.doc, p.canvas), null, 'nothing focused');
});

test('every kind of focused field is released by a canvas press, then the menu moves the app history', () => {
  for (const name of ['frames', 'slider', 'check', 'colour', 'select', 'note']) {
    const p = page(); p[name].focus();
    p.pointerdown(p.canvas);
    assert.equal(p.doc.activeElement, p.body, name);
    p.menu['menu-undo'](); assert.deepEqual(p.history.native, ['undo'], name);
  }
});

test('Edit > Undo with a focused slider, checkbox, colour well, select or button moves the app history', () => {
  for (const name of ['slider', 'check', 'colour', 'select', 'button']) {
    const p = page(); p.doc.activeElement = p[name];
    assert.equal(p.api.run('undo'), 'app', name); assert.equal(p.api.run('redo'), 'app', name);
    assert.deepEqual(p.history.native, ['undo', 'redo'], name);
    assert.equal(p.log.filter((x) => x[0] === 'execCommand').length, 0, name);
  }
});

test('textEntry: text, number, search and the other typed inputs, textarea and contenteditable only', () => {
  const input = (type) => ({ tagName: 'INPUT', type });
  for (const t of ['text', 'number', 'search', 'email', 'url', 'tel', 'password', 'TEXT', '', undefined]) assert.equal(Menu.textEntry(input(t)), true, String(t));
  for (const t of ['range', 'checkbox', 'radio', 'color', 'button', 'submit', 'file', 'date']) assert.equal(Menu.textEntry(input(t)), false, t);
  assert.equal(Menu.textEntry({ tagName: 'TEXTAREA' }), true);
  assert.equal(Menu.textEntry({ tagName: 'DIV', isContentEditable: true }), true);
  for (const e of [{ tagName: 'SELECT' }, { tagName: 'BUTTON' }, { tagName: 'BODY' }, null, undefined]) assert.equal(Menu.textEntry(e), false);
});

test('the release adapter is registered once in the page and the manifest, in window capture', () => {
  const html = read('src/index.html');
  assert.equal(html.split('js/adapters/canvas-focus-release.js').length, 2);
  assert.match(read('engineering/application/script-manifest.json'), /"js\/adapters\/canvas-focus-release\.js"/);
  assert.match(read('src/js/adapters/canvas-focus-release.js'), /root\.addEventListener\('pointerdown',onDown,true\)/);
});
