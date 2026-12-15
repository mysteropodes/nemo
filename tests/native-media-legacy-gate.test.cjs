'use strict';
// #2359: the audio import and the linked/embedded media controls are still legacy writers. On a native desktop document
// they must report "unavailable" and change nothing; on a document without native authority they are left alone.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const Gate = require('../src/js/adapters/native-media-legacy-gate.js');
const Native = require('../src/js/adapters/i18n-native.js');

function page(owned) {
  const toasts = [], legacy = [], captured = [];
  const doc = { nodeType: 9, addEventListener(type, fn, capture) { captured.push([type, capture]); this[type] = fn; }, removeEventListener() {} };
  const root = { document: doc, showToast: (m) => toasts.push(m), SM: { t: (s) => s },
    NemoNativeOpacityCutover: owned === undefined ? undefined : { blocksLegacy: () => owned } };
  Gate.attach(root, doc);
  function node(id, parent) { return { id, nodeType: 1, parentNode: parent || doc, value: 'x.mp3' }; }
  function fire(type, target) {
    let stopped = false, prevented = false;
    const event = { type, target, preventDefault() { prevented = true; }, stopImmediatePropagation() { stopped = true; } };
    doc[type](event);
    // The control's own (legacy) handler runs only when the capture listener let the event through.
    if (!stopped) legacy.push(type + ':' + target.id);
    return { stopped, prevented };
  }
  return { toasts, legacy, captured, node, fire };
}

test('on a native document each legacy media control is refused with a notice and its handler never runs', () => {
  const p = page(true);
  assert.deepEqual(p.captured, [['click', true], ['change', true]], 'both listeners are capture-phase');
  for (const id of ['btn-audio', 'sb-sound-input', 'btn-convert-media', 'btn-media-mode-embedded', 'btn-media-mode-linked']) {
    const r = p.fire('click', p.node(id));
    assert.equal(r.stopped, true, id); assert.equal(r.prevented, true, id);
  }
  const input = p.node('audio-file-input');
  assert.equal(p.fire('change', input).stopped, true);
  assert.equal(input.value, '', 'the chosen file is dropped');
  assert.deepEqual(p.legacy, [], 'no legacy handler ran');
  assert.deepEqual(p.toasts, [Gate.AUDIO, Gate.AUDIO, Gate.MEDIA, Gate.MEDIA, Gate.MEDIA, Gate.AUDIO]);
});

test('a click inside the button (its icon) is the button click, and unrelated controls are untouched', () => {
  const p = page(true), button = p.node('btn-audio'), icon = p.node('', button);
  assert.equal(p.fire('click', icon).stopped, true);
  assert.equal(p.fire('click', p.node('btn-import-video')).stopped, false);
  assert.equal(p.fire('change', p.node('video-input')).stopped, false);
  assert.deepEqual(p.legacy, ['click:btn-import-video', 'change:video-input']);
  assert.equal(p.toasts.length, 1);
});

test('without native authority (browser, no cutover, or the cutover not blocking) the legacy controls still run', () => {
  for (const owned of [undefined, false]) {
    const p = page(owned);
    assert.equal(p.fire('click', p.node('btn-audio')).stopped, false);
    assert.equal(p.fire('click', p.node('btn-convert-media')).stopped, false);
    assert.equal(p.fire('change', p.node('audio-file-input')).stopped, false);
    assert.deepEqual(p.toasts, []);
  }
  const throwing = { document: {}, NemoNativeOpacityCutover: { blocksLegacy() { throw new Error('x'); } } };
  assert.equal(Gate.owned(throwing), false, 'an unreadable owner is not authority');
});

test('the StoryBoard sound file input carries the id the gate refuses', () => {
  const sb = fs.readFileSync(path.join(__dirname, '..', 'src', 'js', 'storyboard.js'), 'utf8');
  assert.match(sb, /_soundInput\.id = 'sb-sound-input'/);
});

test('both sentences are translated in fr, ja and es, and the file is loaded by index.html', () => {
  for (const lang of ['fr', 'ja', 'es']) for (const s of [Gate.AUDIO, Gate.MEDIA]) {
    assert.ok(Native[lang][s] && Native[lang][s] !== s, lang + ': ' + s);
  }
  const html = fs.readFileSync(path.join(__dirname, '..', 'src', 'index.html'), 'utf8');
  assert.equal(html.split('js/adapters/native-media-legacy-gate.js').length, 2);
  // Loaded as a classic script it installs itself on the page document.
  const calls = [], doc = { addEventListener: (t, f, c) => calls.push([t, c]) };
  const sandbox = { document: doc, window: null }; sandbox.window = sandbox;
  vm.runInNewContext(fs.readFileSync(path.join(__dirname, '..', 'src', 'js', 'adapters', 'native-media-legacy-gate.js'), 'utf8'), sandbox);
  assert.deepEqual(calls, [['click', true], ['change', true]]);
  assert.equal(typeof sandbox.NemoNativeMediaLegacyGate.attach, 'function');
});
