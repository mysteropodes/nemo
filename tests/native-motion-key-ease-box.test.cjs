'use strict';
// Native ease-influence boxes beside selected Motion keys (baseline motion.js buildKeyEaseBox).
const test = require('node:test');
const assert = require('node:assert/strict');
const E = require('../src/js/adapters/native-motion-key-ease-box.js');

function el(tag) {
  const n = { tagName: tag, children: [], dataset: {}, style: {}, attrs: {}, listeners: {}, className: '', textContent: '', value: '', parentNode: null,
    appendChild(c) { c.parentNode = n; n.children.push(c); return c; },
    removeChild(c) { n.children.splice(n.children.indexOf(c), 1); c.parentNode = null; },
    after(c) { const p = n.parentNode; const i = p.children.indexOf(n); p.children.splice(i + 1, 0, c); c.parentNode = p; },
    setAttribute(k, v) { n.attrs[k] = v; },
    addEventListener(t, f) { (n.listeners[t] = n.listeners[t] || []).push(f); },
    fire(t, e) { (n.listeners[t] || []).forEach((f) => f(Object.assign({ stopPropagation() {} }, e))); },
    classes: new Set(),
    contains(c) { for (let x = c; x; x = x.parentNode) if (x === n) return true; return false; } };
  n.classList = { add(c) { n.classes.add(c); }, remove(c) { n.classes.delete(c); }, contains(c) { return n.classes.has(c); } };
  return n;
}
const doc = { createElement: el, activeElement: null, listeners: {}, addEventListener(t, f) { (doc.listeners[t] = doc.listeners[t] || []).push(f); },
  removeEventListener(t, f) { const l = doc.listeners[t] || []; if (l.includes(f)) l.splice(l.indexOf(f), 1); } };
// Baseline curve for a 33 % ease on both sides: x = 0.02 + 0.33 * 0.46.
const x = 0.02 + 0.33 * 0.46;
const EASE = [{ x: 0, y: 0 }, { x, y: 0 }, { x: 1 - x, y: 1 }, { x: 1, y: 1 }];
function setup(selected, fc) {
  const track = { target: { layerUid: 'L' }, property: 'position', items: [
    { frame: 0, selected: selected.includes(0), curvePoints: EASE },
    { frame: 20, selected: selected.includes(20), curvePoints: EASE },
    { frame: 40, selected: selected.includes(40) }] };
  const row = el('div'), nodes = track.items.map((k) => { const n = el('button'); n.dataset.keyTrack = 'T'; n.dataset.frame = String(k.frame); n.dataset.selected = String(k.selected); n.style.left = (k.frame * fc) + 'px'; n.style.top = '6px'; row.appendChild(n); return n; });
  const edits = [];
  return { row, nodes, edits, ctx: { doc, nodes, tracks: [track], identity: () => 'T', fc, edit: (a) => edits.push(a) } };
}

test('percent read-back matches the baseline easeOutPercent/easeInPercent', () => {
  assert.equal(E.outPercent({ curvePoints: EASE }), 33);
  assert.equal(E.inPercent({ curvePoints: EASE }), 33);
  assert.equal(E.outPercent({}), null, 'a key without a curve has no box, as in the baseline');
  assert.equal(E.inPercent(null), null);
});

test('a selected middle key gets an in box then an out box right after its button', () => {
  const s = setup([20], 30), boxes = E.draw(s.ctx, []);
  assert.equal(boxes.length, 2);
  assert.deepEqual(s.row.children.map((c) => c.className || c.dataset.frame), ['0', '20', 'motion-key-ease-box in', 'motion-key-ease-box out', '40']);
  const input = (b) => b.children.find((c) => c.tagName === 'input');
  assert.equal(input(boxes[0]).value, '33'); assert.equal(input(boxes[1]).value, '33');
  assert.equal(input(boxes[0]).dataset.nativeScrub, 'commit', 'one native history entry per scrub');
});

test('first and last keys only get the side that has a neighbour; unselected keys get none', () => {
  assert.equal(E.draw(setup([0], 30).ctx, []).map((b) => b.className).join(), 'motion-key-ease-box out');
  assert.equal(E.draw(setup([], 30).ctx, []).length, 0);
  // The last key carries no curve of its own: only its in box (from key 20's curve).
  assert.equal(E.draw(setup([40], 30).ctx, []).map((b) => b.className).join(), 'motion-key-ease-box in');
});

test('a side is hidden when the neighbouring key is closer than 46px (baseline minGapPx)', () => {
  assert.equal(E.draw(setup([20], 2).ctx, []).length, 0);
});

test('a committed value sends ONE influence action for that side, clamped to 0..100; unchanged or invalid sends nothing', () => {
  const s = setup([20], 30), [inBox, outBox] = E.draw(s.ctx, []);
  const input = (b) => b.children.find((c) => c.tagName === 'input');
  input(outBox).value = '150'; input(outBox).fire('change');
  input(inBox).value = '33'; input(inBox).fire('change');
  input(inBox).value = 'abc'; input(inBox).fire('change');
  assert.deepEqual(s.edits, [{ kind: 'influence', side: 'out', percent: 100 }]);
  assert.equal(input(inBox).value, '33', 'an invalid entry restores the shown value');
});

test('redrawing removes the previous boxes', () => {
  const s = setup([20], 30), first = E.draw(s.ctx, []);
  s.nodes[1].dataset.selected = 'false';
  assert.equal(E.draw(s.ctx, first).length, 0);
  assert.equal(s.row.children.length, 3);
});

test('only one selected key owns the boxes (baseline isPrimarySelectedKey: the last selected one)', () => {
  const boxes = E.draw(setup([0, 20], 30).ctx, []);
  assert.deepEqual(boxes.map((b) => b.className), ['motion-key-ease-box in', 'motion-key-ease-box out']);
});

test('a hold key still gets its boxes, as in the baseline (editing clears the hold)', () => {
  const s = setup([20], 30); s.ctx.tracks[0].items[1].hold = true;
  assert.equal(E.draw(s.ctx, []).length, 2);
});

test('an unchanged refresh keeps the same box nodes', () => {
  const s = setup([20], 30), first = E.draw(s.ctx, []);
  assert.equal(E.draw(s.ctx, first), first);
});

test('a box being typed in or scrubbed is never replaced by a refresh', () => {
  const s = setup([20], 30), first = E.draw(s.ctx, []);
  const input = first[1].children.find((c) => c.tagName === 'input');
  doc.activeElement = input;
  s.ctx.tracks[0].items[1].curvePoints = [{ x: 0, y: 0 }, { x: 0.3, y: 0 }, { x: 0.7, y: 1 }, { x: 1, y: 1 }];
  try { assert.equal(E.draw(s.ctx, first), first); } finally { doc.activeElement = null; }
  input.fire('pointerdown');
  assert.equal(E.draw(s.ctx, first), first, 'kept while dragging');
  doc.listeners.pointercancel[0]();
  assert.equal((doc.listeners.pointerup || []).length, 0, 'release listeners removed');
  assert.notEqual(E.draw(s.ctx, first), first, 'redrawn with the new value once released');
});

test('a press on the box outside an unfocused input is cancelled, so the grid marquee never starts', () => {
  const s = setup([20], 30), [inBox] = E.draw(s.ctx, []);
  const input = inBox.children.find((c) => c.tagName === 'input'), marker = inBox.children.find((c) => c.tagName === 'span');
  let cancelled = 0; const press = (target) => inBox.fire('pointerdown', { target, preventDefault() { cancelled++; } });
  press(marker); assert.equal(cancelled, 1);
  press(input); assert.equal(cancelled, 1, 'ui.js starts the scrub from an unfocused input itself');
  doc.activeElement = input; try { press(input); } finally { doc.activeElement = null; }
  assert.equal(cancelled, 2);
});
