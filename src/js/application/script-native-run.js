/* Native script runner (CS8-SDK #2354, read increment).
 * Owner: Ilya/Claude clean-slate session. Fixture: tests/script-native-reads.test.cjs, tests/script-runner-native.test.cjs.
 * The desktop SMScript.run: one run over the active native object session, or a refusal. A script that cannot ask for a
 * track, key or timing read runs once and returns its result synchronously. One that can (script-native-reads.js needs())
 * runs in rounds over a pinned read cache - quiet passes collect the reads, the declared queries fetch them, the last pass
 * is the real one - and returns a Promise of the same result shape. A script therefore runs more than once before it takes
 * effect; its reads are deterministic and its writes and presentation calls happen only in the last pass.
 * A script that returns a thenable is awaited before the drain (its late writes join the run; a rejection sends nothing); the result is then a Promise.
 * make(ports, opts) is script-native-api.js createRun, injected so the runner does not depend on the API module.
 */
(function (root, factory) {
  var api = factory(typeof module === 'object' && module.exports ? require('./script-native-reads.js') : root.NemoScriptNativeReads);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoScriptNativeRun = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Reads) {
  'use strict';
  var REFUSED = 'Scripts run on an open native document only.', PIN = ['instanceId', 'documentId', 'lifecycleGeneration', 'contentRevision', 'documentSnapshotId'];
  // Shadowing is hygiene for ordinary scripts, not isolation (see script-native-api.js).
  var SHADOWED = ['state', 'SM', 'SMScript', 'SMMotion', 'NemoNativeObjectProject', 'window', 'globalThis', 'self'];
  // Every member a script can reach is declared (script-native-api.js wraps each object it hands out); anything else throws rather than
  // reading undefined. Hygiene like the shadowing above, not isolation.
  var INERT = { then: 1, toJSON: 1, constructor: 1, valueOf: 1, toString: 1 };
  function undeclared(label, key) {
    var e = new Error('nemo: ' + label + String(key) + ' is not part of the native script API'); e.code = 'unavailable'; e.reason = 'undeclared'; return e;
  }
  function guard(target, label) {
    if (typeof Proxy !== 'function') return target;
    return new Proxy(target, {
      get: function (t, key, receiver) {
        if (typeof key === 'symbol' || key in t || INERT[key]) return Reflect.get(t, key, receiver);
        throw undeclared(label, key);
      },
      set: function (t, key, value, receiver) {
        if (typeof key === 'symbol' || key in t) return Reflect.set(t, key, value, receiver);
        throw undeclared(label, key);
      },
    });
  }
  function compile() { return Function.apply(null, ['nemo', '__src'].concat(SHADOWED, ['"use strict";\nreturn eval(__src);'])); }
  function compileBody(source) { return Function.apply(null, ['nemo'].concat(SHADOWED, ['"use strict";\n' + source])); }
  function session(root) {
    var project = root.NemoNativeObjectProject, s = project && typeof project.desktop === 'function' && project.desktop(root);
    return s && s.blocksLegacy() && s.isActive() ? s : null;
  }
  // The desktop dispatch predicate shared with nemo-script.js: a Tauri host, or an open native document.
  function owns(root) { return !!(root.__TAURI__ && root.__TAURI__.core) || !!session(root); }
  function portsFor(root, s) {
    var sm = root.SM || {}, entry = function (name) { return function (index) { return typeof sm[name] === 'function' ? sm[name](index) : false; }; };
    var reads = {};
    if (typeof s.readProperty === 'function') reads.property = function (view) {
      var pin = s.info();
      return s.readProperty({ instanceId: pin.instanceId, documentId: pin.documentId, atRevision: pin.contentRevision, documentSnapshotId: pin.documentSnapshotId, view: view });
    };
    if (typeof s.readLayerCells === 'function') reads.cells = function (uid) { return s.readLayerCells(uid, s.info()); };
    // The layer's resolved range at a frame (view 'range'), and the Motion rows the owner lists for it (property metadata pages).
    if (typeof s.readLayerRange === 'function') reads.range = function (uid, frame) { return s.readLayerRange(uid, frame, s.info()); };
    if (typeof s.readPropertyMetadata === 'function') reads.metadata = function (view) {
      var pin = s.info();
      return s.readPropertyMetadata({ instanceId: pin.instanceId, documentId: pin.documentId, atRevision: pin.contentRevision, documentSnapshotId: pin.documentSnapshotId, view: view });
    };
    // One page of the stored scene camera keys (the camera panel's keyPage read). Inside an entered component the baseline read that
    // component's camera instead, so the scene read refuses there.
    var Cam = root.NemoNativeCameraContract;
    if (Cam && typeof s.runResourceQuery === 'function' && typeof s.requestId === 'function') reads.camera = function (cursor) {
      var inside = root.NemoNativeComponentContext, pin = s.info();
      if (inside && typeof inside.presented === 'function' && inside.presented(root)) {
        return Promise.reject(Object.assign(new Error('a component is entered'), { code: 'component-entered' }));
      }
      return s.runResourceQuery(async function (context) {
        var request = { apiVersion: 2, requestId: s.requestId('script-camera-keys'), instanceId: pin.instanceId, documentId: pin.documentId, operation: Cam.READ,
          payload: { atRevision: pin.contentRevision, documentSnapshotId: pin.documentSnapshotId, contextId: 'scene-root', selector: { kind: 'keyPage', cursor: cursor, limit: 16 } } };
        Cam.payload(request.operation, request.payload);
        var reply = await context.dispatch(request);
        if (!reply || reply.apiVersion !== 2) throw Object.assign(new Error('camera keys are uncorrelated'), { code: 'uncorrelated' });
        Cam.correlate(request, reply);
        if (!reply.ok) throw Object.assign(new Error('camera keys are unavailable'), { code: reply.error && reply.error.code || 'unavailable' });
        return reply.result.result;
      });
    };
    // The composition controller's presented projection, only while it belongs to the pin the run reads.
    reads.composition = function () {
      var c = root.NemoNativeCompositionController, v = c && c.read(), i = s.info();
      return v && v.composition && v.info && PIN.every(function (k) { return v.info[k] === i[k]; }) ? v.composition : null;
    };
    // The layer rows carry `solo` (a session view fact of NemoNativeLayerSolo, never document data) so the run reads and confirms it like the other flags.
    var solo = function () { return root.NemoNativeLayerSolo; };
    var info = function () {
      if (!s.isActive()) return null;
      var i = s.info(), v = solo();
      return i && Array.isArray(i.layers) && v && typeof v.has === 'function'
        ? Object.assign({}, i, { layers: i.layers.map(function (l) { return Object.assign({}, l, { solo: v.has(root, i, l.layerUid) }); }) }) : i;
    };
    var toggleSolo = function (index) {
      var i = info(), l = i && i.layers[index], v = solo();
      return l && v && typeof v.toggle === 'function' ? v.toggle(root, l.layerUid) : false;
    };
    // I33: the undo depth around a drain and the group it recorded (script-native-groups.js); absent when the session cannot read its history.
    var groups = root.NemoScriptNativeGroups && root.NemoScriptNativeGroups.shared;
    var history = groups && typeof s.readHistory === 'function' ? {
      depth: function () { return s.readHistory().then(function (r) { return Object.assign({}, r.info, { undoDepth: r.undoDepth }); }); },
      group: function (before, after) {
        var same = ['instanceId', 'documentId', 'lifecycleGeneration'].every(function (k) { return before[k] === after[k]; });
        if (same) groups.record(before, { start: before.contentRevision, end: after.contentRevision, steps: after.undoDepth - before.undoDepth });
      } } : undefined;
    // The effects panel's own tables (effects-panel.js SMEffectKeys): valid types, creation defaults, parameter keys and the value getter.
    var fx = root.SMEffectKeys, effects = fx ? { types: fx.types, defaults: fx.defaults, paramNames: fx.paramNames, valueAt: fx.valueAt } : undefined;
    return { info: info, reads: reads, history: history, effects: effects,
      write: { visible: entry('toggleLayerVis'), locked: entry('toggleLayerLock'), shy: entry('toggleLayerShy'), solo: toggleSolo },
      ops: root.NemoScriptNativeWrites ? root.NemoScriptNativeWrites.create(root, s) : {},
      goToFrame: function (f) { if (typeof root.goToFrame === 'function') root.goToFrame(f); },
      frame: function () { return root.state && Number.isInteger(root.state.currentFrame) ? root.state.currentFrame : 0; },
      activeIndex: function () { return root.state ? root.state.activeLayerIdx : undefined; },
      selection: function () { return (root._layerSel || []).slice(); },
      // How many strokes the canvas pick holds (selection.clear confirms it emptied).
      picked: function () { return (root.selectedPaths || []).length; },
      toast: function (m) { if (typeof root.showToast === 'function') root.showToast(m); },
      // The app's own strings (SM.t), for texts the baseline showed translated (the expression error of Layer.expression).
      translate: function (key) { return typeof sm.t === 'function' ? sm.t(key) : key; } };
  }
  // One evaluation of the script. A quiet pass sends nothing; the real pass commits its queued writes in order.
  function pass(make, ports, source, cache, quiet) {
    var run, value;
    try { run = make(ports, { cache: cache, quiet: quiet }); } catch (e) { return { ok: false, error: e.message, code: e.code, log: [] }; }
    try { value = compile()(run.nemo, source); }
    catch (e) {
      // A script that says `return` at top level runs as a function body (baseline idiom).
      var retry = e instanceof SyntaxError && /return/i.test(e.message || '');
      try { if (!retry) throw e; value = compileBody(source)(run.nemo); }
      catch (e2) {
        run.discard();
        return { ok: false, error: (e2 instanceof SyntaxError ? 'Erreur de syntaxe : ' : '') + e2.message, code: e2.code, log: run.log() };
      }
    }
    var late = value && typeof value.then === 'function';
    if (quiet) { run.discard(); if (late) value.then(null, function () {}); return { ok: true, value: value, log: run.log() }; }
    // A failing script sends nothing; a successful one commits its queued writes in order.
    function commit(result) {
      var committed = run.commit().then(function (c) { if (!c.ok) ports.toast('Script writes stopped: ' + c.error); return c; });
      return { ok: true, value: result, log: run.log(), committed: committed };
    }
    if (!late) return commit(value);
    // An async script: its writes join the run until the promise settles, then the drain checks the pin it started from, so a document
    // that was closed or replaced meanwhile gets no write. A rejection sends nothing.
    return Promise.resolve(value).then(commit, function (e) {
      run.discard();
      return { ok: false, error: e && e.message !== undefined ? e.message : String(e), code: e && e.code, log: run.log() };
    });
  }
  async function settle(make, ports, source) {
    var cache = Reads.cache(), rounds = 0;
    for (;;) {
      pass(make, ports, source, cache, true);
      if (!Reads.pending(cache)) break;
      if (++rounds > Reads.MAX_ROUNDS || !(await Reads.fill(cache, ports.reads))) return { ok: false, error: 'nemo: the script reads more than one run can hold', code: 'refused', log: [] };
    }
    return pass(make, ports, source, cache, false);
  }
  function execute(make, ports, source) { return Reads.needs(source) ? settle(make, ports, source) : pass(make, ports, source, null, false); }
  function runOnDesktop(root, source, make) {
    var s = session(root);
    return s ? execute(make, portsFor(root, s), source) : { ok: false, error: REFUSED, log: [] };
  }
  // The ports of the active native session (null without one): the plugin host builds its per-event runs over the same ports a script run uses.
  function portsOf(root) { var s = session(root); return s ? portsFor(root, s) : null; }
  return Object.freeze({ owns: owns, runOnDesktop: runOnDesktop, execute: execute, portsOf: portsOf, guard: guard });
}));
