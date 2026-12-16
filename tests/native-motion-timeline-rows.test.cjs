'use strict';
// Motion property rows in the timeline (Cyrill's mockup, step 2): twirl, previous/add/next key, name and value per open track.
const test = require('node:test');
const assert = require('node:assert/strict');
const Rows = require('../src/js/adapters/native-motion-timeline-rows.js');

// A small DOM: class, tag.class, #id and the child combinator are all the adapter queries.
function matches(n, sel) {
  const parts = sel.split('>').map((s) => s.trim());
  if (parts.length === 2) return matches(n, parts[1]) && !!n.parentNode && matches(n.parentNode, parts[0]);
  const m = /^([a-z]*)((?:\.[\w-]+)*)$/.exec(sel); if (!m) throw new Error('selector ' + sel);
  if (m[1] && n.tagName !== m[1]) return false;
  return m[2].split('.').filter(Boolean).every((c) => n.classList.contains(c));
}
function all(n, sel, out = []) { n.children.forEach((c) => { if (matches(c, sel)) out.push(c); all(c, sel, out); }); return out; }
function el(tag, cls) {
  const classes = new Set((cls || '').split(' ').filter(Boolean));
  const n = { tagName: tag, children: [], dataset: {}, style: { setProperty(k, v) { n.style[k] = v; } }, attrs: {}, listeners: {}, title: '', value: '', parentNode: null, isConnected: true, _text: '',
    get className() { return [...classes].join(' '); }, set className(v) { classes.clear(); v.split(' ').filter(Boolean).forEach((c) => classes.add(c)); },
    get textContent() { return n._text + n.children.map((c) => c.textContent).join(''); }, set textContent(v) { n._text = v; n.children = []; },
    classList: { add: (c) => classes.add(c), remove: (c) => classes.delete(c), contains: (c) => classes.has(c), toggle: (c, on) => (on ? classes.add(c) : classes.delete(c)) },
    appendChild(c) { c.parentNode = n; n.children.push(c); return c; }, removeChild(c) { n.children.splice(n.children.indexOf(c), 1); c.parentNode = null; return c; },
    querySelector(s) { return all(n, s)[0] || null; }, querySelectorAll(s) { return all(n, s); },
    closest(s) { for (let x = n; x; x = x.parentNode) if (x.classList && matches(x, s)) return x; return null; },
    getAttribute(k) { return k in n.attrs ? n.attrs[k] : null; }, setAttribute(k, v) { n.attrs[k] = v; },
    getBoundingClientRect() { return n.rect || { left: 0, top: 0, width: 0, height: 0, right: 0 }; },
    addEventListener(t, f) { (n.listeners[t] = n.listeners[t] || []).push(f); }, removeEventListener(t, f) { const l = n.listeners[t] || []; if (l.includes(f)) l.splice(l.indexOf(f), 1); },
    dispatchEvent(e) { n.events = (n.events || []).concat([e]); (n.listeners[e.type] || []).slice().forEach((f) => f(e)); return true; },
    focus() { n.focused = true; }, select() {}, click() { n.clicked = (n.clicked || 0) + 1; } };
  return n;
}
function ev(type, extra) { return Object.assign({ type, button: 0, clientX: 0, preventDefault() {}, stopPropagation() { this.stopped = true; } }, extra); }

const TARGET = { contextId: 'scene', layerUid: 'L4', strokeId: null };
function setup() {
  const body = el('div'), list = el('div'), docListeners = {};
  body.id = 'motion-props-body';
  const doc = { createElement: (t) => el(t), getElementById: (id) => (id === 'motion-props-body' ? body : id === 'layer-list' ? list : null),
    addEventListener(t, f) { (docListeners[t] = docListeners[t] || []).push(f); }, removeEventListener(t, f) { const l = docListeners[t] || []; if (l.includes(f)) l.splice(l.indexOf(f), 1); },
    fire(t, e) { (docListeners[t] || []).slice().forEach((f) => f(e)); } };
  // The Motion panel row the adapter mirrors (native-motion-property-panel.js).
  function panelRow(property, name, values, on) {
    const r = el('div', 'lrow motion-prop-row'); r.dataset.property = property; r.dataset.targetKey = Rows.targetKey(TARGET);
    const sw = el('span', 'lico motion-stopwatch' + (on ? ' on' : '')); sw.title = 'Stopwatch';
    const path = el('path'); path.setAttribute('fill', on ? 'currentColor' : 'none'); sw.appendChild(path); r.appendChild(sw);
    const label = el('span', 'motion-prop-name'); label.textContent = name; r.appendChild(label);
    values.forEach((v) => { const i = el('input', 'motion-val'); i.value = String(v); r.appendChild(i); });
    body.appendChild(r); return r;
  }
  const pos = panelRow('position', 'Position', [300, 0], true), rot = panelRow('rotation', 'Rotation', [0], false);
  // The layer row with its name button holding the name and one line per open track (setKeyTimelineRows).
  const row = el('div', 'native-object-layer sel'); row.dataset.layerUid = 'L4'; row.rect = { left: 0, width: 380, right: 380 };
  const tw = el('div', 'lico ltwirl'); row.appendChild(tw);
  const pick = el('button', 'lnm'); pick.rect = { left: 120 }; row.appendChild(pick);
  pick.appendChild(el('span')); const l1 = el('span'), l2 = el('span'); l1.rect = { left: 120 }; l2.rect = { left: 120 }; pick.appendChild(l1); pick.appendChild(l2);
  const col = el('div', 'motion-col-3d'); col.rect = { left: 250, width: 20 }; row.appendChild(col);
  list.appendChild(row);
  const gone = [];
  const root = { document: doc, state: { appMode: 'motion', currentFrame: 10 }, goToFrame: (f) => gone.push(f), Event: function (type, init) { return Object.assign({ type }, init); },
    MouseEvent: function (type, init) { return Object.assign({ type }, init); }, requestAnimationFrame: (f) => setTimeout(f, 0),
    NemoNativeLayerRangeDesktop: { refreshKeys() { root.refreshed = (root.refreshed || 0) + 1; } } };
  const tracks = [{ target: TARGET, property: 'position', items: [{ frame: 0 }, { frame: 20 }] }, { target: TARGET, property: 'rotation', items: [{ frame: 20 }] }];
  return { root, doc, row, tw, pick, l1, l2, pos, rot, tracks, gone, panelRow };
}

test('each open track line gets the panel name, value and key controls; the twirl is open', () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.ok(t.tw.classList.contains('open'));
  assert.equal(t.tw.title, 'Hide properties');
  const box = t.l1.querySelector('.tl-prop');
  assert.ok(box, 'the first line is dressed');
  assert.equal(box.querySelector('.tl-name').textContent, 'Position');
  assert.deepEqual(box.querySelectorAll('.tl-value').map((v) => v.textContent), ['300', '0']);
  const key = box.querySelector('.tl-key');
  assert.ok(key.classList.contains('here') && key.classList.contains('on'), 'a key at the playhead of an animated property');
  assert.equal(t.l2.querySelector('.tl-name').textContent, 'Rotation');
  assert.ok(!t.l2.querySelector('.tl-key').classList.contains('on'));
  // Placed from the row: values start at the 3D column.
  assert.equal(box.style['--tl-value-x'], '250px');
});

test('previous/next move the playhead to the neighbouring key and are disabled past the ends', () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  const box = t.l1.querySelector('.tl-prop'), prev = box.querySelector('.tl-prev'), next = box.querySelector('.tl-next');
  prev.dispatchEvent(ev('click')); next.dispatchEvent(ev('click'));
  assert.deepEqual(t.gone, [0, 20]);
  const rot = t.l2.querySelector('.tl-prop');
  assert.ok(rot.querySelector('.tl-prev').classList.contains('disabled'), 'no key before frame 10');
  assert.ok(!rot.querySelector('.tl-next').classList.contains('disabled'), 'a key at 20 lies after frame 10');
  t.root.state.currentFrame = 20; Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.ok(t.l2.querySelector('.tl-next').classList.contains('disabled'));
  assert.ok(t.l2.querySelector('.tl-prev').classList.contains('disabled'));
});

test('the key button goes through the panel stopwatch at once (keyboard path), never writing itself', () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  const sw = t.rot.querySelector('.motion-stopwatch'), seen = [];
  sw.addEventListener('click', (e) => seen.push(e));
  const e = ev('click'); t.l2.querySelector('.tl-key').dispatchEvent(e);
  assert.equal(seen.length, 1); assert.equal(seen[0].detail, 0); assert.ok(!seen[0].altKey);
  assert.ok(e.stopped, 'the layer row never sees the press');
});

test('a value drag commits once on release through the panel field; a click without moving focuses it', () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  const input = t.pos.querySelectorAll('input.motion-val')[0], v = t.l1.querySelectorAll('.tl-value')[0];
  v.dispatchEvent(ev('mousedown', { clientX: 100 }));
  t.doc.fire('mousemove', ev('mousemove', { clientX: 105 }));
  t.doc.fire('mousemove', ev('mousemove', { clientX: 112, altKey: true }));
  assert.equal(v.textContent, '420', 'Alt steps by 10');
  assert.equal(input.value, '300', 'nothing is written while dragging');
  t.doc.fire('mouseup', ev('mouseup'));
  assert.equal(input.value, '420');
  assert.deepEqual((input.events || []).map((e) => e.type), ['change']);
  t.doc.fire('mousemove', ev('mousemove', { clientX: 200 }));
  assert.equal(input.events.length, 1, 'the drag listeners are gone after release');
  const v2 = t.l1.querySelectorAll('.tl-value')[1], y = t.pos.querySelectorAll('input.motion-val')[1];
  v2.dispatchEvent(ev('mousedown', { clientX: 50 })); t.doc.fire('mouseup', ev('mouseup'));
  assert.ok(y.focused); assert.equal(y.events, undefined);
});

test('closing the twirl hides that layer\'s tracks from the timeline only', () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  const e = ev('click', { target: t.tw }); t.doc.fire('click', e);
  assert.ok(e.stopped);
  assert.ok(Rows.collapsed(t.root, 'L4'));
  assert.equal(t.root.refreshed, 1);
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.ok(!t.tw.classList.contains('open'));
  assert.equal(t.tw.title, 'Show properties');
});

test('opening the twirl opens the key track of every panel row with the panel\'s own Alt-click', async () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: [] }, true);
  const alts = [];
  [t.pos, t.rot].forEach((r) => r.querySelector('.motion-stopwatch').addEventListener('click', (e) => alts.push([r.dataset.property, e.altKey])));
  t.doc.fire('click', ev('click', { target: t.tw }));
  await new Promise((r) => setTimeout(r, 30));
  assert.deepEqual(alts, [['position', true], ['rotation', true]]);
  assert.ok(!Rows.collapsed(t.root, 'L4'));
});

test('the twirl leaves the Order drawer closed: its read-only key editor would refuse every key selection', async () => {
  const t = setup(), order = t.panelRow('order', 'Order', [1], false);
  Rows.decorate(t.root, { tracks: [] }, true);
  const alts = [];
  [t.pos, t.rot, order].forEach((r) => r.querySelector('.motion-stopwatch').addEventListener('click', () => alts.push(r.dataset.property)));
  t.doc.fire('click', ev('click', { target: t.tw }));
  await new Promise((r) => setTimeout(r, 30));
  assert.deepEqual(alts, ['position', 'rotation']);
});

test('outside Motion the twirl does nothing', () => {
  const t = setup(); t.root.state.appMode = 'animation';
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  t.doc.fire('click', ev('click', { target: t.tw }));
  assert.ok(!Rows.collapsed(t.root, 'L4'));
});

test('a layer opened with its twirl keeps every property open: tracks a write closed are opened again, whatever the selection', async () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: [] }, true);
  t.doc.fire('click', ev('click', { target: t.tw }));
  await new Promise((r) => setTimeout(r, 30));
  assert.deepEqual(Rows.openLayers(t.root), ['L4']);
  const alts = [];
  t.pos.querySelector('.motion-stopwatch').addEventListener('click', (e) => alts.push(e.altKey));
  t.row.classList.remove('sel');
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  Rows.decorate(t.root, { tracks: [t.tracks[0]] }, true);
  await new Promise((r) => setTimeout(r, 30));
  assert.deepEqual(alts, [], 'not while the refreshes may still be settling');
  await new Promise((r) => setTimeout(r, 330));
  assert.deepEqual(alts, [true], 'opened again, though the layer is not selected');
  t.doc.fire('click', ev('click', { target: t.tw }));
  assert.deepEqual(Rows.openLayers(t.root), [], 'the twirl closes it');
});

test('a key refresh (reset, then the same tracks) never reopens anything, in or out of Motion', async () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: [] }, true);
  t.doc.fire('click', ev('click', { target: t.tw }));
  await new Promise((r) => setTimeout(r, 30));
  const alts = [];
  [t.pos, t.rot].forEach((r) => r.querySelector('.motion-stopwatch').addEventListener('click', (e) => alts.push(e.altKey)));
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  Rows.decorate(t.root, null, true); Rows.decorate(t.root, { tracks: t.tracks }, true);
  t.root.state.appMode = 'animation'; Rows.decorate(t.root, null, true); Rows.decorate(t.root, { tracks: [] }, true);
  await new Promise((r) => setTimeout(r, 30));
  assert.deepEqual(alts, []);
});

test('an unchanged refresh leaves the built rows alone; a new value rebuilds', () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  const box = t.l1.querySelector('.tl-prop');
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.equal(t.l1.querySelector('.tl-prop'), box, 'same node, nothing measured again');
  t.pos.querySelectorAll('input.motion-val')[0].value = '310';
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.notEqual(t.l1.querySelector('.tl-prop'), box);
  assert.equal(t.l1.querySelector('.tl-value').textContent, '310');
});

test('a drag is not rebuilt under the pointer, and a busy panel field refuses the commit', () => {
  const t = setup(); const toasts = []; t.root.showToast = (m) => toasts.push(m);
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  const v = t.l1.querySelectorAll('.tl-value')[0], box = t.l1.querySelector('.tl-prop'), input = t.pos.querySelectorAll('input.motion-val')[0];
  v.dispatchEvent(ev('mousedown', { clientX: 0 })); t.doc.fire('mousemove', ev('mousemove', { clientX: 10 }));
  input.value = '301'; Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.equal(t.l1.querySelector('.tl-prop'), box, 'the dragged row stays');
  input.disabled = true; t.doc.fire('mouseup', ev('mouseup'));
  assert.equal(input.value, '301'); assert.equal(input.events, undefined); assert.equal(toasts.length, 1);
  assert.equal(v.textContent, '300', 'the readout goes back to the value the drag started from');
});

test('a drawer opened from the panel for a layer closed with its twirl shows it again', async () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: [t.tracks[0]] }, true);
  t.doc.fire('click', ev('click', { target: t.tw }));
  assert.ok(Rows.collapsed(t.root, 'L4'));
  Rows.decorate(t.root, { tracks: [t.tracks[0]] }, true);
  assert.ok(Rows.collapsed(t.root, 'L4'), 'the same tracks stay hidden');
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.ok(Rows.collapsed(t.root, 'L4'), 'a drawer back after a panel refresh, with no gesture, does not reopen it (Mac run 6)');
  const sw = t.rot.querySelector('.motion-stopwatch'), drop = () => Rows.decorate(t.root, { tracks: [t.tracks[0]] }, true), grow = () => Rows.decorate(t.root, { tracks: t.tracks }, true);
  drop(); t.doc.fire('click', ev('click', { target: sw, isTrusted: true })); grow();
  assert.ok(Rows.collapsed(t.root, 'L4'), 'a plain stopwatch click opens no drawer');
  drop(); t.doc.fire('click', ev('click', { target: sw, altKey: true, isTrusted: false })); grow();
  assert.ok(Rows.collapsed(t.root, 'L4'), 'a synthetic Alt-click (the twirl) does not count');
  const other = t.panelRow('position', 'Position', [0, 0], false); other.dataset.targetKey = Rows.targetKey({ contextId: 'scene', layerUid: 'L9', strokeId: null });
  drop(); t.doc.fire('click', ev('click', { target: other.querySelector('.motion-stopwatch'), altKey: true, isTrusted: true })); grow();
  assert.ok(Rows.collapsed(t.root, 'L4'), 'a gesture on another layer does not count');
  const now = Date.now; try {
    drop(); t.doc.fire('click', ev('click', { target: sw, altKey: true, isTrusted: true })); Date.now = () => now() + 4000; grow();
    assert.ok(Rows.collapsed(t.root, 'L4'), 'an old gesture does not count');
  } finally { Date.now = now; }
  drop(); t.doc.fire('keydown', ev('keydown', { target: sw, key: 'Enter', altKey: true, isTrusted: true })); grow();
  assert.ok(!Rows.collapsed(t.root, 'L4'), 'Alt+Enter on the stopwatch opens the drawer and shows the layer');
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(t.root.refreshed, 2, 'the grid draws the rows again');
});

test('a reset that no redraw follows (no track left open at all) counts as every track closed', async () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: [] }, true);
  t.doc.fire('click', ev('click', { target: t.tw }));
  await new Promise((r) => setTimeout(r, 30));
  const alts = [];
  t.pos.querySelector('.motion-stopwatch').addEventListener('click', (e) => alts.push(e.altKey));
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  Rows.decorate(t.root, null, true);
  await new Promise((r) => setTimeout(r, 360));
  assert.deepEqual(alts, [true]);
});

// Review of #2982: one heal per drop, and only for layers the table still holds.
test('a track the panel keeps hidden is asked for once, not again and again; a layer gone from the list is forgotten', async () => {
  const t = setup();
  Rows.decorate(t.root, { tracks: [] }, true);
  t.doc.fire('click', ev('click', { target: t.tw }));
  await new Promise((r) => setTimeout(r, 30));
  let ups = 0; t.root.updateUI = () => { ups++; };
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  for (let i = 0; i < 4; i++) { Rows.decorate(t.root, { tracks: [t.tracks[0]] }, true); await new Promise((r) => setTimeout(r, 340)); }
  assert.equal(ups, 1, 'one attempt, then the lower count is the new mark');
  t.row.dataset.layerUid = 'other';
  Rows.decorate(t.root, { tracks: [] }, true);
  assert.deepEqual(Rows.openLayers(t.root), ['L4'], 'a layer only hidden from the list (closed folder) stays open');
  assert.deepEqual(Rows.openLayers(t.root, ['L1', 'L2']), [], 'a layer gone from the table is forgotten');
});

// Cyrill's mockup: native Motion rows are 24 px. The CSS literals must agree with the adapters' inline heights (CLAUDE.md section 11).
test('the stylesheet draws native Motion rows, property lines and grid separators at 24 px', () => {
  const css = require('node:fs').readFileSync(require('node:path').join(__dirname, '../src/css/style.css'), 'utf8');
  assert.match(css, /body\.mode-motion #layer-list \.native-object-layer\.lrow\{height:24px;\}/);
  assert.match(css, /button\.lnm>span>\.tl-prop\{position:absolute;top:0;display:flex;align-items:center;height:24px;/);
  assert.match(css, /\.native-layer-range-row\{background-image:repeating-linear-gradient\(to bottom,transparent 0 23px,rgba\(255,255,255,\.045\) 23px 24px\),linear-gradient\(to bottom,#222128 0 24px,#141317 24px\)/);
});

// Cyrill's mockup: an open layer shows its links line (Parent, Matte, Path chips) and the Transform line above its property rows.
test('an open layer gets the links and Transform lines first, then its property rows; the chips read the layer links', () => {
  const t = setup();
  assert.deepEqual(Rows.headLines(t.root), ['Links', 'Transform']);
  const l3 = t.doc.createElement('span'); l3.rect = { left: 120 }; t.pick.appendChild(l3);
  t.root.NemoNativeLayerParent = { desktop: () => ({ indexOf: (u) => (u === 'L4' ? 0 : u === 'P1' ? 1 : -1), nameOf: (i) => (i === 1 ? 'Boss' : 'Me'), parentUidOf: () => 'P1',
    followPathUidOf: () => null, rowKind: () => 'vector', count: () => 2 }) };
  t.root.NemoNativeObjectLayerCompositing = { desktop: () => ({ matteOf: () => 'none', sourceOf: () => null }) };
  Rows.decorate(t.root, { tracks: [t.tracks[0]] }, true);
  const chips = t.l1.querySelectorAll('.tl-chip');
  assert.deepEqual(chips.map((c) => [c.textContent, c.classList.contains('on')]), [['Boss', true], ['Matte', false], ['Path', false]]);
  assert.equal(t.l2.querySelector('.tl-name').textContent, 'Transform');
  assert.equal(l3.dataset.tlTrack, Rows.targetKey(TARGET) + '|position', 'the property rows come after the two head lines');
  t.root.state.appMode = 'animation';
  assert.deepEqual(Rows.headLines(t.root), [], 'outside Motion there are no extra lines');
});

// Cyrill's mockup: a property with an enabled expression gets an expression line after it, on both panels.
test('an enabled expression adds its line after the property: label, grid text read once, a click opens the panel editor', async () => {
  const t = setup();
  const fx = el('span', 'lico motion-expr-btn on'); t.rot.appendChild(fx);
  let reads = 0, rev = 7, src = 'time *\n 45'; t.rot._nemoExprSource = { revision: () => rev, read: () => { reads++; return Promise.resolve({ enabled: true, code: src }); } };
  const label = (tr) => tr.property;
  const lay = Rows.lanes(t.root, t.tracks, label);
  assert.deepEqual(lay.labels, ['Links', 'Transform', 'position', 'rotation', 'Expression: rotation']);
  assert.equal(lay.lane(t.tracks[0]), 2); assert.equal(lay.lane(t.tracks[1]), 3);
  // Lines as the grid lays them out: name, two head lines, the two tracks, the expression line.
  const lines = [el('span'), el('span'), el('span'), el('span'), el('span')]; lines.forEach((l) => { l.rect = { left: 120 }; });
  t.pick.children.splice(1); lines.forEach((l) => t.pick.appendChild(l));
  const grid = el('div'), frow = el('div', 'native-layer-range-row'); frow.dataset.layerUid = 'L4'; grid.appendChild(frow);
  const get = t.doc.getElementById; t.doc.getElementById = (id) => (id === 'frame-grid' ? grid : get(id));
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  const box = lines[4].querySelector('.tl-expr');
  assert.ok(box, 'the expression line is dressed');
  assert.equal(box.querySelector('.tl-name').textContent, '= Expression: Rotation');
  assert.ok(lines[3].querySelector('.tl-prop') && !lines[3].querySelector('.tl-expr'), 'the property line stays a property line');
  await new Promise((r) => setTimeout(r, 0));
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  const code = frow.querySelectorAll('.tl-expr-code');
  assert.equal(code.length, 1); assert.equal(code[0].textContent, 'time * 45'); assert.equal(code[0].style.top, '120px');
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.equal(reads, 1, 'the source is read once per revision');
  code[0].listeners.click[0](ev('click'));
  assert.equal((fx.events || []).filter((e) => e.type === 'click').length, 1, 'the panel f(x) button is clicked');
  const down = ev('pointerdown'); let prevented = false; down.preventDefault = () => { prevented = true; }; code[0].listeners.pointerdown[0](down);
  assert.ok(prevented, 'its press starts no grid marquee');
  // The panel rebuilds its rows on every frame change: the same revision is not read again and asks no repaint.
  const refreshed = t.root.refreshed || 0;
  t.rot._nemoExprSource = { revision: () => rev, read: t.rot._nemoExprSource.read };
  Rows.decorate(t.root, { tracks: t.tracks }, true); await new Promise((r) => setTimeout(r, 0));
  assert.equal(reads, 1); assert.equal(t.root.refreshed || 0, refreshed);
  // An edit (new revision) reads again; the same text asks no repaint, a new one does.
  rev = 8; Rows.decorate(t.root, { tracks: t.tracks }, true); await new Promise((r) => setTimeout(r, 0));
  assert.equal(reads, 2); assert.equal(t.root.refreshed || 0, refreshed);
  rev = 9; src = 'wiggle(2, 5)'; Rows.decorate(t.root, { tracks: t.tracks }, true); await new Promise((r) => setTimeout(r, 0));
  assert.equal(reads, 3); assert.equal(t.root.refreshed, refreshed + 1);
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.equal(frow.querySelectorAll('.tl-expr-code')[0].textContent, 'wiggle(2, 5)');
  // A refused read is tried again at the next decorate.
  rev = 10; let fail = true; const ok = t.rot._nemoExprSource.read;
  t.rot._nemoExprSource = { revision: () => rev, read: () => { reads++; return fail ? Promise.reject(new Error('busy')) : ok(); } };
  Rows.decorate(t.root, { tracks: t.tracks }, true); await new Promise((r) => setTimeout(r, 0));
  fail = false; Rows.decorate(t.root, { tracks: t.tracks }, true); await new Promise((r) => setTimeout(r, 0));
  assert.equal(reads, 6, 'refused then read again');
  // Switched off before the grid lays the lines out again: the old expression line is left alone, then swept on reset.
  delete t.rot._nemoExprSource; fx.classList.remove('on');
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.ok(lines[4].querySelector('.tl-expr'), 'rotation is not dressed onto the old expression line');
  assert.ok(lines[3].querySelector('.tl-prop'));
  Rows.decorate(t.root, null, true);
  lines.forEach((l) => { l.isConnected = false; });
  Rows.decorate(t.root, null, true);
  assert.equal(frow.querySelectorAll('.tl-expr-code').length, 0, 'swept once its line is gone');
});

test('an expression switched on or off since the layout asks the grid for a new one, and its grid text goes away', async () => {
  const t = setup();
  const fx = el('span', 'lico motion-expr-btn on'); t.rot.appendChild(fx); t.rot._nemoExprSource = { revision: () => 1, read: () => Promise.resolve({ enabled: true, code: 'wiggle(2, 5)' }) };
  Rows.decorate(t.root, { tracks: t.tracks }, true); // two lines laid out, three wanted
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(t.root.refreshed, 1, 'one new layout asked');
  Rows.decorate(t.root, { tracks: t.tracks }, true);
  assert.equal(t.root.refreshed, 1, 'not asked again for the same change');
  assert.ok(t.l1.querySelector('.tl-prop') && t.l2.querySelector('.tl-prop'), 'the property lines are still dressed meanwhile');
  delete t.rot._nemoExprSource; fx.classList.remove('on');
  const lay = Rows.lanes(t.root, t.tracks, (tr) => tr.property);
  assert.deepEqual(lay.labels, ['Links', 'Transform', 'position', 'rotation']);
  t.root.state.appMode = 'animation';
  assert.deepEqual(Rows.lanes(t.root, t.tracks, (tr) => tr.property).labels, ['position', 'rotation'], 'nothing added outside Motion');
});
