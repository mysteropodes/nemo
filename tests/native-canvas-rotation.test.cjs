'use strict';
// #2371: view-only canvas rotation of a native object project, through the actual navigation owner of
// native-object-open-exposure.js. The forward matrix below is the one the native producer seals
// (object_reference_scene.rs), i.e. the baseline engine.rs Viewport::transform fed by engine-bridge.js
// syncViewport: composition = centre + zoom * (rotate(world - centre) - pan), pivot = artboard centre.
const test = require('node:test'), assert = require('node:assert/strict');
const Exposure = require('../src/js/adapters/native-object-open-exposure.js');

const W = 200, H = 100, CX = 100, CY = 50;
const info = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 3, documentSnapshotId: 's', canvasW: W, canvasH: H };
const bounds = { x: 10, y: 20, width: 400, height: 200 };
const mapping = { cssBounds: bounds };
function forward(n) {
  const z = n.zoom, r = n.rotation || 0, c = Math.cos(r), s = Math.sin(r);
  return [z * c, z * s, -z * s, z * c, CX - z * (c * CX - s * CY) - z * n.pan[0], CY - z * (s * CX + c * CY) - z * n.pan[1]];
}
function invert(m) {
  const det = m[0] * m[3] - m[1] * m[2];
  return [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det, (m[2] * m[5] - m[3] * m[4]) / det, (m[1] * m[4] - m[0] * m[5]) / det];
}
function presented(n) {
  const view = { mode: 'canvas', cameraAvailable: false, documentToComposition: forward(n), compositionToDocument: invert(forward(n)) };
  if (n.zoom !== 1 || n.pan.some((v) => v !== 0) || n.rotation) view.navigation = n;
  return { frame: 0, view };
}
function client(n, w) {
  const m = forward(n);
  return { x: bounds.x + (m[0] * w[0] + m[2] * w[1] + m[4]) * bounds.width / W, y: bounds.y + (m[1] * w[0] + m[3] * w[1] + m[5]) * bounds.height / H };
}
const close = (a, b, e = 1e-9) => Math.abs(a - b) < e;
// One owner, its presentation always caught up with the desired view (what the native renderer answers).
function owner() {
  const view = Exposure.navigation(() => 'canvas');
  let shown = presented(view.read(info).navigation);
  return {
    view,
    nav: () => view.read(info).navigation,
    gesture(kind, from, ...moves) {
      const token = view.begin(shown, info, 0, mapping, bounds, kind, from);
      assert(token, kind + ' admitted');
      for (const [point, factor, target] of moves) view.update(token, info, 0, mapping, point, factor, target);
      shown = presented(view.read(info).navigation);
      return token;
    }
  };
}

test('the Rotate gesture spins the view about the artboard centre by the swept angle and Shift snaps to 15 degrees', () => {
  const o = owner();
  const pivot = client({ zoom: 1, pan: [0, 0] }, [CX, CY]);
  assert.deepEqual(pivot, { x: 210, y: 120 });
  const token = o.gesture('rotate', { x: pivot.x + 50, y: pivot.y }, [{ x: pivot.x, y: pivot.y + 80 }]);
  assert.deepEqual(token.pivot, pivot);
  assert(close(o.nav().rotation, Math.PI / 2)); assert.equal(o.nav().zoom, 1); assert.deepEqual(o.nav().pan, [0, 0]);
  // The next gesture starts from the shown rotation (no snap back) and keeps the pivot on screen.
  const again = o.gesture('rotate', { x: pivot.x + 10, y: pivot.y }, [{ x: pivot.x + 10, y: pivot.y + 10, }]);
  assert(close(again.pivot.x, pivot.x) && close(again.pivot.y, pivot.y));
  assert(close(o.nav().rotation, Math.PI * 0.75));
  const snapped = owner();
  snapped.gesture('rotate', { x: pivot.x + 30, y: pivot.y }, [{ x: pivot.x + 30 * Math.cos(0.9), y: pivot.y + 30 * Math.sin(0.9) }, true]);
  assert.equal(snapped.nav().rotation, Math.round(0.9 / (Math.PI / 12)) * (Math.PI / 12));
  // The request carries the rotation only when it is non-zero; an unrotated view keeps its exact old shape.
  const request = {}; Exposure.requestView(request, o.view.read(info));
  assert.deepEqual(Object.keys(request.navigation).sort(), ['pan', 'rotation', 'zoom']);
  const back = owner(); back.gesture('rotate', { x: 260, y: 120 }, [{ x: 210, y: 170 }], [{ x: 260, y: 120 }]);
  const plain = {}; Exposure.requestView(plain, back.view.read(info));
  assert.equal(plain.navigation, undefined, 'returning to 0 sends no navigation at all');
});

test('pan and zoom keep following the pointer exactly while the view is rotated', () => {
  const o = owner();
  o.gesture('rotate', { x: 260, y: 120 }, [{ x: 210 + 50 * Math.cos(0.7), y: 120 + 50 * Math.sin(0.7) }]);
  const turned = o.nav();
  assert(close(turned.rotation, 0.7));
  // Pan: every world point moves on screen by exactly the pointer delta, the rotation is untouched.
  o.gesture('pan', { x: 100, y: 100 }, [{ x: 137, y: 81 }]);
  const panned = o.nav();
  assert.equal(panned.rotation, turned.rotation);
  for (const w of [[0, 0], [CX, CY], [173, 12]]) {
    const a = client(turned, w), b = client(panned, w);
    assert(close(b.x - a.x, 37, 1e-6) && close(b.y - a.y, -19, 1e-6), JSON.stringify([w, a, b]));
  }
  // Zoom: the world point under the cursor stays under it (the anchor follows the rotated view).
  const at = { x: 333, y: 77 }, inv = invert(forward(panned));
  const comp = [(at.x - bounds.x) * W / bounds.width, (at.y - bounds.y) * H / bounds.height];
  const world = [inv[0] * comp[0] + inv[2] * comp[1] + inv[4], inv[1] * comp[0] + inv[3] * comp[1] + inv[5]];
  o.gesture('zoom', at, [at, 2]);
  const zoomed = o.nav();
  assert(close(zoomed.zoom, panned.zoom * 2)); assert.equal(zoomed.rotation, turned.rotation);
  const still = client(zoomed, world);
  assert(close(still.x, at.x, 1e-6) && close(still.y, at.y, 1e-6), JSON.stringify(still));
});

test('Fit and Reset return the rotation to 0 like the baseline fitCanvas/resetView, an absolute zoom keeps it', () => {
  for (const target of ['fit', 'reset']) {
    const o = owner();
    o.gesture('rotate', { x: 260, y: 120 }, [{ x: 210, y: 170 }]);
    o.gesture('pan', { x: 100, y: 100 }, [{ x: 150, y: 130 }]);
    o.gesture('zoom', { x: 200, y: 100 }, [null, undefined, target]);
    const n = o.nav();
    assert.equal(n.rotation, undefined, target);
    const centre = client(n, [CX, CY]);
    assert(close(centre.x, bounds.x + bounds.width / 2, 1e-9) && close(centre.y, bounds.y + bounds.height / 2, 1e-9), target);
  }
  const kept = owner();
  kept.gesture('rotate', { x: 260, y: 120 }, [{ x: 210, y: 170 }]);
  kept.gesture('zoom', { x: 200, y: 100 }, [null, undefined, 1.5]);
  assert(close(kept.nav().rotation, Math.PI / 2));
});

test('the navigation guard accepts only a finite optional rotation and compares it', () => {
  const view = Exposure.navigation(() => 'canvas');
  const base = { mode: 'canvas', displayFilter: 'none', solo: [] };
  assert.equal(Exposure.sameView({ ...base, navigation: { zoom: 1, pan: [0, 0], rotation: 0.5 } }, { ...base, navigation: { zoom: 1, pan: [0, 0] } }), false);
  assert.equal(Exposure.sameView({ ...base, navigation: { zoom: 1, pan: [0, 0], rotation: 0.5 } }, { ...base, navigation: { zoom: 1, pan: [0, 0], rotation: 0.5 } }), true);
  view.read(info);
  for (const navigation of [{ zoom: 1, pan: [0, 0], rotation: NaN }, { zoom: 1, pan: [0, 0], rotation: '1' }, { zoom: 1, pan: [0, 0], angle: 1 }]) {
    assert.equal(view.matches({ frame: 0, view: { mode: 'canvas', navigation } }, info), false, JSON.stringify(navigation));
  }
  // A receipt that echoes a different rotation than the one asked for is not the wanted view.
  const n = { zoom: 1, pan: [0, 0], rotation: 0.25 }, p = presented(n);
  const receipt = { status: 'presented', workId: 'w1', viewGeneration: 1, view: p.view, displayFilter: 'none' };
  const inspect = (wanted) => Exposure.inspectReceipt(receipt, true, false, 'canvas', wanted, 'none');
  assert.equal(inspect({ zoom: 1, pan: [0, 0], rotation: 0.25 }).failure, null);
  assert.equal(inspect({ zoom: 1, pan: [0, 0] }).failure, 'view');
  assert.equal(inspect({ zoom: 1, pan: [0, 0], rotation: 0.5 }).failure, 'view');
  // The rotate kind is refused without a matching presentation, like pan and zoom.
  assert.equal(view.begin({ frame: 1, view: p.view }, info, 0, mapping, bounds, 'rotate', { x: 1, y: 1 }), null);
  assert.equal(view.begin(presented({ zoom: 1, pan: [0, 0] }), info, 0, mapping, bounds, 'spin', { x: 1, y: 1 }), null);
});
