'use strict';
// #2354: the script/plugin layer-link rows (Layer.parent, Layer.keyLock, Layer.timeLink/linkTime/unlinkTime, Layer.inFrame/outFrame) on a
// native document. The real facade (script-native-api/-links/-drain/-writes/-reads/-run) drives the real Link time / Parent A adapter
// (native-layer-parent.js), its rig command and contract, against a fake owner that applies each accepted edit to its rows and answers the
// range, property-metadata and raw-sample reads: reads come from the pinned rows plus the script's own queued writes, every write is ONE
// native edit through the picker's own entry, the whole run is one undo group, and bad input is refused before anything is sent.
// Expected values follow the baseline script API (nemo-script.js buildApi @origin/main) for the same calls, except where noted.
const test = require('node:test');
const assert = require('node:assert/strict');
const Api = require('../src/js/application/script-native-api.js');
const Run = require('../src/js/application/script-native-run.js');
const Writes = require('../src/js/application/script-native-writes.js');
const Parent = require('../src/js/adapters/native-layer-parent.js');
const Menu = require('../src/js/adapters/native-motion-key-lock-menu.js');

const plain = (v) => JSON.parse(JSON.stringify(v));
const typed = (fn, row, reason) => assert.throws(fn, (e) => e.code === 'unavailable' && e.row === 'sdk:nemo-script.' + row && e.reason === reason);
const refused = (fn, pattern) => assert.throws(fn, (e) => e.code === 'refused' && pattern.test(e.message));
const BASE_ROWS = ['position', 'anchor', 'scale', 'rotation', 'opacity', 'xc_a', 'xc_b', 'xc_c'];

// A fake native owner. Rows: A (in 0..9), B (parent A, key lock out, in 2..7), C (linked to A, mode in, offsets 3/1, raw 4..11), F (a folder).
function owner(options = {}) {
  const sent = [], groups = [], hidden = {
    raw: { a: [0, 9], b: [2, 7], c: [4, 11], f: [0, 11] },
    link: { c: { mode: 'in', in: 3, out: 1 } },
  };
  let depth = 3, frame = 2;
  let pin = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 4, documentSnapshotId: 's4', fps: 24, canvasW: 8, canvasH: 8, totalFrames: 12,
    layers: [
      { layerUid: 'a', name: 'A', visible: true },
      { layerUid: 'b', name: 'B', visible: true, parentLayerUid: 'a', keyLock: 'out' },
      { layerUid: 'c', name: 'C', visible: true, timeLinkUid: 'a' },
      { layerUid: 'f', name: 'F', visible: true, kind: 'folder' },
    ] };
  function edges(uid, seen = new Set()) {
    const r = hidden.raw[uid].slice(), l = hidden.link[uid], row = pin.layers.find((x) => x.layerUid === uid);
    if (!l || seen.has(uid)) return r;
    seen.add(uid);
    const s = edges(row.timeLinkUid, seen);
    if (l.mode !== 'out') r[0] = s[0] + l.in;
    if (l.mode !== 'in') r[1] = s[1] + l.out;
    return r;
  }
  function publish(mutate) {
    const layers = pin.layers.map((l) => Object.assign({}, l));
    mutate(layers);
    pin = Object.assign({}, pin, { contentRevision: pin.contentRevision + 1, documentSnapshotId: 's' + (pin.contentRevision + 1), layers });
    depth += 1;
  }
  const rowOf = (layers, uid) => layers.find((l) => l.layerUid === uid);
  function chainHas(start, uid, key) { for (let at = start, n = 0; at && n < 64; n += 1) { if (at === uid) return true; at = (rowOf(pin.layers, at) || {})[key]; } return false; }
  // One accepted rig command: the parent or the time link, as object_layer_lifecycle_link.rs plans it. Returns applied, or a refusal code.
  function apply(p) {
    if (p.command === 'object.layer.parent.set') {
      const target = p.parentLayerUid;
      if (target === p.layerUid || (target && (chainHas(target, p.layerUid, 'parentLayerUid') || rowOf(pin.layers, target).kind === 'folder'))) return 'invalid_request';
      if ((rowOf(pin.layers, p.layerUid).parentLayerUid || null) === target) return false;
      publish((layers) => { const r = rowOf(layers, p.layerUid); if (target) r.parentLayerUid = target; else delete r.parentLayerUid; });
      return true;
    }
    if (p.command === 'object.layer.timeLink.set') {
      const src = p.sourceLayerUid, uid = p.layerUid;
      if (src === null) {
        if (!hidden.link[uid]) return false;
        hidden.raw[uid] = edges(uid); delete hidden.link[uid]; // Time: None keeps the layer's range
        publish((layers) => { delete rowOf(layers, uid).timeLinkUid; });
        return true;
      }
      if (src === uid || chainHas(src, uid, 'timeLinkUid')) return 'invalid_request';
      const mode = p.mode || 'both', had = hidden.link[uid];
      if (had && rowOf(pin.layers, uid).timeLinkUid === src && had.mode === mode) return false;
      const mine = edges(uid), theirs = edges(src);
      hidden.link[uid] = { mode, in: mine[0] - theirs[0], out: mine[1] - theirs[1] };
      publish((layers) => { rowOf(layers, uid).timeLinkUid = src; });
      return true;
    }
    return 'invalid_request';
  }
  const answer = (request, ok, extra) => Object.assign({ apiVersion: 2, requestId: request.requestId, instanceId: pin.instanceId, documentId: pin.documentId, contentRevision: pin.contentRevision, ok }, extra);
  const session = { info: () => pin, isActive: () => true, blocksLegacy: () => true, requestId: (label) => label + '-' + (sent.length + 1),
    runResourceCommand: (action) => action({
      async dispatch(request) {
        sent.push(request);
        if (options.refuse && options.refuse(request)) return answer(request, false, { error: { code: 'unavailable' } });
        const done = apply(request.payload);
        if (typeof done === 'string') return answer(request, false, { error: { code: done } });
        return answer(request, true, { result: { applied: done, historyEntriesAdded: done ? 1 : 0 } });
      },
      async reconcile() {},
    }),
    async editLayerPolicy(payload, expected) {
      sent.push({ operation: 'command.document.object.layer.policy.edit', payload });
      if (expected.contentRevision !== pin.contentRevision) throw new Error('stale');
      publish((layers) => { const r = rowOf(layers, payload.layerUid); if (payload.value) r.keyLock = payload.value; else delete r.keyLock; });
      return { ok: true, applied: true };
    },
    async editProperty(payload, expected, isCurrent) {
      sent.push({ operation: 'command.document.object.property.edit', payload });
      if (!isCurrent()) throw new Error('stale');
      const l = hidden.link[payload.target.layerUid];
      if (!l) throw new Error('no link');
      l[payload.property === 'timeLinkInOffset' ? 'in' : 'out'] = payload.action.values[0];
      publish(() => {});
      return { applied: true };
    },
    async readLayerRange(uid, f, info) {
      const e = edges(uid);
      return { kind: 'layerRange', atRevision: info.contentRevision, layerUid: uid, frame: f, range: { rawInPoint: hidden.raw[uid][0], rawOutPoint: hidden.raw[uid][1], inPoint: e[0], outPoint: e[1], hasCustomRange: true, hasTimeLink: !!hidden.link[uid] } };
    },
    async readPropertyMetadata(selector) {
      const v = selector.view, l = hidden.link[v.target.layerUid], names = BASE_ROWS.slice();
      if (l && l.mode !== 'out') names.push('timeLinkInOffset');
      if (l && l.mode !== 'in') names.push('timeLinkOutOffset');
      const items = names.slice(v.offset, v.offset + v.limit).map((property) => ({ property }));
      return { kind: 'properties', items, nextOffset: v.offset + items.length < names.length ? v.offset + items.length : null };
    },
    async readProperty(selector) {
      const v = selector.view, l = hidden.link[v.target.layerUid];
      return { kind: 'rawSample', frame: v.frame, value: [l ? (v.property === 'timeLinkInOffset' ? l.in : l.out) : 0] };
    },
    async readHistory() {
      // options.beforeDrain: an edit made elsewhere between the script's return and its drain (the first history read brackets the drain).
      if (options.beforeDrain) { const f = options.beforeDrain; options.beforeDrain = null; f(publish); }
      return { info: plain(pin), undoDepth: depth };
    },
  };
  const root = { NemoNativeObjectProject: { desktop: () => session }, NemoScriptNativeWrites: Writes, NemoScriptNativeGroups: { shared: { record: (before, g) => groups.push(g.steps) } },
    state: { get currentFrame() { return frame; } }, goToFrame: (f) => { frame = f; }, _layerSel: [0], showToast() {} };
  if (!options.noParent) root.NemoNativeLayerParent = Parent;
  if (!options.noMenu) root.NemoNativeMotionKeyLockMenu = Menu;
  const ports = Run.portsOf(root);
  return { ports, root, sent, groups, hidden, session, get pin() { return pin; }, set pin(v) { pin = v; }, edit: publish, payloads: () => sent.map((r) => plain(r.payload)) };
}
const row = (o, uid) => o.pin.layers.find((l) => l.layerUid === uid);
// A script through the real runner: rounds over the pinned read cache, then the drain; the value and the drain's answer.
async function script(o, source) {
  const r = await Api.execute(o.ports, source);
  assert.equal(r.ok, true, r.error);
  return { value: r.value, committed: await r.committed };
}

test('parent reads the pinned rows, writes ONE layer.parent.set at the playhead, and the script reads its own write back', async () => {
  const o = owner(), run = Api.createRun(o.ports), n = run.nemo;
  assert.deepEqual(n.layers().map((l) => (l.parent ? l.parent.name : null)), [null, 'A', null, null]);
  n.layer('C').parent = n.layer('B');
  assert.equal(n.layer('C').parent.name, 'B', 'the script reads its own write back, as the baseline did');
  n.layer('B').parent = null; n.layer('B').parent = undefined;
  assert.equal(n.layer('B').parent, null);
  n.layer('A').parent = null; // already none: nothing queued
  assert.deepEqual(o.sent, [], 'nothing is sent while the script runs');
  assert.deepEqual(await run.commit(), { ok: true, applied: 2, pending: 0 });
  assert.deepEqual(o.payloads(), [
    { command: 'object.layer.parent.set', contextId: 'scene-root', layerUid: 'c', parentLayerUid: 'b', frame: 2 },
    { command: 'object.layer.parent.set', contextId: 'scene-root', layerUid: 'b', parentLayerUid: null, frame: 2 },
  ]);
  assert.ok(o.sent.every((r) => r.operation === 'command.document.object.layer.parent.set'));
  assert.deepEqual(o.groups, [2], 'the two history entries are one undo group');
  const next = Api.createRun(o.ports).nemo;
  assert.equal(next.layer('C').parent.name, 'B'); assert.equal(next.layer('B').parent, null);
});

test('parent: a non-layer, the layer itself, a folder and a cycle are refused at the call; nothing is queued or changed', async () => {
  const o = owner(), run = Api.createRun(o.ports), n = run.nemo, a = n.layer('A');
  refused(() => { a.parent = {}; }, /parent takes a layer of this document/);
  refused(() => { a.parent = 'B'; }, /parent takes a layer of this document/);
  refused(() => { a.parent = a; }, /a layer cannot be its own parent/);
  refused(() => { a.parent = n.layer('F'); }, /a folder cannot be a parent on a native document/);
  refused(() => { a.parent = n.layer('B'); }, /parenting "B" would create a cycle/);
  // The cycle check reads the script's own queued writes: with C under B (and B under A), A under C would close a loop.
  n.layer('C').parent = n.layer('B');
  refused(() => { a.parent = n.layer('C'); }, /parenting "C" would create a cycle/);
  n.layer('C').parent = null; // and once C is cleared again, A under C is fine
  a.parent = n.layer('C');
  assert.equal(a.parent.name, 'C');
  assert.equal(o.sent.length, 0);
  const done = await run.commit();
  assert.deepEqual(done, { ok: true, applied: 3, pending: 0 });
  assert.equal(row(o, 'a').parentLayerUid, 'c'); assert.equal(row(o, 'c').parentLayerUid, undefined);
});

test('keyLock reads in/out/layer or null, clears on a falsy value, refuses any other mode at the call', async () => {
  const o = owner(), run = Api.createRun(o.ports), n = run.nemo;
  assert.deepEqual(n.layers().map((l) => l.keyLock), [null, 'out', null, null]);
  n.layer('A').keyLock = 'in'; n.layer('A').keyLock = 'layer'; n.layer('B').keyLock = ''; n.layer('C').keyLock = null;
  assert.equal(n.layer('A').keyLock, 'layer'); assert.equal(n.layer('B').keyLock, null);
  refused(() => { n.layer('A').keyLock = 'both'; }, /keyLock takes in, out, layer or null/);
  refused(() => { n.layer('A').keyLock = 'IN'; }, /keyLock takes in, out, layer or null/);
  assert.equal(n.layer('A').keyLock, 'layer', 'the refused write left the local model untouched');
  assert.deepEqual(await run.commit(), { ok: true, applied: 3, pending: 0 });
  assert.deepEqual(o.payloads(), [
    { command: 'object.layer.policy.edit', layerUid: 'a', flag: 'keyLock', value: 'in' },
    { command: 'object.layer.policy.edit', layerUid: 'a', flag: 'keyLock', value: 'layer' },
    { command: 'object.layer.policy.edit', layerUid: 'b', flag: 'keyLock', value: null },
  ]);
  assert.equal(row(o, 'a').keyLock, 'layer'); assert.equal(row(o, 'b').keyLock, undefined);
  assert.deepEqual(o.groups, [3]);
});

test('timeLink reads the pinned link (mode from the listed rows, offsets as raw samples) and null without one', async () => {
  const o = owner();
  const { value } = await script(o, `[nemo.layer('A').timeLink, (function (t) { return { layer: t.layer.name, inOffset: t.inOffset, outOffset: t.outOffset, mode: t.mode }; })(nemo.layer('C').timeLink)]`);
  assert.deepEqual(value, [null, { layer: 'A', inOffset: 3, outOffset: 1, mode: 'in' }], 'the baseline answer for the same document');
  o.hidden.link.c.mode = 'out';
  assert.equal((await script(o, `nemo.layer('C').timeLink.mode`)).value, 'out');
  o.hidden.link.c.mode = 'both';
  assert.equal((await script(o, `nemo.layer('C').timeLink.mode`)).value, 'both');
});

test('linkTime is ONE layer.timeLink.set seeded from the current gap; explicit offsets add one property edit each; read-after-write', async () => {
  let o = owner();
  let r = await script(o, `var b = nemo.layer('B'); var back = b.linkTime(nemo.layer('A')) === b; var t = b.timeLink;
    [back, t.layer.name, t.inOffset, t.outOffset, t.mode]`);
  assert.deepEqual(r.value, [true, 'A', 2, -2, 'both'], 'linkTime returns the layer; the offsets are the current gap, as the baseline seeded them');
  assert.deepEqual(r.committed, { ok: true, applied: 1, pending: 0 });
  assert.deepEqual(o.payloads(), [{ command: 'object.layer.timeLink.set', contextId: 'scene-root', layerUid: 'b', sourceLayerUid: 'a', frame: 2, mode: 'both' }]);
  assert.equal(row(o, 'b').timeLinkUid, 'a'); assert.deepEqual(o.hidden.link.b, { mode: 'both', in: 2, out: -2 });
  assert.deepEqual(o.groups, [1]);

  o = owner();
  r = await script(o, `var b = nemo.layer('B'); b.linkTime(nemo.layer('A'), { mode: 'out', inOffset: 5, outOffset: -2.7 }); var t = b.timeLink; [t.inOffset, t.outOffset, t.mode]`);
  assert.deepEqual(r.value, [5, -2, 'out'], 'explicit offsets are whole frames, as the baseline wrote them (| 0)');
  assert.deepEqual(r.committed, { ok: true, applied: 3, pending: 0 });
  assert.deepEqual(o.sent.map((s) => s.operation), ['command.document.object.layer.timeLink.set', 'command.document.object.property.edit', 'command.document.object.property.edit']);
  assert.deepEqual(o.payloads().slice(1).map((p) => [p.property, p.action]), [['timeLinkInOffset', { frame: 2, kind: 'setValue', values: [5] }], ['timeLinkOutOffset', { frame: 2, kind: 'setValue', values: [-2] }]]);
  assert.deepEqual(o.hidden.link.b, { mode: 'out', in: 5, out: -2 });
  assert.deepEqual(o.groups, [3], 'the link and its two offsets are one undo group');
  const after = await script(o, `var t = nemo.layer('B').timeLink; [t.inOffset, t.outOffset, t.mode, nemo.layer('B').outFrame]`);
  assert.deepEqual(after.value, [5, -2, 'out', 7], 'the next run reads the stored link back');
});

test('linkTime refuses the layer itself, a non-layer, an unknown mode and a cycle at the call; nothing is queued', async () => {
  const o = owner(), run = Api.createRun(o.ports), n = run.nemo, a = n.layer('A');
  refused(() => a.linkTime(a), /a layer cannot link its time to its own/);
  refused(() => a.linkTime(null), /a layer cannot link its time to its own/);
  refused(() => n.layer('B').linkTime(a, { mode: 'sideways' }), /unknown time link mode "sideways" \(expected: both, in, out\)/);
  refused(() => a.linkTime(n.layer('C')), /linking the time of "A" would create a cycle/);
  n.layer('B').linkTime(n.layer('C'));
  refused(() => a.linkTime(n.layer('B')), /would create a cycle/, 'the cycle check reads the queued link too');
  assert.equal(a.timeLink, null, 'the refused calls left the local model untouched');
  assert.deepEqual(await run.commit(), { ok: true, applied: 1, pending: 0 });
  assert.deepEqual(o.payloads().map((p) => [p.layerUid, p.sourceLayerUid]), [['b', 'c']]);
});

test('unlinkTime is ONE layer.timeLink.set with no source; the owner keeps the range; an unlinked layer sends nothing', async () => {
  const o = owner();
  const r = await script(o, `var c = nemo.layer('C'); var before = [c.inFrame, c.outFrame]; c.unlinkTime(); nemo.layer('A').unlinkTime(); [before, c.timeLink]`);
  assert.deepEqual(r.value, [[3, 11], null]);
  assert.deepEqual(r.committed, { ok: true, applied: 1, pending: 0 });
  assert.deepEqual(o.payloads(), [{ command: 'object.layer.timeLink.set', contextId: 'scene-root', layerUid: 'c', sourceLayerUid: null, frame: 2 }]);
  const after = await script(o, `[nemo.layer('C').timeLink, nemo.layer('C').inFrame, nemo.layer('C').outFrame]`);
  assert.deepEqual(after.value, [null, 3, 11], 'Time: None keeps the range (the baseline fell back to the stored in point, 4)');
});

test('inFrame/outFrame read the resolved range at the playhead; assigning one is a typed unavailable that queues nothing', async () => {
  const o = owner();
  const r = await script(o, `nemo.layers().map(function (l) { return [l.inFrame, l.outFrame]; })`);
  assert.deepEqual(r.value, [[0, 9], [2, 7], [3, 11], [0, 11]], 'C follows A at its In offset, as the baseline resolver reported');
  const run = Api.createRun(o.ports);
  typed(() => { run.nemo.layer('A').inFrame = 3; }, 'Layer.inFrame', 'no-native-layer-range-write');
  typed(() => { run.nemo.layer('A').outFrame = 3; }, 'Layer.outFrame', 'no-native-layer-range-write');
  typed(() => run.nemo.layer('A').inFrame, 'Layer.inFrame', 'not-prefetched'); // a direct createRun has no read cache
  assert.deepEqual(await run.commit(), { ok: true, applied: 0, pending: 0 });
});

test('the range and link read back replay this run\'s own link writes, as the baseline read them (base values in the comments)', async () => {
  let o = owner();
  // base: [5, 7] - the In offset given, the Out offset seeded from the current gap.
  assert.deepEqual((await script(o, `var b = nemo.layer('B'); b.linkTime(nemo.layer('A'), { inOffset: 5 }); [b.inFrame, b.outFrame]`)).value, [5, 7]);
  assert.deepEqual((await script(o, `[nemo.layer('B').inFrame, nemo.layer('B').outFrame]`)).value, [5, 7], 'the owner stored the same range');
  o = owner();
  // base: [-4, -4, 2, 7] - the seed reads the source's range as the earlier write in the same run left it.
  let r = await script(o, `nemo.layer('C').inFrame = 6; var b = nemo.layer('B'); b.linkTime(nemo.layer('C')); var t = b.timeLink; [t.inOffset, t.outOffset, b.inFrame, b.outFrame]`);
  assert.deepEqual(r.value, [-4, -4, 2, 7]);
  assert.deepEqual(r.committed, { ok: true, applied: 2, pending: 0 });
  assert.deepEqual(o.hidden.link.b, { mode: 'both', in: -4, out: -4 }, 'the owner seeded the same offsets');
  o = owner();
  // base: [7, 7] - a layer linked in this run follows its source's later edge write.
  r = await script(o, `var b = nemo.layer('B'); b.linkTime(nemo.layer('C')); nemo.layer('C').inFrame = 8; [b.inFrame, b.outFrame]`);
  assert.deepEqual(r.value, [7, 7]);
  assert.deepEqual((await script(o, `[nemo.layer('B').inFrame, nemo.layer('B').outFrame]`)).value, [7, 7]);
  o = owner();
  r = await script(o, `var c = nemo.layer('C'); c.unlinkTime(); [c.inFrame, c.outFrame, c.timeLink]`);
  assert.deepEqual(r.value, [3, 11, null], 'an unlink in this run keeps the resolved range, as the owner does');
  o = owner();
  r = await script(o, `var b = nemo.layer('B'); b.linkTime(nemo.layer('A')); b.linkTime(nemo.layer('A')); [b.timeLink.inOffset, b.timeLink.outOffset]`);
  assert.deepEqual(r.value, [2, -2], 'linking again to the stored source and mode keeps the offsets, as the owner does');
});

test('assigning an edge of a linked layer is ONE property edit of the driven offset; the undriven edge and an unlinked layer as before', async () => {
  let o = owner();
  // base: [6, 6, 11] - C follows A on its in point, so inFrame = 6 writes the In offset 6 - 0.
  let r = await script(o, `var c = nemo.layer('C'); c.inFrame = 6.9; c.outFrame = 5; [c.inFrame, c.timeLink.inOffset, c.outFrame, c.timeLink.outOffset]`);
  assert.deepEqual(r.value, [6, 6, 11, 1], 'whole frames (| 0); the Out edge is not driven by mode in, so it is left as is (base: [11, 1])');
  assert.deepEqual(r.committed, { ok: true, applied: 1, pending: 0 });
  assert.deepEqual(o.payloads(), [{ command: 'object.property.edit', target: { contextId: 'scene-root', layerUid: 'c' }, property: 'timeLinkInOffset', action: { frame: 2, kind: 'setValue', values: [6] } }]);
  assert.deepEqual(o.hidden.link.c, { mode: 'in', in: 6, out: 1 });
  assert.deepEqual(o.groups, [1]);
  // An unlinked layer keeps the typed refusal, even after the script unlinks it.
  const run = Api.createRun(o.ports), n = run.nemo;
  typed(() => { n.layer('A').inFrame = 1; }, 'Layer.inFrame', 'no-native-layer-range-write');
  n.layer('C').unlinkTime();
  typed(() => { n.layer('C').outFrame = 1; }, 'Layer.outFrame', 'no-native-layer-range-write');
  // A linked layer needs its link read first: a run with no read cache refuses at the call and queues nothing.
  const bare = Api.createRun(owner().ports);
  typed(() => { bare.nemo.layer('C').inFrame = 5; }, 'Layer.inFrame', 'not-prefetched');
  assert.deepEqual(await bare.commit(), { ok: true, applied: 0, pending: 0 });
  // Without the property entry the write is unavailable at the call.
  o = owner();
  delete o.ports.ops.property;
  typed(() => { Api.createRun(o.ports).nemo.layer('C').inFrame = 5; }, 'Layer.inFrame', 'native-entry-absent');
});

test('an offset step whose layer follows another source by the time it runs is refused, nothing half applied', async () => {
  const o = owner({ beforeDrain: (publish) => publish((ls) => { ls[2].timeLinkUid = 'b'; }) }), before = plain(o.hidden.link);
  const r = await Api.execute(o.ports, `nemo.layer('C').inFrame = 6;`);
  assert.equal(r.ok, true, r.error);
  assert.deepEqual(await r.committed, { ok: false, applied: 0, pending: 1, error: 'target-changed' });
  assert.deepEqual(o.sent, []);
  assert.deepEqual(o.hidden.link, before);
  assert.equal(row(o, 'c').timeLinkUid, 'b', 'the newer link elsewhere is kept');
});

test('the native lists the call checks against are the adapters\' own exports, and a playhead before frame 0 is refused', () => {
  const o = owner();
  assert.equal(o.ports.ops.timeLink.modes, Parent.TIME_LINK_MODES);
  assert.equal(o.ports.ops.keyLock.modes, Menu.MODES);
  const run = Api.createRun(o.ports), n = run.nemo;
  n.goToFrame(-1);
  refused(() => { n.layer('C').parent = n.layer('B'); }, /the playhead -1 is before the composition/);
  refused(() => n.layer('B').linkTime(n.layer('A')), /the playhead -1 is before the composition/);
  assert.equal(n.layer('C').parent, null);
});

test('a refused native edit stops the drain: later steps are not sent and the run is still one undo group', async () => {
  const o = owner({ refuse: (r) => r.payload.command === 'object.layer.timeLink.set' }), run = Api.createRun(o.ports), n = run.nemo;
  n.layer('C').parent = n.layer('B'); n.layer('B').linkTime(n.layer('A')); n.layer('A').keyLock = 'in';
  const stopped = await run.commit();
  assert.deepEqual(stopped, { ok: false, applied: 1, pending: 2, error: 'write-refused' });
  assert.equal(row(o, 'c').parentLayerUid, 'b'); assert.equal(row(o, 'b').timeLinkUid, undefined); assert.equal(row(o, 'a').keyLock, undefined);
  assert.equal(o.sent.filter((s) => s.operation === 'command.document.object.layer.policy.edit').length, 0);
  assert.deepEqual(o.groups, [1]);
  // The owner's own refusal (a pivotless layer, say) arrives the same way, at drain time.
  const p = owner({ refuse: (r) => r.payload.command === 'object.layer.parent.set' }), again = Api.createRun(p.ports);
  again.nemo.layer('C').parent = again.nemo.layer('A');
  assert.equal((await again.commit()).error, 'write-refused');
});

test('a step whose layer changed elsewhere before it runs is refused, never applied over the newer value', async () => {
  for (const [name, write, elsewhere] of [
    ['parent', (n) => { n.layer('C').parent = n.layer('A'); }, (o) => o.edit((ls) => { ls[2].parentLayerUid = 'b'; })],
    ['keyLock', (n) => { n.layer('A').keyLock = 'in'; }, (o) => o.edit((ls) => { ls[0].keyLock = 'out'; })],
    ['timeLink', (n) => { n.layer('B').linkTime(n.layer('A')); }, (o) => o.edit((ls) => { ls[1].timeLinkUid = 'c'; })],
    ['unlink', (n) => { n.layer('C').unlinkTime(); }, (o) => o.edit((ls) => { ls[2].timeLinkUid = 'b'; })],
  ]) {
    const o = owner(), run = Api.createRun(o.ports);
    write(run.nemo);
    elsewhere(o);
    const before = plain(o.pin.layers);
    assert.deepEqual(await run.commit(), { ok: false, applied: 0, pending: 1, error: 'target-changed' }, name);
    assert.deepEqual(o.sent, [], name + ': nothing is sent');
    assert.deepEqual(o.pin.layers, before, name + ': nothing half applied');
  }
  // The same value set elsewhere meanwhile is not an error: there is nothing left to do.
  const o = owner(), run = Api.createRun(o.ports);
  run.nemo.layer('A').keyLock = 'in';
  o.edit((ls) => { ls[0].keyLock = 'in'; });
  assert.deepEqual(await run.commit(), { ok: true, applied: 0, pending: 0 });
});

test('a layer the run created can be parented and linked: the drain resolves it to the id the owner minted', async () => {
  const o = owner();
  let made = 0;
  const ports = Object.assign({}, o.ports, { ops: Object.assign({}, o.ports.ops, { add: async () => {
    made += 1; o.hidden.raw['n' + made] = [0, 11];
    o.edit((ls) => { ls.push({ layerUid: 'n' + made, name: 'Layer ' + made, visible: true }); });
    return { ok: true, applied: true, layerUid: 'n' + made };
  } }) });
  const run = Api.createRun(ports), n = run.nemo, fresh = n.addLayer();
  fresh.parent = n.layer('A'); n.layer('C').parent = fresh; fresh.keyLock = 'layer'; fresh.linkTime(n.layer('B'));
  typed(() => fresh.inFrame, 'Layer.inFrame', 'pending-layer');
  typed(() => fresh.timeLink, 'Layer.timeLink', 'pending-layer');
  const done = await run.commit();
  assert.deepEqual(done, { ok: true, applied: 5, pending: 0 });
  assert.equal(row(o, 'n1').parentLayerUid, 'a'); assert.equal(row(o, 'c').parentLayerUid, 'n1'); assert.equal(row(o, 'n1').keyLock, 'layer');
  assert.equal(row(o, 'n1').timeLinkUid, 'b');
});

test('without the native entries the rows are typed unavailable at the call; help() lists them only while their entries are present', () => {
  const o = owner(), help = Api.createRun(o.ports).nemo.help();
  ['Layer.parent', 'Layer.keyLock', 'Layer.linkTime', 'Layer.unlinkTime', 'Layer.timeLink', 'Layer.inFrame', 'Layer.outFrame'].forEach((r) => assert.ok(help.includes(r), r));
  const bare = owner({ noParent: true, noMenu: true }), n = Api.createRun(bare.ports).nemo;
  typed(() => { n.layer('A').parent = null; }, 'Layer.parent', 'native-entry-absent');
  typed(() => n.layer('A').linkTime(n.layer('B')), 'Layer.linkTime', 'native-entry-absent');
  typed(() => { n.layer('A').keyLock = 'in'; }, 'Layer.keyLock', 'native-entry-absent');
  assert.equal(n.layer('B').parent.name, 'A', 'reads need no write entry');
  assert.equal(n.layer('B').keyLock, 'out');
  const lean = n.help();
  ['Layer.parent', 'Layer.keyLock', 'Layer.linkTime'].forEach((r) => assert.ok(!lean.includes(r), r));
});

test('the rows with no native route keep their typed refusal', () => {
  const n = Api.createRun(owner().ports).nemo, a = n.layer('A');
  typed(() => n.camera.keys(), 'camera.keys', 'no-native-camera-key-read');
  typed(() => a.motionBlur, 'Layer.motionBlur', 'no-native-motion-blur');
  typed(() => a.mergeWith(n.layer('B')), 'Layer.mergeWith', 'no-native-layer-merge');
  typed(() => a.strokes(), 'Layer.strokes', 'no-native-stroke-read');
  typed(() => a.addMarker(0, 'x'), 'Layer.addMarker', 'no-native-layer-marker-write');
  typed(() => a.enableTimeRemap(), 'Layer.enableTimeRemap', 'no-native-component-time-remap');
});

// Installed-build report (60c8de00): a script adds a layer and parents the drawing layer to it. The drawing must stay (no write
// other than the create and the ONE parent edit reaches the owner, the parent reads back), and the run is one undo step that the
// real undo-group bookkeeping (script-native-groups.js) turns into one owner undo of both entries, then one redo.
test('addLayer then parent to the new layer: content untouched, parent read back, one undo step and one redo for the whole run', async () => {
  const Groups = require('../src/js/application/script-native-groups.js');
  const o = owner(), groups = Groups.create(), seen = [plain(o.pin)];
  o.root.NemoScriptNativeGroups = { shared: groups };
  o.root.NemoNativeDrawingAddController = { add: async () => { // the timeline "+" result: one new drawing layer appended last
    o.edit((ls) => ls.push({ layerUid: 'n1', name: 'Layer 1', visible: true })); o.sent.push({ payload: { command: 'object.layer.create' } });
    return { status: 'created-selected', layerUid: 'n1' };
  } };
  const info = o.session.info;
  o.session.info = () => { const p = info(); if (p.contentRevision !== seen[seen.length - 1].contentRevision) seen.push(plain(p)); return p; };
  const ports = Run.portsOf(o.root);
  const r = await Api.execute(ports, "var p = nemo.addLayer(); var d = nemo.layer('A'); d.parent = p; return [d.parent.name, nemo.layers().map(function (l) { return l.name; })];");
  assert.equal(r.ok, true, r.error);
  assert.deepEqual(r.value, ['Layer 1', ['A', 'B', 'C', 'F', 'Layer 1']], 'the script reads its parent back; the new layer is appended, the order kept');
  assert.deepEqual(await r.committed, { ok: true, applied: 2, pending: 0 });
  assert.deepEqual(o.payloads(), [{ command: 'object.layer.create' },
    { command: 'object.layer.parent.set', contextId: 'scene-root', layerUid: 'a', parentLayerUid: 'n1', frame: 2 }], 'nothing else reaches the owner');
  assert.deepEqual(o.pin.layers.map((l) => [l.layerUid, l.parentLayerUid || null]), [['a', 'n1'], ['b', 'a'], ['c', null], ['f', null], ['n1', null]]);
  assert.equal(Api.createRun(o.ports).nemo.layer('A').parent.name, 'Layer 1', 'a later run reads the stored parent');
  // The UI undo at the run's end revision moves the run's two entries as ONE restore; the redo moves them back.
  const at = (p) => ({ instanceId: p.instanceId, documentId: p.documentId, lifecycleGeneration: p.lifecycleGeneration, contentRevision: p.contentRevision });
  const move = (action, steps) => { const target = action === 'undo' ? seen[seen.length - 1 - steps] : seen[seen.length - 1];
    const before = at(o.pin); o.pin = Object.assign(plain(target), { contentRevision: o.pin.contentRevision + 1, documentSnapshotId: 'm' + (o.pin.contentRevision + 1) });
    assert.equal(groups.moved(action, before, at(o.pin), steps), true); };
  const done = plain(o.pin.layers);
  assert.equal(groups.plan('undo', at(o.pin)), 2, 'one undo step for the whole run');
  move('undo', 2);
  assert.deepEqual(o.pin.layers, seen[0].layers, 'the undo restores the document as it was before the run');
  assert.equal(groups.plan('redo', at(o.pin)), 2, 'one redo step');
  move('redo', 2);
  assert.deepEqual(o.pin.layers, done, 'the redo restores the run');
});
