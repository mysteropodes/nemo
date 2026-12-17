'use strict';
// #2354: the script/plugin rows of script-native-rows.js on a native document - Layer.expression/setExpression, Layer.markers/addMarker,
// Layer.enableTimeRemap/disableTimeRemap (the real component adapter, native-object-component.js), addPivot,
// Layer.select, selection.setLayers, selection.clear and camera.keys - and the rows that keep no native route. The real facade (script-native-api/-rows/-drain/-writes/
// -reads/-run) drives the real layer-row writes (native-layer-row-writes.js) with the real rig command and kind contract, and validates
// expression edits with the real transport adapter (native-application.js), against a fake owner that applies each accepted edit to
// immutable snapshots and answers the expression, range and camera key-page reads (the camera reads are checked by the real
// native-camera-contract.js). The row click (NemoNativeObjectProject.selectLayerUI) is a faithful fake of native-object-ui.js select:
// the row click makes the layer active and alone selected and empties the canvas stroke pick, Ctrl+click adds it.
// Expected values follow the baseline script API (nemo-script.js buildApi @origin/main) for the same calls, except where noted.
const test = require('node:test');
const assert = require('node:assert/strict');
globalThis.NemoNativeObjectLayerLifecycleIntent = require('../src/js/adapters/native-object-layer-lifecycle-intent.js');
const Api = require('../src/js/application/script-native-api.js');
const Run = require('../src/js/application/script-native-run.js');
const Writes = require('../src/js/application/script-native-writes.js');
const RowWrites = require('../src/js/adapters/native-layer-row-writes.js');
const Rig = require('../src/js/adapters/native-object-rig-contract.js');
const App = require('../src/js/adapters/native-application.js');
const Cam = require('../src/js/adapters/native-camera-contract.js');
const Component = require('../src/js/adapters/native-object-component.js');

const plain = (v) => JSON.parse(JSON.stringify(v));
const typed = (fn, row, reason) => assert.throws(fn, (e) => e.code === 'unavailable' && e.row === 'sdk:nemo-script.' + row && e.reason === reason);
const refused = (fn, pattern) => assert.throws(fn, (e) => e.code === 'refused' && pattern.test(e.message));
const SYNTAX = { kind: 'syntax', message: 'Unexpected token', line: 0 };

// A fake native owner. Layers A, B, C; A/position has an enabled expression, A/rotation a disabled one whose evaluation reports a
// syntax error; A carries two layer markers.
function owner(options = {}) {
  const sent = [], groups = [], hidden = {
    expr: { 'a\nposition': { enabled: true, code: 'wiggle(2, 10)' }, 'a\nrotation': { enabled: false, code: 'time *' } },
    diag: { 'a\nrotation': SYNTAX },
    markers: { a: [{ frame: 3, name: 'hit', color: '#ff0000' }, { frame: 7 }] },
    camera: options.camera || [], remap: {},
  };
  let depth = 3, frame = 2, made = 0;
  let pin = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 4, documentSnapshotId: 's4', fps: 24, canvasW: 320, canvasH: 180, totalFrames: 12,
    layers: [{ layerUid: 'a', name: 'A', visible: true, color: '#3366ff' }, { layerUid: 'b', name: 'B', visible: true }, { layerUid: 'c', name: 'Layer 1', visible: true, kind: 'component', componentId: 'cmp' }] };
  function publish(mutate) {
    const layers = pin.layers.map((l) => Object.assign({}, l));
    mutate(layers);
    pin = Object.assign({}, pin, { contentRevision: pin.contentRevision + 1, documentSnapshotId: 's' + (pin.contentRevision + 1), layers });
    depth += 1;
  }
  const rowOf = (layers, uid) => layers.find((l) => l.layerUid === uid);
  const answer = (request, ok, extra) => Object.assign({ apiVersion: 2, requestId: request.requestId, instanceId: pin.instanceId, documentId: pin.documentId, contentRevision: pin.contentRevision, ok }, extra);
  // The engine's expression intents (object_property_expression_edit.rs): new code starts disabled, disabling an absent one is a no-op.
  function expressionEdit(key, action) {
    const was = hidden.expr[key] || null;
    let next = was;
    if (action.kind === 'setExpression') next = { enabled: !!was && was.enabled, code: action.code };
    else if (action.kind === 'setExpressionEnabled') next = !was && !action.enabled ? null : { enabled: action.enabled, code: was ? was.code : '' };
    else if (action.kind === 'removeExpression') next = null;
    if (JSON.stringify(was) === JSON.stringify(next)) return false;
    if (next) hidden.expr[key] = next; else delete hidden.expr[key];
    delete hidden.diag[key];
    return true;
  }
  const session = { info: () => pin, isActive: () => true, blocksLegacy: () => true, requestId: (label) => label + '-' + (sent.length + 1),
    runResourceCommand: (action) => action({
      async dispatch(request) {
        sent.push(request);
        if (options.refuse && options.refuse(request)) return answer(request, false, { error: { code: 'unavailable' } });
        const p = request.payload, unchanged = { result: { applied: false, historyEntriesAdded: 0 } };
        // #2354: the engine's layer.marker.add (object_layer_marker_add.rs) and instance.set timeRemap (object_component_instance_remap.rs).
        if (p.command === 'object.layer.marker.add') {
          const list = hidden.markers[p.layerUid] || [], f = Math.min(p.frame, pin.totalFrames - 1);
          if (list.some((m) => m.frame === f)) return answer(request, true, unchanged);
          // The owner colours the marker with the layer's label, or DEFAULT_MARKER_COLOR without one.
          const color = rowOf(pin.layers, p.layerUid).color || '#e8b64c';
          hidden.markers[p.layerUid] = list.concat([p.name ? { frame: f, name: p.name, color } : { frame: f, color }]).sort((a, b) => a.frame - b.frame);
          publish(() => {});
          return answer(request, true, { result: { applied: true, historyEntriesAdded: 1 } });
        }
        if (p.command === 'object.component.instance.set') {
          if (rowOf(pin.layers, p.layerUid).kind !== 'component') return answer(request, false, { error: { code: 'not_found' } });
          const was = !!hidden.remap[p.layerUid];
          if (was === p.timeRemap) return answer(request, true, unchanged);
          if (p.timeRemap) hidden.remap[p.layerUid] = { atFrame: p.atFrame }; else delete hidden.remap[p.layerUid];
          publish(() => {});
          return answer(request, true, { result: { applied: true, historyEntriesAdded: 1 } });
        }
        if (p.command !== 'object.layer.kind.create') return answer(request, false, { error: { code: 'invalid_request' } });
        const uid = 'null-' + (++made);
        publish((layers) => { layers.push({ layerUid: uid, name: p.name, visible: true, kind: p.kind }); (p.children || []).forEach((u) => { rowOf(layers, u).parentLayerUid = uid; }); });
        return answer(request, true, { result: { applied: true, historyEntriesAdded: 1, layerUid: uid } });
      },
      async reconcile() {},
    }),
    // The stored scene camera (object_project_camera read keyPage): ordinal-numbered pages of at most `limit` keys.
    runResourceQuery: (action) => action({
      async dispatch(request) {
        sent.push({ operation: request.operation, payload: plain(request.payload) });
        const p = request.payload, keys = hidden.camera, items = keys.slice(p.selector.cursor, p.selector.cursor + p.selector.limit);
        const end = p.selector.cursor + items.length;
        return answer(request, true, { contentRevision: p.atRevision, result: { instanceId: pin.instanceId, documentId: pin.documentId, atRevision: p.atRevision,
          documentSnapshotId: p.documentSnapshotId, contextId: p.contextId, result: { kind: 'cameraKeyPage', keysPresent: keys.length > 0, keyCount: keys.length,
            cursor: p.selector.cursor, items: items.map((k, i) => Object.assign({ ordinal: p.selector.cursor + i + 1 }, k)), nextCursor: end < keys.length ? end : null } } });
      },
    }),
    async editProperty(payload, expected, isCurrent) {
      sent.push({ operation: 'command.document.object.property.edit', payload });
      App.validateRequest({ apiVersion: 2, requestId: 'r-1', instanceId: 'i', documentId: 'd', operation: 'command.document.object.property.edit', expectedRevision: expected.contentRevision, payload });
      if (!isCurrent() || expected.contentRevision !== pin.contentRevision) throw new Error('stale');
      const changed = expressionEdit(payload.target.layerUid + '\n' + payload.property, payload.action);
      if (changed) publish(() => {});
      return { applied: changed };
    },
    async readProperty(selector) {
      const v = selector.view, key = v.target.layerUid + '\n' + v.property, e = hidden.expr[key] || null;
      sent.push({ operation: 'query.document.object.property.read', view: plain(v) });
      if (v.kind === 'expressionSource') return { kind: 'expressionSource', property: v.property, expression: e && { enabled: e.enabled, code: e.code } };
      if (v.kind === 'expressionState') {
        return { kind: 'expressionState', frame: v.frame, expression: { present: !!e, enabled: !!e && e.enabled },
          evaluation: e ? { state: 'evaluated', diagnostic: hidden.diag[key] || null } : { state: 'unavailable', reason: 'not-evaluated' } };
      }
      throw new Error('unexpected view ' + v.kind);
    },
    async readLayerRange(uid, f, info) {
      sent.push({ operation: 'query.document.object.layer.timing', uid, frame: f });
      const range = { rawInPoint: 0, rawOutPoint: 11, inPoint: 0, outPoint: 11, hasCustomRange: false, hasTimeLink: false };
      // The engine's read (object_layer_range_snapshot.rs): the colour equal to the layer's label (or the default) is left out, none is null.
      const label = rowOf(info.layers, uid).color || '#e8b64c';
      if (hidden.markers[uid]) range.markers = hidden.markers[uid].map((m) => {
        const out = Object.assign({}, m);
        if (m.color === label) delete out.color; else if (!/^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(m.color || '')) out.color = null;
        return out;
      });
      return { kind: 'layerRange', atRevision: info.contentRevision, layerUid: uid, frame: f, range };
    },
    async readHistory() {
      if (options.beforeDrain) { const f = options.beforeDrain; options.beforeDrain = null; f(publish, hidden); }
      return { info: plain(pin), undoDepth: depth };
    },
  };
  const root = { NemoScriptNativeWrites: Writes, NemoNativeLayerRowWrites: RowWrites, NemoNativeObjectRigContract: Rig, NemoNativeApplicationAdapter: App,
    NemoNativeObjectComponent: options.noComponent ? undefined : Component,
    NemoScriptNativeGroups: { shared: { record: (before, g) => groups.push(g.steps) } },
    NemoNativeCameraContract: Cam, selectedPaths: [], _layerActiveExplicit: true, updateUI() { this.repainted = (this.repainted || 0) + 1; },
    state: { get currentFrame() { return frame; }, activeLayerIdx: 0 }, goToFrame: (f) => { frame = f; }, _layerSel: [0], showToast() {},
    SM: { t: (k) => (k === 'exprErrorSyntaxPrefix' ? 'Erreur de syntaxe : ' : k) } };
  root.NemoNativeObjectProject = { desktop: () => session };
  if (!options.noSelect) root.NemoNativeObjectProject.selectLayerUI = (host, index, mode, uid, info) => {
    if (info.layers[index].layerUid !== uid) return false;
    if (options.refuseSelect) return true; // consumed but not shown, as an unconfirmed native selection is
    sent.push({ operation: 'select', index, mode: mode ? mode.mode : null });
    if (mode && mode.mode === 'toggle') {
      const sel = host._layerSel.slice();
      if (sel.indexOf(host.state.activeLayerIdx) < 0) sel.push(host.state.activeLayerIdx);
      const at = sel.indexOf(index);
      if (at >= 0) sel.splice(at, 1); else sel.push(index);
      host._layerSel = sel;
    } else host._layerSel = [index];
    host.state.activeLayerIdx = index; host.selectedPaths = []; host._layerActiveExplicit = true;
    return true;
  };
  if (options.noCamera) delete root.NemoNativeCameraContract;
  if (options.noRig) delete root.NemoNativeObjectRigContract;
  if (options.noApp) delete root.NemoNativeApplicationAdapter;
  const ports = Run.portsOf(root);
  return { ports, root, sent, groups, hidden, get pin() { return pin; }, setFrame: (f) => { frame = f; },
    writes: () => sent.filter((r) => !/^query\./.test(r.operation)) };
}
async function script(o, source) {
  const r = await Api.execute(o.ports, source);
  assert.equal(r.ok, true, r.error);
  return { value: r.value, committed: await r.committed };
}

test('expression reads the pinned source with its error at the playhead, as the baseline {code, enabled, error}', async () => {
  const o = owner();
  const { value } = await script(o, 'var a = nemo.layer("A"); [a.expression("position"), a.expression("rotation"), a.expression("scale"), nemo.layer("B").expression("opacity")]');
  assert.deepEqual(value, [
    { code: 'wiggle(2, 10)', enabled: true, error: null },
    { code: 'time *', enabled: false, error: 'Erreur de syntaxe : Unexpected token' },
    null, null,
  ]);
  assert.ok(o.sent.some((r) => r.view && r.view.kind === 'expressionState' && r.view.frame === 2), 'the error is the evaluation at the playhead');
  assert.deepEqual(o.writes(), [], 'reading sends no write');
});

test('setExpression is the editor\'s code then enable edits, read back by the script, one undo group; ""/null removes', async () => {
  const o = owner();
  const { value, committed } = await script(o, [
    'var a = nemo.layer("A"), b = nemo.layer("B");',
    'b.setExpression("opacity", "50 + 10");',
    'var mid = b.expression("opacity");',
    'a.setExpression("rotation", "time * 30", true);',
    'a.setExpression("position", "");',
    'b.setExpression("scale", "[100, 100]", false);',
    '[mid, b.expression("opacity"), a.expression("rotation"), a.expression("position"), b.expression("scale"), a.setExpression("anchor", null) === a]',
  ].join('\n'));
  assert.deepEqual(value, [
    { code: '50 + 10', enabled: true, error: null }, { code: '50 + 10', enabled: true, error: null },
    { code: 'time * 30', enabled: true, error: null }, null, { code: '[100, 100]', enabled: false, error: null }, true,
  ], 'the script reads its own writes back, as the baseline did (a write clears the error)');
  assert.deepEqual(o.writes().map((r) => [r.payload.target.layerUid, r.payload.property, r.payload.action]), [
    ['b', 'opacity', { kind: 'setExpression', code: '50 + 10' }], ['b', 'opacity', { kind: 'setExpressionEnabled', enabled: true }],
    ['a', 'rotation', { kind: 'setExpression', code: 'time * 30' }], ['a', 'rotation', { kind: 'setExpressionEnabled', enabled: true }],
    ['a', 'position', { kind: 'removeExpression' }],
    ['b', 'scale', { kind: 'setExpression', code: '[100, 100]' }], ['b', 'scale', { kind: 'setExpressionEnabled', enabled: false }],
    ['a', 'anchor', { kind: 'removeExpression' }],
  ], 'every write is one object.property.edit with no frame, in order');
  assert.deepEqual(committed, { ok: true, applied: 6, pending: 0 }, 'unchanged edits (disable a new one, remove an absent one) are skipped');
  assert.deepEqual(o.groups, [6], 'the run is one undo group');
  assert.deepEqual(o.hidden.expr, { 'a\nrotation': { enabled: true, code: 'time * 30' }, 'b\nopacity': { enabled: true, code: '50 + 10' }, 'b\nscale': { enabled: false, code: '[100, 100]' } });
  const again = await script(o, 'nemo.layer("B").expression("opacity")');
  assert.deepEqual(again.value, { code: '50 + 10', enabled: true, error: null }, 'the next run reads the stored expression');
});

test('setExpression refuses at the call what the native request cannot carry; queue and local model untouched', () => {
  const o = owner(), run = Api.createRun(o.ports), b = run.nemo.layer('B');
  b.setExpression('rotation', 'x'.repeat(3000));
  refused(() => b.setExpression('opacity', 'x'.repeat(4000)), /too long for a native document \(one edit request holds at most 4096 bytes\)/);
  refused(() => b.setExpression('opacity', 'é'.repeat(1900)), /too long/);
  refused(() => b.setExpression('colour', '1'), /unknown property "colour"/);
  refused(() => b.expression('colour'), /unknown property "colour"/);
  typed(() => b.setExpression('timeRemap', '1'), 'Layer.setExpression', 'no-native-time-remap');
  assert.deepEqual(run.nemo.log(), []);
  return run.commit().then((c) => {
    assert.deepEqual(c, { ok: true, applied: 2, pending: 0 }, 'only the accepted write (code, then enable) was queued');
    assert.equal(o.hidden.expr['b\nopacity'], undefined);
  });
});

test('without the session writer or the request validator setExpression is unavailable at the call', () => {
  typed(() => Api.createRun(owner({ noApp: true }).ports).nemo.layer('A').setExpression('position', '1'), 'Layer.setExpression', 'native-entry-absent');
  const lean = Object.assign({}, owner().ports, { ops: {}, reads: {} });
  typed(() => Api.createRun(lean).nemo.layer('A').setExpression('position', '1'), 'Layer.setExpression', 'native-entry-absent');
  typed(() => Api.createRun(lean).nemo.layer('A').expression('position'), 'Layer.expression', 'native-entry-absent');
  assert.ok(!Api.createRun(lean).nemo.help().includes('Layer.setExpression'));
  assert.ok(Api.createRun(owner().ports).nemo.help().includes('Layer.setExpression'));
});

test('markers reads the layer\'s stored markers from the range read, each with its stored colour (null without one)', async () => {
  const o = owner();
  const { value } = await script(o, '[nemo.layer("A").markers(), nemo.layer("B").markers(), nemo.markers.list === undefined]');
  assert.deepEqual(value, [[{ frame: 3, name: 'hit', color: '#ff0000' }, { frame: 7, name: '', color: null }], [], false]);
  typed(() => Api.createRun(o.ports).nemo.layer('A').markers(), 'Layer.markers', 'not-prefetched');
  // A marker in the layer's label rides the read without its colour, and reads back in that label; the default under a label does not.
  const o2 = owner();
  o2.hidden.markers.a = [{ frame: 1, color: '#3366ff' }, { frame: 2, name: 'old', color: '#e8b64c' }];
  o2.hidden.markers.b = [{ frame: 4, color: '#e8b64c' }];
  const read = await script(o2, '[nemo.layer("A").markers(), nemo.layer("B").markers()]');
  assert.deepEqual(read.value, [[{ frame: 1, name: '', color: '#3366ff' }, { frame: 2, name: 'old', color: '#e8b64c' }], [{ frame: 4, name: '', color: '#e8b64c' }]]);
});

test('markers refuses a list the range read may have cut at its 1024-byte budget, rather than returning it shortened', async () => {
  // The engine's within_budget (object_layer_range_snapshot.rs): entries in frame order while their JSON (+1 byte each) fits 1024 bytes.
  const cut = (list) => { let bytes = 0; return list.filter((m) => (bytes += JSON.stringify(m).length + 1) <= 1024); };
  const many = Array.from({ length: 60 }, (_, i) => ({ frame: i, name: 'marker number ' + i }));
  const o = owner();
  o.hidden.markers.a = cut(many);
  assert.ok(o.hidden.markers.a.length < 60, 'the fixture list is really cut');
  const r = await Api.execute(o.ports, 'nemo.layer("A").markers()');
  assert.equal(r.ok, false);
  assert.equal(r.code, 'unavailable'); assert.match(r.error, /read-markers-truncated/);
  const o2 = owner();
  o2.hidden.markers.a = cut(many.slice(0, 15));
  assert.equal(o2.hidden.markers.a.length, 15, 'fifteen short markers fit');
  assert.equal((await script(o2, 'nemo.layer("A").markers().length')).value, 15, 'a list with room for any further entry is complete');
  const o3 = owner();
  o3.hidden.markers.a = cut(many.slice(0, 24));
  assert.equal(o3.hidden.markers.a.length, 24, 'not cut, but too close to the budget to tell');
  assert.match((await Api.execute(o3.ports, 'nemo.layer("A").markers()')).error, /read-markers-truncated/, 'a list the read cannot prove complete is refused');
  // The entries carry their colour, so the largest entry that may have been cut includes an 8-digit one: a list of 781 to 801 bytes
  // (room for a 222-byte entry without colour, not for a 242-byte one with it) cannot be proved complete either.
  const used = (list) => list.reduce((n, m) => n + JSON.stringify(m).length + 1, 0);
  const coloured = Array.from({ length: 17 }, (_, i) => ({ frame: i, name: 'm' + i, color: '#e8b64c' }));
  const tail = Array.from({ length: 32 }, (_, n) => coloured.concat([{ frame: 30, name: 'x'.repeat(n + 1), color: '#e8b64c' }])).find((l) => used(l) > 781 && used(l) <= 801);
  assert.ok(tail, 'the fixture lands between the two limits');
  // The read prints at most 64 markers, so a list of 64 may have been cut as well; 63 cannot have been.
  const short = (n) => Array.from({ length: n }, (_, i) => ({ frame: i % 12, color: '#3366ff' }));
  const o5 = owner(); o5.hidden.markers.a = short(64);
  assert.match((await Api.execute(o5.ports, 'nemo.layer("A").markers()')).error, /read-markers-truncated/);
  const o6 = owner(); o6.hidden.markers.a = short(63);
  assert.equal((await script(o6, 'nemo.layer("A").markers().length')).value, 63);
  const o4 = owner();
  o4.hidden.markers.a = tail;
  assert.match((await Api.execute(o4.ports, 'nemo.layer("A").markers()')).error, /read-markers-truncated/);
});

test('addPivot is ONE layer.kind.create kind null that adopts the selection at the playhead and is then selected', async () => {
  const o = owner();
  o.root._layerSel = [0, 2];
  const { value, committed } = await script(o, 'var p = nemo.addPivot(); var q = nemo.addPivot("Rig"); [p.name, nemo.layer("A").parent.name, q.name, q.parent, nemo.selection.layers().map(function (l) { return l.name; })]');
  assert.deepEqual(value, ['Null 2', 'Null 2', 'Rig', null, ['Rig']], 'named after the first free Layer number; the script reads the adoption back');
  assert.deepEqual(o.writes().filter((r) => r.payload).map((r) => r.payload), [
    { command: 'object.layer.kind.create', kind: 'null', name: 'Null 2', frame: 2, children: ['a', 'c'] },
    { command: 'object.layer.kind.create', kind: 'null', name: 'Rig', frame: 2, children: ['null-1'] },
  ], 'the second Null adopts the first one, selected by then, as the baseline\'s _layerSel did');
  assert.deepEqual(committed, { ok: true, applied: 4, pending: 0 });
  assert.deepEqual(o.groups, [2], 'two history entries, one undo group (selection adds none)');
  assert.deepEqual(o.pin.layers.map((l) => [l.name, l.parentLayerUid || null]), [['A', 'null-1'], ['B', null], ['Layer 1', 'null-1'], ['Null 2', 'null-2'], ['Rig', null]]);
  assert.equal(o.root.state.activeLayerIdx, 4); assert.deepEqual(o.root._layerSel, [4]);
});

test('addPivot refuses a name the kind contract refuses, at the call, and is unavailable without its entry', () => {
  const o = owner(), run = Api.createRun(o.ports);
  refused(() => run.nemo.addPivot('n'.repeat(300)), /a Null layer cannot be created natively/);
  assert.equal(run.nemo.addPivot(0).name, 'Null 2', 'a falsy name keeps the default, as the baseline\'s if (name) did');
  assert.equal(run.nemo.addPivot(false).name, 'Null 2', 'the default counts free "Layer N" names only, as the baseline nextLayerName did');
  assert.equal(run.nemo.layerCount, 5, 'the refused one added nothing locally');
  o.setFrame(-1);
  refused(() => run.nemo.addPivot('x'), /before the composition/);
  typed(() => Api.createRun(owner({ noRig: true }).ports).nemo.addPivot('x'), 'addPivot', 'native-entry-absent');
  return run.commit().then((c) => assert.deepEqual(c, { ok: true, applied: 4, pending: 0 }, 'the two accepted Nulls and their selection'));
});

test('select and setLayers are the row click, drained in order after the layer they name exists; setLayers keeps the first, as the baseline', async () => {
  const o = owner();
  o.root._layerSel = [];
  const { value, committed } = await script(o, [
    'var made = nemo.addPivot("P");',
    'nemo.layer("B").select();',
    'var one = nemo.selection.layers().map(function (l) { return l.name; });',
    'nemo.selection.setLayers([made, nemo.layer("A")]);',
    '[one, nemo.selection.layers().map(function (l) { return l.name; })]',
  ].join('\n'));
  // The baseline setLayers stored [P, A], then setActiveLayer(P) reset _layerSel to [P] (nemo-script.js + timeline.js @origin/main).
  assert.deepEqual(value, [['B'], ['P']], 'the script reads its own pick back');
  assert.deepEqual(committed, { ok: true, applied: 4, pending: 0 });
  assert.deepEqual(o.writes().map((r) => r.payload ? r.payload.command : [r.operation, r.index, r.mode]), [
    'object.layer.kind.create', ['select', 3, null], ['select', 1, null], ['select', 3, null],
  ], 'the pick of the new Null waits for the owner to mint it');
  assert.equal(o.root.state.activeLayerIdx, 3); assert.deepEqual(o.root._layerSel, [3]);
  assert.deepEqual(o.groups, [1], 'a selection adds no history entry');
  const o2 = owner();
  o2.root._layerSel = [1]; o2.root.state.activeLayerIdx = 1;
  const r2 = await script(o2, 'nemo.layer("B").select(); nemo.selection.layers().length');
  assert.deepEqual([r2.value, r2.committed], [1, { ok: true, applied: 0, pending: 0 }], 'a pick the editor already shows is not sent again');
  assert.deepEqual(o2.writes(), []);
  const o3 = owner({ refuseSelect: true });
  const r3 = await script(o3, 'nemo.layer("B").select(); nemo.layer("A").setExpression("scale", "1");');
  assert.deepEqual(r3.committed, { ok: false, applied: 0, pending: 3, error: 'write-unconfirmed' }, 'a click the editor did not show stops the drain');
});

test('selection: an empty pick and a non-layer are refused; without the row click the writes are unavailable', () => {
  const o = owner(), n = Api.createRun(o.ports).nemo;
  o.root._layerSel = []; o.root.state.activeLayerIdx = 2;
  assert.deepEqual(Api.createRun(o.ports).nemo.selection.layers().map((l) => l.name), ['Layer 1'], 'an empty selection reads the active layer, as the baseline');
  typed(() => n.selection.setLayers([]), 'selection.setLayers', 'no-native-selection-clear');
  refused(() => n.selection.setLayers(['A']), /setLayers takes layers of this document/);
  refused(() => n.selection.setLayers('A'), /takes an array of layers/);
  typed(() => n.selection.strokes(), 'selection.strokes', 'no-native-stroke-selection');
  const bare = Api.createRun(owner({ noSelect: true }).ports).nemo;
  typed(() => bare.layer('A').select(), 'Layer.select', 'native-entry-absent');
  typed(() => bare.selection.clear(), 'selection.clear', 'native-entry-absent');
  assert.equal(bare.addPivot('P').name, 'P', 'addPivot still works; it just does not move the selection');
});

test('a step whose layer is gone by the drain stops it; nothing after it is sent', async () => {
  const o = owner({ beforeDrain: (publish) => publish((layers) => { layers.splice(1, 1); }) });
  const { committed } = await script(o, 'nemo.layer("B").setExpression("opacity", "1"); nemo.layer("A").select();');
  assert.deepEqual(committed, { ok: false, applied: 0, pending: 3, error: 'layer-gone' });
  assert.deepEqual(o.writes(), []);
});

test('the rows with no native route keep their typed refusal with their own reason', () => {
  const n = Api.createRun(owner().ports).nemo, a = n.layer('A');
  typed(() => a.mergeWith([n.layer('B')]), 'Layer.mergeWith', 'no-native-layer-merge');
  typed(() => { a.motionBlur = true; }, 'Layer.motionBlur', 'no-native-motion-blur');
  typed(() => a.strokeProfile('taper-both'), 'Layer.strokeProfile', 'no-native-stroke-profile');
  typed(() => a.strokes(), 'Layer.strokes', 'no-native-stroke-read');
  const unbound = Api.ROUTES.filter((r) => !r.bound).map((r) => r.row.replace('sdk:nemo-script.', '')).sort();
  assert.deepEqual(unbound, ['Layer.mergeWith', 'Layer.motionBlur', 'Layer.strokeProfile', 'Layer.strokes', 'selection.strokes']);
});

test('addMarker is the baseline addLayerMarker: one layer.marker.add each, read back by markers(), a taken frame left alone', async () => {
  const o = owner();
  const { value, committed } = await script(o, [
    'var a = nemo.layer("A"); a.addMarker(5, "kick"); a.addMarker(); a.addMarker(99, "end"); a.addMarker(-4); a.addMarker(3, "dup");',
    '[a.markers(), nemo.layer("B").addMarker(4.7, 12) === nemo.layer("B")]'].join(' '));
  // The playhead is frame 2; 99 clamps to the last frame (11) and -4 to 0; frame 3 already holds "hit"; 4.7 | 0 is 4 and 12 is named "12".
  // This run's own markers read back in the layer's label, as the owner stores them; the stored ones keep their own colour.
  assert.deepEqual(value, [[{ frame: 0, name: '', color: '#3366ff' }, { frame: 2, name: '', color: '#3366ff' }, { frame: 3, name: 'hit', color: '#ff0000' },
    { frame: 5, name: 'kick', color: '#3366ff' }, { frame: 7, name: '', color: null }, { frame: 11, name: 'end', color: '#3366ff' }], false]);
  const sent = o.writes().map((r) => r.payload);
  assert.deepEqual(sent, [
    { command: 'object.layer.marker.add', layerUid: 'a', frame: 5, name: 'kick' }, { command: 'object.layer.marker.add', layerUid: 'a', frame: 2 },
    { command: 'object.layer.marker.add', layerUid: 'a', frame: 11, name: 'end' }, { command: 'object.layer.marker.add', layerUid: 'a', frame: 0 },
    { command: 'object.layer.marker.add', layerUid: 'a', frame: 3, name: 'dup' }, { command: 'object.layer.marker.add', layerUid: 'b', frame: 4, name: '12' }]);
  assert.ok(o.writes().every((r) => r.operation === 'command.document.object.layer.marker.add'));
  assert.deepEqual(committed, { ok: true, applied: 5, pending: 0 }, 'the owner left the taken frame 3 unchanged: skipped, not counted');
  assert.deepEqual(o.groups, [5], 'five history entries, one undo group');
  assert.deepEqual(o.hidden.markers.a.map((m) => m.frame), [0, 2, 3, 5, 7, 11]);
  assert.deepEqual(o.hidden.markers.b, [{ frame: 4, name: '12', color: '#e8b64c' }]);
});

test('addMarker refuses a name the native document cannot hold and is unavailable without its native entry', () => {
  const a = Api.createRun(owner().ports).nemo.layer('A');
  refused(() => a.addMarker(1, 'x'.repeat(1025)), /at most 1024 bytes/);
  a.addMarker(1, '\u00e9'.repeat(512));
  const lean = Object.assign({}, owner().ports, { ops: {} });
  typed(() => Api.createRun(lean).nemo.layer('A').addMarker(4, 'x'), 'Layer.addMarker', 'native-entry-absent');
  assert.ok(!Api.createRun(lean).nemo.help().includes('Layer.addMarker'));
  assert.ok(Api.createRun(owner().ports).nemo.help().includes('Layer.addMarker'));
});

test('a marker the owner refuses stops the drain as write-refused; nothing after it is sent', async () => {
  const o = owner({ refuse: (r) => r.payload.command === 'object.layer.marker.add' });
  const { committed } = await script(o, 'nemo.layer("A").addMarker(4, "x"); nemo.layer("B").addMarker(5);');
  assert.deepEqual(committed, { ok: false, applied: 0, pending: 2, error: 'write-refused' });
  assert.equal(o.writes().length, 1);
});

test('enable/disableTimeRemap are the instance playback write on a component layer; other layers as the baseline', async () => {
  const o = owner();
  const { committed } = await script(o, 'var c = nemo.layer("Layer 1"); c.enableTimeRemap(); c.enableTimeRemap(); nemo.layer("A").disableTimeRemap();');
  assert.deepEqual(o.writes().map((r) => [r.operation, r.payload]), [
    ['command.document.object.component.instance.set', { command: 'object.component.instance.set', layerUid: 'c', timeRemap: true, atFrame: 2 }],
    ['command.document.object.component.instance.set', { command: 'object.component.instance.set', layerUid: 'c', timeRemap: true, atFrame: 2 }]]);
  assert.deepEqual(committed, { ok: true, applied: 1, pending: 0 }, 'the second enable is the owner\'s unchanged no-op; a plain layer\'s disable sends nothing');
  assert.deepEqual(o.groups, [1]);
  assert.deepEqual(o.hidden.remap, { c: { atFrame: 2 } }, 'the owner seeds the keys from the in and out points at the playhead');
  const off = await script(o, 'nemo.layer("Layer 1").disableTimeRemap(); nemo.layer("Layer 1").disableTimeRemap();');
  assert.deepEqual(off.committed, { ok: true, applied: 1, pending: 0 });
  assert.deepEqual(o.hidden.remap, {});
  assert.deepEqual(o.writes().slice(2).map((r) => r.payload), [{ command: 'object.component.instance.set', layerUid: 'c', timeRemap: false },
    { command: 'object.component.instance.set', layerUid: 'c', timeRemap: false }]);
});

test('enableTimeRemap refuses a layer that is not a component, and both are unavailable without the component adapter', () => {
  const n = Api.createRun(owner().ports).nemo;
  refused(() => n.layer('A').enableTimeRemap(), /component layers only/);
  typed(() => n.addPivot('P').enableTimeRemap(), 'Layer.enableTimeRemap', 'pending-layer');
  const bare = Api.createRun(owner({ noComponent: true }).ports).nemo;
  typed(() => bare.layer('Layer 1').enableTimeRemap(), 'Layer.enableTimeRemap', 'native-entry-absent');
  typed(() => bare.layer('Layer 1').disableTimeRemap(), 'Layer.disableTimeRemap', 'native-entry-absent');
});

test('selection.clear is the active row click: the stroke pick goes, the active layer stays, addPivot then adopts nothing', async () => {
  const o = owner();
  o.root._layerSel = [0, 2]; o.root.state.activeLayerIdx = 2; o.root.selectedPaths = [{ data: { strokeId: 's1' } }, { data: { strokeId: 's2' } }];
  const { value, committed } = await script(o, [
    'var before = nemo.selection.layers().map(function (l) { return l.name; });',
    'nemo.selection.clear();',
    'var after = nemo.selection.layers().map(function (l) { return l.name; });',
    'var p = nemo.addPivot("P");',
    '[before, after, p.parent, nemo.selection.clear() === nemo.selection, nemo.selection.layers().map(function (l) { return l.name; })]',
  ].join('\n'));
  // The baseline clear() emptied selectedPaths and _layerSel; selection.layers() then read [activeLayerIdx], and addNullLayer adopted
  // nothing; addPivot selected the new Null, which a second clear() keeps as the active layer (nemo-script.js @origin/main).
  assert.deepEqual(value, [['A', 'Layer 1'], ['Layer 1'], null, true, ['P']]);
  assert.deepEqual(o.writes().map((r) => r.payload ? [r.payload.command, r.payload.children || []] : [r.operation, r.index]), [
    ['select', 2], ['object.layer.kind.create', []], ['select', 3], ['select', 3],
  ], 'each clear is the row click on the layer active at that step');
  assert.deepEqual(committed, { ok: true, applied: 4, pending: 0 });
  assert.deepEqual(o.groups, [1], 'the Null is the only history entry');
  assert.deepEqual([o.root.state.activeLayerIdx, o.root._layerSel, o.root.selectedPaths, o.root._layerActiveExplicit], [3, [3], [], false],
    'the canvas pick is empty and the layer is no longer an explicit row choice, as the baseline clearSel left it');
  assert.ok(o.root.repainted >= 1, 'the editor repaints after the flag changes');
});

test('selection.clear stops the drain when the editor does not show it, and is unavailable without the row click', async () => {
  const o = owner({ refuseSelect: true });
  o.root.selectedPaths = [{ data: { strokeId: 's1' } }];
  const r = await script(o, 'nemo.selection.clear(); nemo.layer("A").setExpression("scale", "1");');
  assert.deepEqual(r.committed, { ok: false, applied: 0, pending: 3, error: 'write-unconfirmed' });
  assert.equal(o.root.selectedPaths.length, 1, 'nothing else was touched');
  const lean = Object.assign({}, owner().ports, { ops: {} });
  typed(() => Api.createRun(lean).nemo.selection.clear(), 'selection.clear', 'native-entry-absent');
  assert.ok(!Api.createRun(lean).nemo.help().includes('selection.clear'));
  assert.ok(Api.createRun(owner().ports).nemo.help().includes('selection.clear'));
});

test('camera.keys reads every key page of the stored scene camera, in the baseline {frame, x, y, zoom, rot} shape', async () => {
  const stored = Array.from({ length: 20 }, (_, i) => ({ frame: i * 2, x: 100 + i, y: 50 - i, w: 320 + i, rot: i / 10, hOut: [0, 0], hIn: [0, 0], ease: [0.42, 0, 0.58, 1] }));
  delete stored[3].rot;
  const o = owner({ camera: stored });
  const { value, committed } = await script(o, 'var k = nemo.camera.keys(); [k.length, k[0], k[3], k[19], "zoom" in k[0]]');
  // The baseline mapped state.cameraKeys to {frame, x, y, zoom: k.zoom, rot: k.rot}; a stored key has w and no zoom (camera.js).
  assert.deepEqual(value, [20, { frame: 0, x: 100, y: 50, zoom: undefined, rot: 0 }, { frame: 6, x: 103, y: 47, zoom: undefined, rot: undefined },
    { frame: 38, x: 119, y: 31, zoom: undefined, rot: 1.9 }, true]);
  const pages = o.sent.filter((r) => r.operation === Cam.READ).map((r) => [r.payload.contextId, r.payload.selector]);
  assert.deepEqual(pages, [['scene-root', { kind: 'keyPage', cursor: 0, limit: 16 }], ['scene-root', { kind: 'keyPage', cursor: 16, limit: 16 }]]);
  assert.deepEqual([o.writes(), committed], [[], { ok: true, applied: 0, pending: 0 }], 'reading writes nothing');
  assert.deepEqual((await script(owner(), 'nemo.camera.keys()')).value, [], 'no camera reads as no keys, as the baseline did');
  assert.ok(Api.createRun(o.ports).nemo.help().includes('camera.keys'));
});

test('camera.keys is refused inside an entered component and without the camera read', async () => {
  const o = owner({ camera: [{ frame: 0, x: 1, y: 2, w: 3, rot: 0 }] });
  o.root.NemoNativeComponentContext = { presented: (root) => root === o.root };
  const r = await Api.execute(o.ports, 'nemo.camera.keys()');
  assert.equal(r.ok, false); assert.equal(r.code, 'unavailable'); assert.match(r.error, /read-component-entered/);
  assert.equal(o.sent.filter((s) => s.operation === Cam.READ).length, 0, 'the scene camera is not read for a component');
  const bare = owner({ noCamera: true });
  typed(() => Api.createRun(bare.ports).nemo.camera.keys(), 'camera.keys', 'native-entry-absent');
  assert.ok(!Api.createRun(bare.ports).nemo.help().includes('camera.keys'));
  typed(() => Api.createRun(o.ports).nemo.camera.keys(), 'camera.keys', 'not-prefetched');
});
