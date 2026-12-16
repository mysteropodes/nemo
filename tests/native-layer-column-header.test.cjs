'use strict';
// Motion column header and layer number (Cyrill's mockup, 2026-12-16): the presenter adds one inert header row under the
// #layer-hdr buttons and stamps each row with its layer number (style.css draws both in Motion only).
const test = require('node:test');
const assert = require('node:assert/strict');
const P = require('../src/js/adapters/native-layer-list-presenter.js');

function el(tag) {
  const n = { tagName: tag, children: [], dataset: {}, style: {}, attrs: {}, className: '', textContent: '', innerHTML: '', parentNode: null,
    appendChild(c) { c.parentNode = n; n.children.push(c); return c; },
    replaceChildren(...cs) { n.children = []; cs.forEach((c) => n.appendChild(c)); },
    setAttribute(k, v) { n.attrs[k] = String(v); }, addEventListener() {},
    querySelector(sel) { const cls = sel.replace(/^\./, ''); const walk = (x) => { for (const c of x.children) { if (String(c.className).split(' ').includes(cls)) return c; const f = walk(c); if (f) return f; } return null; }; return walk(n); } };
  return n;
}
function setup() {
  const hdr = el('div'), doc = { createElement: el, getElementById: (id) => (id === 'layer-hdr' ? hdr : null) };
  const layers = [{ layerUid: 'a', name: 'Caméra', color: '#5FA875' }, { layerUid: 'b', name: 'Titre' }];
  const three = (layer) => { const c = el('div'); c.className = 'lico motion-col-3d'; c.innerHTML = '<svg data-3d></svg>'; return c; };
  const context = { document: doc, info: { layers }, selection: [], onPick() {}, onVisibility() {}, onPolicy() {}, policyOwner: true, threeDCell: three };
  const seam = { mounted: false, isMounted() { return this.mounted; }, register(r, k, api) { this.api = api; this.mounted = true; }, present(r, k, ctx) { return this.api.render(null, ctx); } };
  return { hdr, context, seam };
}

test('rows carry their 1-based layer number', () => {
  const s = setup(), rows = P.mountRows({}, s.seam, s.context);
  assert.deepEqual(rows.map((r) => r.dataset.layerNumber), ['1', '2']);
});

test('one inert column header is added under #layer-hdr, in the Motion column order, and reused on the next mount', () => {
  const s = setup();
  P.mountRows({}, s.seam, s.context); P.mountRows({}, s.seam, s.context);
  const headers = s.hdr.children.filter((c) => c.className === 'native-layer-colhdr');
  assert.equal(headers.length, 1);
  assert.equal(headers[0].attrs['aria-hidden'], 'true');
  assert.deepEqual(headers[0].children.map((c) => c.className.replace('colhdr-', '')), ['eye', 'lock', 'solo', 'dot', 'num', 'name', 'col3d', 'coldup', 'parent']);
  assert.deepEqual(headers[0].children.map((c) => c.textContent), ['', '', 'S', '', '#', 'Layer name', '', '', 'Parent']);
  assert.equal(headers[0].children[6].innerHTML, '<svg data-3d></svg>', 'the 3D icon is the first row’s own');
});

test('no #layer-hdr: the rows still mount', () => {
  const s = setup(); s.context.document.getElementById = () => null;
  assert.equal(P.mountRows({}, s.seam, s.context).length, 2);
});
