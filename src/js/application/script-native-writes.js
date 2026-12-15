/* Native script writes (CS8-SDK #2354, second increment).
 * Owner: Ilya/Claude clean-slate session. Fixture: tests/script-native-writes.test.cjs.
 * The desktop side of the script write queue: one function per queued write kind, each reaching the SAME native entry
 * the ordinary UI uses and nothing else. create(root, session) returns only the entries that are present right now,
 * so a script that needs an absent one is refused at the call, before any write is sent.
 *   add        NemoNativeDrawingAddController.add()           Drawing Add (the timeline "+" button)
 *   split      SM.splitLayerAtPlayhead(index)                 the playhead cut, after the playhead reaches the frame
 *   remove     layer lifecycle intent .deleteLayers           command.document.object.layer.delete
 *   duplicate  layer lifecycle intent .duplicateLayer         command.document.object.layer.duplicate
 *   rename     layer lifecycle intent .renameLayer            command.document.object.layer.rename
 *   property   session.editProperty                           command.document.object.property.edit
 *   track      session.editPropertyTrack                      command.document.object.property.track.edit
 *   marker     NemoNativeCompositionController.edit           command.document.object.project.composition.edit
 *   color      NemoNativeLayerRowWrites.recolor               command.document.object.layer.color.set
 *   workArea   NemoNativeProjectSettingsController.edit       command.document.object.project.settings.edit (setWorkArea)
 *   trim       NemoNativeProjectLength.trimToWorkArea         command.document.object.project.settings.edit (trimToWorkArea)
 *   compositing NemoNativeObjectLayerCompositing (pickers, effects panel) command.document.object.layer.compositing.edit
 *   parent     NemoNativeLayerParent.setParent (Parent A picker)  command.document.object.layer.parent.set
 *   timeLink   NemoNativeLayerParent.setTimeLink (Link time picker) command.document.object.layer.timeLink.set
 *   keyLock    NemoNativeLayerParent.setKeyLock (key-lock menu)    command.document.object.layer.policy.edit (flag keyLock)
 *   expression session.editProperty (the expression editor)      command.document.object.property.edit (setExpression ...)
 *   kind       NemoNativeLayerRowWrites.createKind ('null')      command.document.object.layer.kind.create (the + menu's Null)
 *   layerMarker NemoNativeLayerRowWrites.addMarker               command.document.object.layer.marker.add
 *   timeRemap  NemoNativeObjectComponent.setInstance (playback)  command.document.object.component.instance.set (timeRemap)
 *   select     NemoNativeObjectProject.selectLayerUI             the layer row click (no document write)
 *   clear      the same row click on the active layer, then the baseline clearSel's last step (no document write)
 * The lifecycle intents submit through the session's resource command queue (dispatch, then reconcile), the route the
 * playhead cut and the composition controller already use. Nothing here reads or writes state.layers.
 * Every entry resolves { ok, applied?, layerUid? }; a refusal, a stale target or a rejected transport is ok:false.
 */
(function (root, factory) {
  var api = factory(typeof module === 'object' && module.exports ? require('./script-native-compositing.js') : root.NemoScriptNativeCompositing);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoScriptNativeWrites = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Compositing) {
  'use strict';
  var CONTEXT = 'scene-root', TRIES = 16, WAIT_MS = 60, PIN = ['instanceId', 'documentId', 'lifecycleGeneration', 'contentRevision', 'documentSnapshotId'];
  function same(a, b) { return !!a && !!b && PIN.every(function (k) { return a[k] === b[k]; }); }
  function sleep(root, ms) { return new Promise(function (done) { ((root && root.setTimeout) || setTimeout)(done, ms); }); }
  function refused(extra) { return Object.assign({ ok: false }, extra); }
  function guarded(fn) { return Promise.resolve().then(fn).catch(function (e) { return refused({ message: String(e && e.message || e) }); }); }
  function outcome(r) { return r && r.ok === true ? { ok: true, applied: r.applied === true, layerUid: r.layerUid } : refused({ code: r && r.code }); }

  // The layer lifecycle intents over the session's pinned resource command route.
  function lifecycle(root, session) {
    var Intent = root.NemoNativeObjectLayerLifecycleIntent, Edit = root.NemoNativeObjectEditContract;
    if (!Intent || !Edit || typeof session.runResourceCommand !== 'function' || typeof session.requestId !== 'function') return null;
    return Intent.createLayerLifecycleIntent({
      pin: function () { return session.isActive() ? session.info() : null; },
      declared: function (operation) { return Edit.admitted(operation) && session.isActive() === true; },
      requestId: function (label) { return session.requestId(label); },
      submit: function (request) {
        return session.runResourceCommand(async function (ctx) {
          var response = await ctx.dispatch(request);
          if (response && response.ok === true) await ctx.reconcile(response.contentRevision);
          return response;
        });
      },
    });
  }
  function target(layerUid) { return { contextId: CONTEXT, layerUid: layerUid }; }
  // A request as the session sends it, for a validation at the call; the id is a long representative one, so the check errs on the safe side.
  var MAX_REQUEST = 4096, CHECK_ID = 'script-native-check-000000000000000000000000000000';

  function create(root, session) {
    function envelope(operation, payload) {
      var pin = session.info();
      return { apiVersion: 2, requestId: CHECK_ID, instanceId: pin.instanceId, documentId: pin.documentId, operation: operation, expectedRevision: pin.contentRevision, payload: payload };
    }
    var ops = {}, add = root.NemoNativeDrawingAddController, sm = root.SM, comp = root.NemoNativeCompositionController;
    var intent = session ? lifecycle(root, session) : null;
    if (add && typeof add.add === 'function') {
      ops.add = function () {
        return guarded(function () {
          return add.add().then(function (r) { return r && /^created/.test(String(r.status)) && typeof r.layerUid === 'string' ? { ok: true, applied: true, layerUid: r.layerUid } : refused({ code: r && r.status }); });
        });
      };
    }
    if (intent) {
      ops.remove = function (layerUid) { return guarded(function () { return intent.deleteLayers({ selection: { active: layerUid, selected: [layerUid] } }).then(outcome); }); };
      ops.duplicate = function (layerUid) { return guarded(function () { return intent.duplicateLayer({ layerUid: layerUid }).then(outcome); }); };
      ops.rename = function (layerUid, name) { return guarded(function () { return intent.renameLayer({ layerUid: layerUid, name: name }).then(outcome); }); };
    }
    if (sm && typeof sm.splitLayerAtPlayhead === 'function' && typeof root.goToFrame === 'function' && root.state) {
      // The cut reads the playhead, so the playhead must be at the frame AND presented there before the cut is asked.
      ops.split = function (index, frame) {
        return guarded(async function () {
          if (frame !== null && frame !== undefined && root.state.currentFrame !== frame) {
            root.goToFrame(frame);
            for (var n = 0; n < TRIES; n++) {
              var shown = session && typeof session.readPresentedObjectSession === 'function' && session.readPresentedObjectSession();
              if (root.state.currentFrame === frame && shown && shown.presentation && shown.presentation.frame === frame) break;
              if (n === TRIES - 1) return refused({ code: 'playhead-not-presented' });
              await sleep(root, WAIT_MS);
            }
          }
          return (await sm.splitLayerAtPlayhead(index)) === true ? { ok: true, applied: true } : refused({ code: 'cut-refused' });
        });
      };
    }
    var kindFrame = 0, RowWrites = root.NemoNativeLayerRowWrites;
    var rows = session && RowWrites && typeof RowWrites.create === 'function' ? RowWrites.create(session, { frame: function () { return kindFrame; } }) : null;
    if (rows) ops.color = function (layerUid, hex) { return guarded(function () { return rows.recolor(layerUid, null, hex); }); };
    // #2354: the script's layer marker, one layer.marker.add (the owner clamps the frame and keeps one marker per frame).
    if (rows && typeof rows.addMarker === 'function') {
      ops.layerMarker = function (layerUid, frame, name) { return guarded(function () { return rows.addMarker(layerUid, frame, name); }); };
    }
    // #2354: Time Remap on a component instance, the instance playback write (component.instance.set timeRemap): enabling seeds the
    // baseline's two linear keys at the layer's in and out points resolved at `frame`; disabling removes the track.
    var Component = root.NemoNativeObjectComponent;
    if (session && Component && typeof Component.desktop === 'function') {
      ops.timeRemap = function (layerUid, on, frame) {
        return guarded(function () {
          var adapter = Component.desktop(root);
          if (!adapter || typeof adapter.setInstance !== 'function') return refused({ code: 'component-unavailable' });
          return adapter.setInstance(layerUid, on ? { timeRemap: true, atFrame: frame } : { timeRemap: false }).then(outcome);
        });
      };
    }
    var Rig = root.NemoNativeObjectRigContract;
    // spec: { name, children, frame } - a Null (the + menu's kind) that adopts `children` at `frame`, in one layer.kind.create.
    if (rows && typeof rows.createKind === 'function' && Rig && typeof Rig.payload === 'function') {
      ops.kind = function (spec) {
        return guarded(function () { kindFrame = spec.frame; return rows.createKind('null', spec.name, spec.children.length ? { children: spec.children } : {}); });
      };
      // The kind contract's own validation and the request bound, so a name or adoption list the owner would refuse is refused at the call.
      ops.kind.check = function (spec) {
        var body = { command: 'object.layer.kind.create', kind: 'null', name: spec.name, frame: spec.frame };
        if (spec.children.length) body.children = spec.children.slice();
        Rig.payload(Rig.KIND_CREATE, body);
        if (typeof Rig.bytes === 'function' && Rig.bytes(JSON.stringify(envelope(Rig.KIND_CREATE, body))) > MAX_REQUEST) throw new TypeError('request too large');
      };
    }
    var project = root.NemoNativeObjectProject;
    // The row click on one layer: it becomes the active layer and the whole selection; no document write.
    if (session && project && typeof project.selectLayerUI === 'function') {
      ops.select = function (layerUid) {
        return guarded(function () {
          var info = session.info(), at = (info.layers || []).map(function (l) { return l.layerUid; }).indexOf(layerUid);
          if (at < 0) return refused({ code: 'layer-gone' });
          return project.selectLayerUI(root, at, false, layerUid, info) === true ? { ok: true, applied: true } : refused({ code: 'select-refused' });
        });
      };
      // selection.clear on the active row: the click empties the canvas stroke pick and keeps that row alone; the layer then no longer
      // counts as an explicit row choice (_layerActiveExplicit false, as the baseline clearSel and the native canvas picks leave it).
      ops.clear = function (layerUid) {
        return ops.select(layerUid).then(function (r) {
          if (!r.ok) return r;
          root._layerActiveExplicit = false;
          if (typeof root.updateUI === 'function') root.updateUI();
          return r;
        });
      };
    }
    var settings = root.NemoNativeProjectSettingsController, length = root.NemoNativeProjectLength;
    function settled(r) {
      if (r && r.status === 'applied-presented') return { ok: true, applied: r.applied !== false };
      return r && r.status === 'unchanged' ? { ok: true, applied: false } : refused({ code: r && r.status });
    }
    if (settings && typeof settings.edit === 'function') {
      ops.workArea = function (spec) { return guarded(function () { return settings.edit({ kind: 'setWorkArea', inFrame: spec.inFrame, outFrame: spec.outFrame }).then(settled); }); };
    }
    if (length && typeof length.trimToWorkArea === 'function') ops.trim = function () { return guarded(function () { return length.trimToWorkArea(root).then(settled); }); };
    function pinned(write) {
      return session && typeof write === 'function' ? function (payload) {
        return guarded(function () {
          var pin = session.info();
          return write.call(session, payload, pin, function () { return session.isActive() && same(session.info(), pin); })
            .then(function (r) { return r && typeof r.applied === 'boolean' ? { ok: true, applied: r.applied } : refused({ code: 'malformed-receipt' }); });
        });
      } : null;
    }
    var property = pinned(session && session.editProperty), track = pinned(session && session.editPropertyTrack);
    // spec: { layerUid, property, frame, action:{kind, ...} }
    if (property) ops.property = function (spec) {
      return property({ command: 'object.property.edit', target: target(spec.layerUid), property: spec.property, action: Object.assign({ frame: spec.frame }, spec.action) });
    };
    // spec: { layerUid, property, frame, preset }
    // spec: { layerUid, property, action } - an expression intent (setExpression / setExpressionEnabled / removeExpression) has no frame.
    var App = root.NemoNativeApplicationAdapter;
    if (property) ops.expression = function (spec) {
      return property({ command: 'object.property.edit', target: target(spec.layerUid), property: spec.property, action: spec.action });
    };
    // The transport adapter's own request validation (code bytes and the 4096-byte request), so the script is refused at the call.
    if (ops.expression && App && typeof App.validateRequest === 'function') ops.expression.check = function (spec) {
      App.validateRequest(envelope('command.document.object.property.edit', { command: 'object.property.edit', target: target(spec.layerUid), property: spec.property, action: spec.action }));
    };
    if (track) ops.track = function (spec) {
      return track({ command: 'object.property.track.edit', selections: [{ target: target(spec.layerUid), property: spec.property, frame: spec.frame }], action: { kind: 'preset', preset: spec.preset } });
    };
    var layers = null;
    try { layers = root.NemoNativeObjectLayerCompositing && session ? root.NemoNativeObjectLayerCompositing.desktop(root) : null; } catch (_) { layers = null; }
    // edit: {kind:'blend'|'matte', mode} | {kind:'addEffect', effect} | {kind:'removeEffect', at} | {kind:'effect', at, change}.
    // The adapter builds each request from the pinned row at execution, so a stack edit never overwrites a newer stack.
    if (layers && Compositing) ops.compositing = function (layerUid, edit) {
      return guarded(function () {
        var index = (session.info().layers || []).map(function (l) { return l.layerUid; }).indexOf(layerUid), call;
        if (index < 0) return refused({ code: 'layer-gone' });
        if (edit.kind === 'blend') call = layers.setBlend(index, edit.mode);
        else if (edit.kind === 'matte') call = layers.setMatteMode(index, edit.mode);
        else if (edit.kind === 'addEffect') call = layers.addEffect(index, edit.effect);
        else if (edit.kind === 'removeEffect') call = layers.removeEffect(index, edit.at);
        else if (edit.kind === 'effect') call = layers.editEffect(index, edit.at, function (effect) { Compositing.applyEffectChange(effect, edit.change); });
        else return refused({ code: 'unknown-edit' });
        return call.then(function (r) { return r && typeof r.applied === 'boolean' ? { ok: true, applied: r.applied } : refused({ code: 'malformed-receipt' }); });
      });
    };
    // The adapter's own bounds and measure, so the script API refuses at the call what the native stack could not store.
    if (ops.compositing) { ops.compositing.limits = root.NemoNativeObjectLayerCompositing.LIMITS; ops.compositing.fault = root.NemoNativeObjectLayerCompositing.stackFault; }
    var Parent = root.NemoNativeLayerParent, links = null;
    try { links = Parent && session ? Parent.desktop(root) : null; } catch (_) { links = null; }
    if (links) {
      // Each resolves the layer's index from the pinned rows at execution; the adapter builds the request from the current revision.
      var at = function (uid) { return (session.info().layers || []).map(function (l) { return l.layerUid; }).indexOf(uid); };
      var receipt = function (r) { return { ok: true, applied: !(r && r.applied === false) }; };
      ops.parent = function (layerUid, parentUid, frame) {
        return guarded(function () { var i = at(layerUid); return i < 0 ? refused({ code: 'layer-gone' }) : links.setParent(i, parentUid, frame).then(receipt); });
      };
      ops.timeLink = function (layerUid, sourceUid, mode, frame) {
        return guarded(function () {
          var i = at(layerUid);
          return i < 0 ? refused({ code: 'layer-gone' }) : links.setTimeLink(i, sourceUid, frame, sourceUid === null ? undefined : { mode: mode }).then(receipt);
        });
      };
      // The adapter's own checks (cycles) over the rows a script holds, and the modes the native contract stores.
      ops.parent.model = ops.timeLink.model = function (layers) {
        return Parent.create({ info: function () { return { layers: layers }; }, isActive: function () { return true; } });
      };
      ops.timeLink.modes = Parent.TIME_LINK_MODES;
      // The key-lock modes are the shared menu's (NemoNativeMotionKeyLockMenu.MODES); without that module the row has no entry.
      var lockMenu = root.NemoNativeMotionKeyLockMenu;
      if (lockMenu && Array.isArray(lockMenu.MODES)) {
        ops.keyLock = function (layerUid, mode) { return guarded(function () { return links.setKeyLock(layerUid, mode, links.pinOf()).then(receipt); }); };
        ops.keyLock.modes = lockMenu.MODES;
      }
    }
    if (comp && typeof comp.readWhenPresented === 'function' && typeof comp.edit === 'function') {
      // spec: { action:'add'|'remove', frame, name } - removal resolves the marker's ordinal from the presented projection.
      ops.marker = function (spec) {
        return guarded(async function () {
          var shown = await comp.readWhenPresented(), action;
          if (!shown || !shown.composition) return refused({ code: 'composition-unavailable' });
          if (spec.action === 'add') { action = { kind: 'addMarker', frame: spec.frame }; if (spec.name) action.name = spec.name; }
          else {
            var found = (shown.composition.markers || []).filter(function (m) { return m.frame === spec.frame; })[0];
            if (!found) return { ok: true, applied: false };
            action = { kind: 'removeMarker', ordinal: found.ordinal };
          }
          var r = await comp.edit(action, shown);
          return r && (r.status === 'applied-presented' || r.status === 'unchanged') ? { ok: true, applied: r.applied === true } : refused({ code: r && r.status });
        });
      };
    }
    return ops;
  }
  return Object.freeze({ create: create });
}));
