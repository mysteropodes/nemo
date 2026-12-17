'use strict';
// #2354: the script/plugin compositing rows (Layer.blendMode, Layer.matte, Layer.effects/addEffect, Effect.*) on a native document.
// The real facade (script-native-api/-compositing/-drain/-writes) drives the real compositing adapter, rig command and contract
// against a fake owner that applies each accepted edit to its layer rows: reads come from the pinned rows, every write is ONE
// command.document.object.layer.compositing.edit, the whole run is one undo group, and bad input is refused before anything is sent.
// Expected values follow the baseline script API (nemo-script.js buildApi @origin/main) for the same calls.
const test = require('node:test');
const assert = require('node:assert/strict');
const Api = require('../src/js/application/script-native-api.js');
const Writes = require('../src/js/application/script-native-writes.js');
const Layers = require('../src/js/adapters/native-object-layer-compositing.js');
const Defaults = require('../src/js/domain/effects/effect-defaults.js');

const OP = 'command.document.object.layer.compositing.edit';
const plain = (v) => JSON.parse(JSON.stringify(v));
const typed = (fn, row, reason) => assert.throws(fn, (e) => e.code === 'unavailable' && e.row === row && e.reason === reason);
const refused = (fn, pattern) => assert.throws(fn, (e) => e.code === 'refused' && pattern.test(e.message));
const BLUR = { type: 'blur', enabled: true, p1: 4, p2: 0, p3: 0, p4: 0, p5: 0, p6: 0, p7: 0, p8: 0 };

// The effects panel's tables as the run's ports see them (effects-panel.js SMEffectKeys): the real defaults table, a hold-only getter.
const effects = {
  types: () => Defaults.builtIns(),
  defaults: (type) => Defaults.forType(type, null),
  paramNames: (type) => (type === 'blur' ? ['p1'] : ['p1', 'p2']),
  valueAt: (e, p, f) => { const t = e.keys && e.keys[p]; if (!t || !t.keys.length) return e[p]; const ks = t.keys.filter((k) => k.frame <= f); return (ks.pop() || t.keys[0]).v[0]; },
};

// A fake native owner: applies an accepted compositing edit to its rows, publishes the next revision and one history entry.
function owner(options = {}) {
  const sent = [];
  let depth = 3;
  let pin = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 4, documentSnapshotId: 's4', fps: 24, canvasW: 8, canvasH: 8, totalFrames: 12,
    layers: options.layers || [
      { layerUid: 'a', name: 'A', visible: true, blendMode: 'overlay', effects: [BLUR] },
      { layerUid: 'b', name: 'B', visible: true },
      { layerUid: 'c', name: 'C', visible: true, matteMode: 'alpha', matteSourceLayerUid: 'a' },
      { layerUid: 'big', name: 'Big', visible: true, effectsOversize: true },
    ] };
  function apply(p) {
    const row = Object.assign({}, pin.layers.find((l) => l.layerUid === p.layerUid));
    if (p.edit === 'blend') { if (p.mode === 'normal') delete row.blendMode; else row.blendMode = p.mode; }
    else if (p.edit === 'matteMode') { row.matteMode = p.mode; if (p.source) row.matteSourceLayerUid = p.source; }
    else if (p.edit === 'matteClear') { delete row.matteMode; delete row.matteSourceLayerUid; delete row.mattesMore; }
    else if (p.edit === 'effects') { if (p.effects.length) row.effects = plain(p.effects); else delete row.effects; }
    pin = Object.assign({}, pin, { contentRevision: pin.contentRevision + 1, documentSnapshotId: 's' + (pin.contentRevision + 1), layers: pin.layers.map((l) => (l.layerUid === row.layerUid ? row : l)) });
    depth += 1;
  }
  const session = { info: () => pin, isActive: () => true, blocksLegacy: () => true, requestId: (label) => label + '-' + (sent.length + 1),
    runResourceCommand: (action) => action({
      async dispatch(request) {
        sent.push(request);
        if (options.refuse && options.refuse(request)) return { apiVersion: 2, requestId: request.requestId, instanceId: pin.instanceId, documentId: pin.documentId, contentRevision: pin.contentRevision, ok: false, error: { code: 'refused' } };
        apply(request.payload);
        return { apiVersion: 2, requestId: request.requestId, instanceId: pin.instanceId, documentId: pin.documentId, contentRevision: pin.contentRevision, ok: true, result: { applied: true, historyEntriesAdded: 1 } };
      },
      async reconcile() {},
    }) };
  const root = { NemoNativeObjectProject: { desktop: () => session }, NemoNativeObjectLayerCompositing: Layers };
  const groups = [];
  const ports = { info: () => session.info(), write: {}, ops: Writes.create(root, session), effects, goToFrame() {}, frame: () => 2, selection: () => [0], toast() {},
    history: { depth: async () => Object.assign({}, pin, { undoDepth: depth }), group: (before, after) => groups.push(after.undoDepth - before.undoDepth) } };
  return { ports, sent, groups, get pin() { return pin; }, payloads: () => sent.map((r) => plain(r.payload)) };
}
const row = (o, uid) => o.pin.layers.find((l) => l.layerUid === uid);

test('blendMode and matte read the pinned rows with the baseline defaults, and each write is one compositing edit', async () => {
  const o = owner(), run = Api.createRun(o.ports), n = run.nemo;
  assert.deepEqual(n.layers().map((l) => [l.blendMode, l.matte]), [['overlay', 'none'], ['normal', 'none'], ['normal', 'alpha'], ['normal', 'none']]);
  const b = n.layer('B'), c = n.layer('C');
  b.blendMode = 'screen'; b.blendMode = 'multiply';
  assert.equal(b.blendMode, 'multiply', 'the script reads its own write back, as the baseline did');
  b.matte = 'luma'; c.matte = 'none'; n.layer('A').blendMode = 'overlay';
  assert.equal(c.matte, 'none');
  assert.deepEqual(o.sent, [], 'nothing is sent while the script runs');
  assert.deepEqual(await run.commit(), { ok: true, applied: 3, pending: 0 });
  assert.ok(o.sent.every((r) => r.operation === OP));
  assert.deepEqual(o.payloads(), [
    { command: 'object.layer.compositing.edit', layerUid: 'b', edit: 'blend', mode: 'multiply' },
    { command: 'object.layer.compositing.edit', layerUid: 'b', edit: 'matteMode', mode: 'luma', source: 'c' },
    { command: 'object.layer.compositing.edit', layerUid: 'c', edit: 'matteClear' },
  ], 'two blend writes in a row are one edit; a write to the value already there sends nothing');
  assert.equal(row(o, 'b').blendMode, 'multiply'); assert.equal(row(o, 'b').matteMode, 'luma'); assert.equal(row(o, 'c').matteMode, undefined);
  const next = Api.createRun(o.ports).nemo;
  assert.equal(next.layer('B').blendMode, 'multiply'); assert.equal(next.layer('C').matte, 'none');
});

test('effects() lists the stack by index; addEffect creates the panel defaults; Effect members read and write through the native stack', async () => {
  const o = owner(), run = Api.createRun(o.ports), n = run.nemo, a = n.layer('A');
  const list = a.effects();
  assert.equal(list.length, 1); assert.equal(list[0].type, 'blur'); assert.equal(list[0].enabled, true);
  assert.deepEqual(list[0].params(), ['p1']); assert.equal(list[0].get('p1'), 4); assert.deepEqual(list[0].keys('p1'), []);
  assert.deepEqual(n.layer('B').effects(), [], 'no stack reads as an empty list');
  const glow = a.addEffect('glow');
  assert.equal(glow.type, 'glow'); assert.equal(glow.get('p1'), 16, 'the panel default for glow'); assert.equal(a.effects().length, 2);
  assert.equal(glow.set('p1', 9), glow, 'set returns the effect, as the baseline did');
  assert.equal(glow.key('p2', 6, 0.5, 'strong'), glow);
  assert.equal(glow.key('p2', 1, 0.25), glow);
  assert.deepEqual(glow.keys('p2'), [{ frame: 1, value: 0.25 }, { frame: 6, value: 0.5 }]);
  assert.equal(glow.get('p2', 7), 0.5); assert.equal(glow.get('p1'), 9);
  list[0].enabled = false; assert.equal(list[0].enabled, false);
  assert.deepEqual(o.sent, []);
  assert.deepEqual(await run.commit(), { ok: true, applied: 5, pending: 0 });
  assert.ok(o.sent.every((r) => r.operation === OP && r.payload.edit === 'effects'), 'every effect write is one stack edit');
  const stack = row(o, 'a').effects;
  assert.deepEqual(stack.map((e) => [e.type, e.enabled, e.p1]), [['blur', false, 4], ['glow', true, 9]]);
  assert.deepEqual(stack[1], Object.assign({ type: 'glow', enabled: true, p1: 9, p2: 0, p3: 0, p4: 0, p5: 0, p6: 0, p7: 0, p8: 0 }, { keys: { p2: { keys: [
    { frame: 1, v: [0.25], curvePoints: [{ x: 0, y: 0 }, { x: 0.25, y: 0.156 }, { x: 0.5, y: 0.5 }, { x: 0.75, y: 0.844 }, { x: 1, y: 1 }], hOut: [0, 0], hIn: [0, 0] },
    { frame: 6, v: [0.5], curvePoints: [{ x: 0, y: 0 }, { x: 0.25, y: 0.09 }, { x: 0.5, y: 0.5 }, { x: 0.75, y: 0.91 }, { x: 1, y: 1 }], hOut: [0, 0], hIn: [0, 0] },
  ] } } }), 'the baseline key shape and ease curves');
  const again = Api.createRun(o.ports), fx = again.nemo.layer('A').effects();
  fx[0].remove(); assert.equal(again.nemo.layer('A').effects().length, 1);
  fx[0].remove();
  assert.deepEqual(await again.commit(), { ok: true, applied: 2, pending: 0 });
  assert.equal(row(o, 'a').effects, undefined, 'removing the last effect leaves no stack');
  const gone = Api.createRun(owner().ports), first = gone.nemo.layer('A').effects()[0];
  first.remove(); first.remove();
  assert.throws(() => first.type, (e) => e.code === 'refused' && /no effect at index 0/.test(e.message), 'a handle on a removed effect refuses, as the baseline did');
  assert.equal(gone.nemo.layer('A').effects().length, 0, 'removing an index that holds nothing does nothing');
});

test('a whole run is ONE undo group, however many compositing edits it sends', async () => {
  const o = owner(), run = Api.createRun(o.ports), n = run.nemo;
  n.layer('B').blendMode = 'darken'; n.layer('B').addEffect('blur').set('p1', 2); n.layer('C').matte = 'luma';
  const result = await run.commit();
  assert.deepEqual(result, { ok: true, applied: 4, pending: 0 });
  assert.equal(o.sent.length, 4); assert.deepEqual(o.groups, [4], 'the four history entries are recorded as one group');
});

test('bad input is refused at the call and sends nothing', async () => {
  const o = owner(), run = Api.createRun(o.ports), n = run.nemo, a = n.layer('A'), fx = a.effects()[0];
  refused(() => { a.blendMode = 'add'; }, /unknown blend mode "add" \(expected: normal, multiply/);
  refused(() => { a.matte = 'stencil'; }, /unknown matte "stencil" \(expected: none, alpha/);
  refused(() => a.addEffect('sparkle'), /unknown effect type "sparkle" \(expected: blur,/);
  refused(() => fx.key('p1', 2, 1, 'bouncy'), /unknown ease "bouncy" \(expected: linear, smooth, strong, easeIn, easeOut\)/);
  refused(() => fx.set('radius', 1), /an effect parameter is p1\.\.p8, got "radius"/);
  refused(() => fx.set('p1', 'big'), /effect parameter p1 takes a finite number/);
  refused(() => fx.key('p1', -1, 1), /frame -1 is before the composition/);
  const full = Api.createRun(owner({ layers: [{ layerUid: 'f', name: 'F', visible: true, effects: new Array(32).fill(BLUR) }] }).ports).nemo.layer('F');
  refused(() => full.addEffect('blur'), /at most 32 effects/);
  assert.equal(a.blendMode, 'overlay'); assert.equal(a.effects().length, 1);
  assert.deepEqual(await run.commit(), { ok: true, applied: 0, pending: 0 }); assert.deepEqual(o.sent, []);
});

test('an oversize stack, a missing native entry and the rows the op cannot serve stay typed unavailable', () => {
  const o = owner(), n = Api.createRun(o.ports).nemo;
  typed(() => n.layer('Big').effects(), 'sdk:nemo-script.Layer.effects', 'effects-oversize');
  typed(() => n.layer('Big').addEffect('blur'), 'sdk:nemo-script.Layer.addEffect', 'effects-oversize');
  const bare = Api.createRun(Object.assign({}, o.ports, { ops: {}, effects: undefined })).nemo, a = bare.layer('A');
  assert.equal(a.blendMode, 'overlay', 'reads need no write entry'); assert.equal(a.effects()[0].get('p1'), 4, 'a static value reads without the panel getter');
  assert.deepEqual(a.effects()[0].params(), [], 'no panel table: no parameter names, as the baseline answered');
  typed(() => { a.blendMode = 'screen'; }, 'sdk:nemo-script.Layer.blendMode', 'native-entry-absent');
  typed(() => { a.matte = 'luma'; }, 'sdk:nemo-script.Layer.matte', 'native-entry-absent');
  typed(() => a.effects()[0].set('p1', 1), 'sdk:nemo-script.Effect.set', 'native-entry-absent');
  typed(() => a.addEffect('blur'), 'sdk:nemo-script.Layer.addEffect', 'native-entry-absent');
  assert.equal(bare.help().includes('Layer.blendMode'), false); assert.equal(bare.help().includes('Effect.type'), true);
  const noTables = Api.createRun(Object.assign({}, o.ports, { effects: undefined })).nemo;
  typed(() => noTables.layer('A').addEffect('blur'), 'sdk:nemo-script.Layer.addEffect', 'native-entry-absent');
  assert.equal(noTables.help().includes('Layer.addEffect'), false); assert.equal(noTables.help().includes('Layer.blendMode'), true);
  const help = n.help();
  for (const m of ['Layer.blendMode', 'Layer.matte', 'Layer.effects', 'Layer.addEffect', 'Effect.type', 'Effect.enabled', 'Effect.params', 'Effect.get', 'Effect.set', 'Effect.key', 'Effect.keys', 'Effect.remove']) assert.ok(help.includes(m), m);
  assert.throws(() => n.layer('A').effects()[0].bogus, (e) => e.code === 'unavailable' && e.reason === 'undeclared');
  for (const r of Api.ROUTES.filter((x) => /Layer\.(blendMode|matte|effects|addEffect)$|\.Effect\./.test(x.row))) assert.deepEqual([r.kind, r.bound, r.write], ['operation', true, OP], r.row);
});

test('a refused native edit stops the drain, a replaced document sends nothing, and a stack edit reads the CURRENT stack', async () => {
  let o = owner({ refuse: (r) => r.payload.edit === 'matteMode' }), run = Api.createRun(o.ports);
  run.nemo.layer('B').blendMode = 'hue'; run.nemo.layer('B').matte = 'luma'; run.nemo.layer('A').blendMode = 'color';
  const stopped = await run.commit();
  assert.equal(stopped.ok, false); assert.equal(stopped.applied, 1); assert.equal(stopped.pending, 2); assert.equal(stopped.error, 'write-refused');
  assert.equal(row(o, 'b').blendMode, 'hue'); assert.equal(row(o, 'a').blendMode, 'overlay');
  o = owner(); run = Api.createRun(o.ports); run.nemo.layer('A').blendMode = 'hue';
  const before = o.pin; o.ports.info = () => Object.assign({}, before, { documentId: 'other' });
  assert.equal((await run.commit()).error, 'document-replaced'); assert.deepEqual(o.sent, []);
  o = owner(); run = Api.createRun(o.ports); run.nemo.layer('A').effects()[0].set('p1', 7);
  // Another run's edit of the SAME effect lands before this one drains: the step edits the stack the owner holds then.
  const other = Api.createRun(o.ports); other.nemo.layer('A').effects()[0].set('p2', 3); await other.commit();
  assert.deepEqual(await run.commit(), { ok: true, applied: 1, pending: 0 });
  assert.deepEqual(row(o, 'a').effects.map((e) => [e.type, e.p1, e.p2]), [['blur', 7, 3]], 'the queued change is applied to the stack the owner holds at drain');
});

test('an effect step written against an index whose stack moved before the drain is refused, never applied to another effect', async () => {
  const twoFx = () => [{ layerUid: 'a', name: 'A', visible: true, effects: [BLUR, Object.assign({}, BLUR, { type: 'glow', p1: 16 })] }];
  let o = owner({ layers: twoFx() }), run = Api.createRun(o.ports);
  run.nemo.layer('A').effects()[1].set('p1', 1);
  const first = Api.createRun(o.ports); first.nemo.layer('A').effects()[0].remove(); await first.commit(); // glow is now at 0, nothing at 1
  const sent = o.sent.length, r = await run.commit();
  assert.deepEqual(r, { ok: false, applied: 0, pending: 1, error: 'effect-moved' }); assert.equal(o.sent.length, sent, 'nothing is sent for the stale step');
  o = owner({ layers: twoFx() }); run = Api.createRun(o.ports); run.nemo.layer('A').effects()[0].remove();
  const swap = Api.createRun(o.ports); swap.nemo.layer('A').effects()[0].remove(); swap.nemo.layer('A').addEffect('blur'); await swap.commit(); // [glow, blur]
  assert.equal((await run.commit()).error, 'effect-moved', 'same length, a different effect at the index');
  assert.deepEqual(row(o, 'a').effects.map((e) => e.type), ['glow', 'blur']);
  o = owner({ layers: twoFx() }); run = Api.createRun(o.ports); run.nemo.layer('A').effects()[0].enabled = false;
  const grow = Api.createRun(o.ports); grow.nemo.layer('A').addEffect('grain'); await grow.commit();
  assert.equal((await run.commit()).error, 'effect-moved', 'a stack that grew meanwhile is not edited either');
});

test('matte writes are kept step by step: None then a mode clears the old source before the new pick (as two separate edits would)', async () => {
  const o = owner(), run = Api.createRun(o.ports), c = run.nemo.layer('C');
  c.matte = 'none'; c.matte = 'luma'; run.nemo.layer('B').blendMode = 'hue'; run.nemo.layer('B').blendMode = 'color';
  assert.deepEqual(await run.commit(), { ok: true, applied: 3, pending: 0 });
  assert.deepEqual(o.payloads().map((p) => [p.layerUid, p.edit, p.mode, p.source]), [['c', 'matteClear', undefined, undefined], ['c', 'matteMode', 'luma', 'big'], ['b', 'blend', 'color', undefined]]);
  assert.equal(row(o, 'c').matteSourceLayerUid, 'big', 'the old source was cleared; the pick froze the adjacent layer, as step by step');
});

test('values the native stack cannot store are refused at the call: nothing is sent and the run does not stop half applied', async () => {
  let o = owner(), run = Api.createRun(o.ports), a = run.nemo.layer('A');
  a.blendMode = 'screen';
  refused(() => a.effects()[0].set('p1', 2e9), /effect parameter p1 takes a number within ±1000000000 on a native document/);
  refused(() => a.effects()[0].key('p1', 3, -2e9), /within ±1000000000/);
  a.matte = 'luma';
  assert.equal(a.effects()[0].get('p1'), 4, 'the refused write left the local model untouched');
  assert.deepEqual(await run.commit(), { ok: true, applied: 2, pending: 0 });
  // A script keying one parameter on 20 frames: the key tracks pass the 2048-byte bound part way, refused at that call.
  o = owner();
  const r = await Api.execute(o.ports, 'var fx = nemo.layer("A").effects()[0]; for (var f = 0; f < 20; f++) fx.key("p1", f, f / 2); "done"');
  assert.equal(r.ok, false); assert.match(r.error, /the key tracks of this effect would exceed 2048 bytes/); assert.deepEqual(o.sent, [], 'nothing is sent');
  o = owner(); assert.equal((await Api.execute(o.ports, 'var fx = nemo.layer("A").effects()[0]; for (var f = 0; f < 6; f++) fx.key("p1", f, f / 2); "done"')).value, 'done');
  // A stack that would pass 3840 bytes: many effects, each with keys under its own bound.
  o = owner({ layers: [{ layerUid: 'k', name: 'K', visible: true }] }); run = Api.createRun(o.ports);
  const k = run.nemo.layer('K'); let added = 0, err = null;
  try { for (; added < 32; added++) { const e = k.addEffect('blur'); for (let f = 0; f < 6; f++) e.key('p1', f, 0.5); } } catch (e) { err = e; }
  assert.ok(err && /the effect stack would exceed 3840 bytes, the most a native layer stores/.test(err.message), err && err.message);
  assert.ok(added > 0 && added < 32);
  const result = await run.commit();
  assert.equal(result.ok, true); assert.ok(JSON.stringify(row(o, 'k').effects).length <= 3840, 'everything accepted at the call was stored');
});

test('the shared defaults table pads to p1..p8, reads a custom definition, and the write entry exists only over a native compositing owner', () => {
  assert.deepEqual(Defaults.forType('hqBloom', null), [0.55, 28, 1.4, 0.25, 0, 0, 0, 0]);
  assert.deepEqual(Defaults.forType('constructor', null), [0, 0, 0, 0, 0, 0, 0, 0], 'an unknown type gets zeros, never a prototype member');
  assert.deepEqual(Defaults.forType('custom:x', { params: [{ defaultValue: 3 }, { min: -1 }] }), [3, -1, 0, 0, 0, 0, 0, 0]);
  Defaults.forType('blur', null)[0] = 99; assert.equal(Defaults.forType('blur', null)[0], 8, 'each call returns a fresh array');
  assert.equal(typeof Writes.create({}, null).compositing, 'undefined');
  assert.equal(typeof Writes.create({ NemoNativeObjectLayerCompositing: { desktop: () => null } }, { info: () => ({}) }).compositing, 'undefined', 'no native compositing owner, no entry');
});
