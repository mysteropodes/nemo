'use strict';
// Cyrill's Motion timeline mockup: the big current-time readout (native-motion-timecode.js).
const test = require('node:test');
const assert = require('node:assert/strict');
const TC = require('../src/js/adapters/native-motion-timecode.js');

test('timecode is H:MM:SS:FF from the frame index at a whole frame rate', () => {
  assert.equal(TC.format(0, 24), '0:00:00:00');
  assert.equal(TC.format(36, 24), '0:00:01:12');
  assert.equal(TC.format(24 * 3661 + 5, '24'), '1:01:01:05');
  assert.equal(TC.format(30, 23.976), '0:00:01:06', 'a fractional rate counts in whole frames per second');
  assert.equal(TC.format(10, 'x'), '0:00:00:10', 'no rate: 24');
});

test('typed text: a frame number as the frame field shows it, or a timecode read from the right', () => {
  assert.equal(TC.parse('1', 24), 0);
  assert.equal(TC.parse(' 37 ', 24), 36);
  assert.equal(TC.parse('1:12', 24), 36);
  assert.equal(TC.parse('0:00:01:12', 24), 36);
  assert.equal(TC.parse('1;00;00;00', 25), 90000);
  assert.equal(TC.parse('2.05', 30), 65);
  ['', 'abc', '1:', ':5', '1:2:3:4:5', '-3'].forEach((v) => assert.equal(TC.parse(v, 24), null, v));
});

// A small DOM: ids, children, listeners.
function el(tag) {
  const n = { tagName: tag, children: [], listeners: {}, style: {}, attrs: {}, value: '', parentNode: null, _text: '',
    get textContent() { return n._text + n.children.map((c) => c.textContent).join(''); }, set textContent(v) { n._text = String(v); n.children = []; },
    appendChild(c) { c.parentNode = n; n.children.push(c); return c; }, removeChild(c) { n.children.splice(n.children.indexOf(c), 1); c.parentNode = null; return c; },
    setAttribute(k, v) { n.attrs[k] = v; }, addEventListener(t, f) { (n.listeners[t] = n.listeners[t] || []).push(f); },
    dispatchEvent(e) { (n.events = n.events || []).push(e); (n.listeners[e.type] || []).slice().forEach((f) => f(e)); return true; },
    fire(t, extra) { const e = Object.assign({ type: t, target: n, stopPropagation() {}, preventDefault() {} }, extra); (n.listeners[t] || []).slice().forEach((f) => f(e)); return e; },
    focus() {}, select() {} };
  return n;
}
function setup(frame, mode) {
  const ids = {}, doc = { createElement: (t) => el(t), getElementById: (id) => ids[id] || null };
  ['layer-ctrls', 'tl-cf', 'tl-fps', 'playhead-flag'].forEach((id) => { ids[id] = el(id === 'layer-ctrls' ? 'div' : 'input'); });
  ids['tl-cf'].max = '120'; ids['tl-fps'].value = '24';
  const stored = { 'nemo-timecode-mode': mode };
  const root = { document: doc, state: { currentFrame: frame, appMode: 'motion' }, localStorage: { getItem: (k) => stored[k] || null, setItem: (k, v) => { stored[k] = v; } },
    Event: function (type, init) { return Object.assign({ type }, init); } };
  const api = TC.mount(root);
  return { root, ids, api, stored, box: ids['layer-ctrls'].children[0] };
}

test('the readout shows the playhead, toggles frames/timecode on Cmd/Ctrl+click and keeps the choice', () => {
  const t = setup(36);
  assert.equal(t.box.id, 'motion-timecode');
  assert.equal(t.box.children[0].textContent, '0:00:01:12'); assert.equal(t.box.children[1].textContent, '24 fps');
  t.box.fire('click', { metaKey: true });
  assert.equal(t.stored['nemo-timecode-mode'], 'frames');
  assert.equal(t.box.children[0].textContent, '37', 'the frame field number'); assert.equal(t.box.children[1].textContent, '0:00:01:12 · 24 fps');
  t.box.fire('click', { ctrlKey: true });
  assert.equal(t.box.children[0].textContent, '0:00:01:12');
  t.root.state.currentFrame = 48; t.api.paint();
  assert.equal(t.box.children[0].textContent, '0:00:02:00');
  t.ids['motion-timecode'] = t.box; assert.equal(TC.mount(t.root), null, 'mounted once');
});

test('a click turns it into a field; Enter moves the playhead only through the frame field, Escape changes nothing', () => {
  const t = setup(0);
  t.box.fire('click');
  let input = t.box.children[0].children[0];
  assert.equal(input.tagName, 'input'); assert.equal(input.value, '0:00:00:00');
  input.value = '0:00:01:12'; input.fire('keydown', { key: 'Enter' });
  assert.equal(t.ids['tl-cf'].value, '37');
  assert.deepEqual(t.ids['tl-cf'].events.map((e) => [e.type, e.bubbles]), [['change', true]]);
  t.box.fire('click'); input = t.box.children[0].children[0];
  input.value = '500'; input.fire('keydown', { key: 'Enter' });
  assert.equal(t.ids['tl-cf'].value, '120', 'clamped to the last frame');
  t.box.fire('click'); input = t.box.children[0].children[0];
  input.value = '5'; input.fire('keydown', { key: 'Escape' });
  assert.equal(t.ids['tl-cf'].events.length, 2);
  t.box.fire('click'); input = t.box.children[0].children[0];
  input.value = 'nonsense'; input.fire('blur');
  assert.equal(t.ids['tl-cf'].events.length, 2, 'unreadable text moves nothing');
  assert.equal(t.box.children[0].textContent, '0:00:00:00', 'back to the readout');
});

test('the label shows the real rate; nothing is painted outside Motion', () => {
  const t = setup(30); t.ids['tl-fps'].value = '23.976'; t.api.paint();
  assert.equal(t.box.children[0].textContent, '0:00:01:06'); assert.equal(t.box.children[1].textContent, '23.976 fps');
  t.root.state.appMode = 'animation'; t.root.state.currentFrame = 0; t.api.paint();
  assert.equal(t.box.children[0].textContent, '0:00:01:06', 'hidden outside Motion: left as it was');
  t.root.state.appMode = 'motion'; t.api.paint();
  assert.equal(t.box.children[0].textContent, '0:00:00:00');
});
