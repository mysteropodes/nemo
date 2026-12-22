/* L01-J typed intents of the native vector operations (G14 create/replace/delete, G22 parameter edit, G13 path-effect stack)
 * over the single native application client. Thin: each method maps a baseline stroke dictionary or tool argument to ONE closed
 * request pinned to the presented revision, sends it through the serialized native session and returns a typed status. It
 * never touches Paper, Paper items, the legacy frame store or WASM geometry (shape-bridge, tools.js and path-fx.js are not
 * reachable from here), and a missing, busy or too-old native session is typed unavailability, never a legacy fallback.
 * Statuses: applied | noop | unavailable | unmapped | invalid | too_large | stale | refused | unconfirmed | indeterminate. */
(function (root, factory) {
  const commonjs = typeof module === 'object' && module.exports;
  const command = commonjs ? require('./native-object-vector-command.js') : root.NemoNativeObjectVectorCommand;
  const contract = commonjs ? require('./native-object-vector-contract.js') : root.NemoNativeObjectVectorContract;
  const stroke = commonjs ? require('./native-object-vector-stroke.js') : root.NemoNativeObjectVectorStroke;
  const owner = commonjs ? require('./native-review-owner.js') : root.NemoNativeReviewOwner;
  const api = factory(command, contract, stroke, owner);
  if (commonjs) module.exports = api;
  else root.NemoNativeObjectVector = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Command, Contract, Stroke, Owner) {
  'use strict';

  const PIN_KEYS = ['instanceId', 'documentId', 'contentRevision', 'documentSnapshotId'];
  const fault = Command.fault;
  const unavailable = (reason) => Object.freeze({ status: 'unavailable', reason });
  function stableTarget(layerUid, frame, strokeId, contextId) {
    return { contextId: contextId || 'scene-root', frameScope: { kind: 'authored', frame }, layerUid, strokeId };
  }
  // Maps a rejected command to a status. The faults are the shared command protocol's; a string code that is none of the local
  // ones is the owner's own refusal (stale_revision, not_found, wrong_document, locked/guarded = unavailable, ...).
  function failed(error) {
    const code = error && error.code, reason = (error && (error.reason || error.message)) || null;
    if (typeof code !== 'string') return unavailable(reason || 'native_session_failed');
    if (code === 'request_too_large') return Object.freeze({ status: 'too_large', bytes: error.bytes, limit: error.limit });
    if (code === 'invalid_request' && error.reason === 'local_validation') return Object.freeze({ status: 'invalid', reason: error.message });
    if (code === 'stale_origin') return Object.freeze({ status: 'stale', reason: error.reason || 'origin_changed' });
    // The same request id and body go back to the same owner: it answers the stored receipt or executes exactly once.
    if (code.endsWith('_command_indeterminate')) {
      return Object.freeze({ status: 'indeterminate', requestId: error.requestId, replay: typeof error.replay === 'function' ? () => error.replay().catch(failed) : undefined });
    }
    if (code === 'uncorrelated') return Object.freeze({ status: 'unconfirmed', requestId: error.requestId });
    if (code === 'unavailable') return unavailable(error.reason || reason);
    return Object.freeze({ status: 'refused', code, reason: error.reason || null, requestId: error.requestId, contentRevision: error.contentRevision });
  }
  function mapped(result) {
    const out = { status: result.code === 'unavailable' ? 'unavailable' : 'unmapped', code: result.code, reason: result.reason };
    if (result.members) out.members = result.members.slice();
    return Object.freeze(out);
  }
  // The origin the caller read: every pin it names must still be the session's, or nothing is sent.
  function checkOrigin(origin, pin) {
    if (origin === undefined) return;
    if (!origin || typeof origin !== 'object' || PIN_KEYS.some((key) => origin[key] !== pin[key])) {
      throw fault('stale_origin', 'The presented native revision is not the origin the edit was prepared against', { reason: 'origin_changed' });
    }
  }

  // `held` (optional) is the workspace controller's context: the id of the entered component, or 'scene-root'. Only create, replace and delete
  // follow it (#2256 component writes) and only through the component command route; every other operation stays on the scene root.
  function create(session, held) {
    const here = () => { const id = typeof held === 'function' ? held() : 'scene-root'; return typeof id === 'string' && id ? id : 'scene-root'; };
    const sceneCommands = session ? Command.create(session, 'vector') : null;
    let componentCommands = null;
    const routed = (context) => {
      if (context === 'scene-root' || !session) return sceneCommands;
      if (typeof session.runComponentCommand !== 'function') return null;
      if (!componentCommands) componentCommands = Command.create(Object.freeze({ info: session.info, isActive: session.isActive, requestId: session.requestId, runResourceCommand: session.runComponentCommand.bind(session) }), 'vector');
      return componentCommands;
    };
    function send(operation, body, options, describe, context) {
      const commands = routed(context || 'scene-root');
      if (!commands) return Promise.resolve(unavailable(context && context !== 'scene-root' ? 'component_route_unavailable' : 'no_native_session'));
      const origin = options && options.origin;
      let pinned = null;
      return commands.execute(operation, (pin) => {
        checkOrigin(origin, pin);
        pinned = Object.freeze(PIN_KEYS.reduce((acc, key) => { acc[key] = pin[key]; return acc; }, {}));
        return body;
      }, (receipt) => Object.freeze(Object.assign({
        status: receipt.applied ? 'applied' : 'noop', operation: body.command, requestId: receipt.requestId,
        revision: receipt.contentRevision, origin: pinned, receipt,
      }, describe ? describe(receipt) : null))).catch(failed);
    }
    // #2361 trimClip: rebuilt here, in the SDK's own realm, from the caller's {axis, mirrors} (a payload object of another realm is not plain).
    const clipOf = (options) => (options && options.trimClip ? { trimClip: { axis: Array.from(options.trimClip.axis, Number), mirrors: Array.from(options.trimClip.mirrors, (pair) => Array.from(pair, Number)) } } : {});
    const strokeFields = (receipt) => ({ strokeId: receipt.strokeId });
    // G15: `options.placement === 'behind'` enters under the layer's existing artwork; front is the absent default.
    // `options.trimEnds` asks native to trim the new open stroke's dangling ends (baseline Trim Stroke Ends).
    const placed = (body, options) => Object.assign(body, options && options.placement === 'behind' ? { placement: 'behind' } : {},
      options && options.trimEnds !== undefined ? { trimEnds: options.trimEnds } : {}, clipOf(options),
      // `options.keyframe: 'copy'` keys a held cell with what it showed instead of Draw's empty key.
      options && options.keyframe === 'copy' ? { keyframe: 'copy' } : {});

    function createStroke(layerUid, frame, dict, options) {
      const context = here();
      const map = Stroke.toRecord(dict, { layerUid, frame, strokeId: '', contextId: context }, { opacity: options && options.opacity });
      if (!map.ok) return Promise.resolve(mapped(map));
      return send(Contract.VECTOR, placed({ command: 'object.vector.create', record: map.record }, options), options,
        (receipt) => ({ strokeId: receipt.strokeId, authoredStrokeId: map.authoredStrokeId, unmapped: map.unmapped }), context);
    }
    // G23: several strokes (symmetry copies) on one layer and frame as one native revision and one undo entry.
    function createStrokes(layerUid, frame, dicts, options) {
      if (!Array.isArray(dicts) || dicts.length < 2) return Promise.resolve(Object.freeze({ status: 'invalid', reason: 'createStrokes needs at least two strokes' }));
      const context = here();
      const maps = dicts.map((dict) => Stroke.toRecord(dict, { layerUid, frame, strokeId: '', contextId: context }, { opacity: options && options.opacity }));
      const refused = maps.find((map) => !map.ok);
      if (refused) return Promise.resolve(mapped(refused));
      // The vector edit envelope is bounded at 64 KiB: refuse up front, typed, instead of a transport refusal.
      if (JSON.stringify(maps.map((map) => map.record)).length > 60000) return Promise.resolve(Object.freeze({ status: 'unavailable', reason: 'symmetry_too_large' }));
      return send(Contract.VECTOR, placed({ command: 'object.vector.createMany', records: maps.map((map) => map.record) }, options), options,
        (receipt) => ({ strokeId: receipt.strokeId, strokeIds: receipt.strokeIds, unmapped: maps.map((map) => map.unmapped) }), context);
    }
    // #2361/#2362: ordered create/replace/delete steps on one layer as one native revision and one undo entry. Each step
    // is {create: dict} | {copy: earlierStepIndex} | {replace: {strokeId, dict}} | {restyle: {stableTarget, style}} | {order: {stableTarget, mode}} | {delete: strokeId} at `frame` (or the step's own `frame`); a create
    // step's own `keyframe: 'copy'` keys its held cell with a copy when the batch's options do not.
    // The batch is atomic (any refused step refuses it whole); `options.skipUnavailable === true` lets the engine skip restyle steps it cannot do and report them (#2372).
    function batchStrokes(layerUid, frame, steps, options) {
      if (!Array.isArray(steps) || !steps.length) return Promise.resolve(Object.freeze({ status: 'invalid', reason: 'a batch needs at least one step' }));
      const context = here(), ops = [];
      for (const step of steps) {
        const at = step.frame === undefined ? frame : step.frame;
        // {delete: strokeId} on the batch's layer, or {delete: stableTarget} for a record a presented listing named (Select's Delete over several layers).
        if (step.delete !== undefined) { ops.push({ op: 'delete', stableTarget: step.delete && typeof step.delete === 'object' ? step.delete : stableTarget(layerUid, at, step.delete, context) }); continue; }
        // {reshape|clone: {stableTarget, geometry}}: a presented stroke's new geometry, or a new stroke from it, at `frame`
        // ({reshape: {stableTarget, center}} rebuilds a ribbon on a new centreline; {reshape: {stableTarget, matrix}} maps any record by a
        // record-space affine [a b c d e f] with its fill, copies and gradient: Select's move/scale/rotate);
        // {clone: {stableTarget, offset}} copies any stored stroke shifted (a pose stamp). The style stays native (#2362).
        if (step.reshape !== undefined || step.clone !== undefined) { const shape = step.reshape || step.clone;
          ops.push(Object.assign({ op: step.reshape ? 'reshape' : 'clone', stableTarget: shape.stableTarget, frame: at }, shape.geometry ? { geometry: shape.geometry } : {}, shape.center ? { center: shape.center } : {}, shape.matrix ? { matrix: shape.matrix } : {},
            shape.offset ? { offset: shape.offset } : {}, step.placement ? { placement: step.placement } : {})); continue; }
        // {restyle: {stableTarget, style}} (#2372): only the style members named ({fill, stroke} hex8, width, opacity 0..1) change on a presented
        // record or stored item, the ribbon rebuilt and the text colour / image opacity taken by the engine; one entry for the whole selection.
        if (step.restyle !== undefined) { ops.push({ op: 'restyle', stableTarget: step.restyle.stableTarget, style: step.restyle.style, frame: at }); continue; }
        // {order: {stableTarget, mode: 'front'|'back'}} (#2372 Bring to front / Send to back): the presented record or item goes to that end of its layer's stack in the cell `at`, with its linked fill or texture dabs.
        if (step.order !== undefined) { ops.push({ op: 'order', stableTarget: step.order.stableTarget, placement: step.order.mode, frame: at }); continue; }
        // {copy: i, frame}: step i's stroke again on `frame`, sent once (#2362 multiframe stamps stay under the 64 KiB budget).
        if (step.copy !== undefined) { ops.push(Object.assign({ op: 'copy', fromStep: step.copy, frame: at }, step.placement ? { placement: step.placement } : {},
          step.keyframe === 'copy' ? { keyframe: 'copy' } : {})); continue; }
        const replacing = step.replace !== undefined;
        const map = Stroke.toRecord(replacing ? step.replace.dict : step.create, { layerUid, frame: at, strokeId: replacing ? step.replace.strokeId : '', contextId: context },
          { opacity: step.opacity !== undefined ? step.opacity : options && options.opacity });
        if (!map.ok) return Promise.resolve(mapped(map));
        ops.push(replacing ? { op: 'replace', record: map.record } : Object.assign({ op: 'create', record: map.record }, step.placement ? { placement: step.placement } : {},
          step.keyframe === 'copy' ? { keyframe: 'copy' } : {}));
      }
      const body = Object.assign({ command: 'object.vector.batch', ops }, options && options.keyframe === 'copy' ? { keyframe: 'copy' } : {},
        options && options.trimEnds !== undefined ? { trimEnds: options.trimEnds } : {}, clipOf(options), options && options.skipUnavailable === true ? { skipUnavailable: true } : {},
        // #2371 slice 2: `options.owner` 'stamp' (tagOwner) or 'reclaim' (forkIfForeignOwner without a team folder) sends the current profile.
        Owner.batchMembers(options && options.owner));
      // `options.hold(operation, body)` takes the batch instead of the owner: a drag shows it before its release sends it (native-held-edit.js).
      if (options && typeof options.hold === 'function') {
        options.hold(Contract.VECTOR, body);
        return Promise.resolve(Object.freeze({ status: 'held' }));
      }
      return send(Contract.VECTOR, body, options, (receipt) => ({ strokeId: receipt.strokeId, strokeIds: receipt.strokeIds }), context);
    }
    // #2372 PAL-REPLACE across frames: every stored frame of `layerUids` (1..64 layers of the held context) has the colour `from` replaced by `to`
    // (#rrggbb[aa]) as ONE revision and one undo entry; the engine refuses a locked layer whole. Resolves { status, recoloured } (noop: nothing matched).
    function recolourLayers(layerUids, from, to, options) {
      const context = here();
      return send(Contract.VECTOR, { command: 'object.vector.recolour', recolour: { contextId: context, layerUids: Array.from(layerUids || [], String), from, to } }, options,
        (receipt) => ({ recoloured: receipt.recoloured }), context);
    }
    function replaceStroke(target, dict, options) {
      if (!target || typeof target.strokeId !== 'string' || !target.strokeId) return Promise.resolve(Object.freeze({ status: 'invalid', reason: 'a replace names the stroke it replaces' }));
      const context = here();
      const map = Stroke.toRecord(dict, { layerUid: target.layerUid, frame: target.frame, strokeId: target.strokeId, contextId: context }, { opacity: options && options.opacity });
      if (!map.ok) return Promise.resolve(mapped(map));
      return send(Contract.VECTOR, { command: 'object.vector.replace', record: map.record }, options, (receipt) => ({ strokeId: receipt.strokeId, unmapped: map.unmapped }), context);
    }
    function deleteStroke(target, options) {
      const at = target || {};
      const context = here();
      return send(Contract.VECTOR, { command: 'object.vector.delete', stableTarget: stableTarget(at.layerUid, at.frame, at.strokeId, context) }, options, strokeFields, context);
    }
    function editMask(target, maskEdit, options) {
      const at = target || {};
      return send(Contract.VECTOR, {
        command: 'object.vector.mask.edit', stableTarget: stableTarget(at.layerUid, at.frame, at.strokeId), maskEdit,
      }, options, strokeFields);
    }
    function parametricSend(command, target, body, options) {
      const at = target || {};
      return send(Contract.PARAMETRIC, Object.assign({ command, stableTarget: stableTarget(at.layerUid, at.frame, at.strokeId) }, body), options);
    }
    // One native call is one committed net change: an adapter commits a drag's NET transform from its pointer-down state.
    const setParametric = (target, paramShape, options) => parametricSend('object.parametric.set', target, { paramShape }, options);
    const translateParametric = (target, delta, options) => parametricSend('object.parametric.translate', target, { delta }, options);
    const scaleParametric = (target, scale, anchor, options) => parametricSend('object.parametric.scale', target, { scale, anchor }, options);
    // #2372 "Rendre dynamique": a plain closed path of 4..8 anchors becomes a dynamic ellipse (baseline convertToDynamicEllipse), same strokeId.
    const convertParametric = (target, options) => parametricSend('object.parametric.convert', target, {}, options);
    // `stack` is the layer's COMPLETE new ordered list (the baseline panel's add, toggle, edit and delete are all ld.pathFx writes).
    function setPathEffects(layerUid, stack, options) {
      const map = Stroke.stackToNative(stack);
      if (!map.ok) return Promise.resolve(mapped(map));
      return send(Contract.EFFECTS, { command: 'object.path.effects.set', layerUid, stack: map.stack }, options);
    }
    return Object.freeze({ createStroke, createStrokes, batchStrokes, recolourLayers, replaceStroke, deleteStroke, editMask, setParametric, translateParametric, scaleParametric, convertParametric, setPathEffects, defaultEffect: Stroke.defaultsFor });
  }

  // Read-back validator: the record the owner returns for a target equals what was sent (numbers by value, the allocated
  // strokeId taken from the create receipt) and is itself a valid native record.
  function same(a, b) {
    if (typeof a === 'number' && typeof b === 'number') return Object.is(a, b) || a === b;
    if (Array.isArray(a)) return Array.isArray(b) && a.length === b.length && a.every((item, at) => same(item, b[at]));
    if (a && b && typeof a === 'object' && typeof b === 'object') {
      const keys = Object.keys(a);
      return keys.length === Object.keys(b).length && keys.every((key) => Object.prototype.hasOwnProperty.call(b, key) && same(a[key], b[key]));
    }
    return a === b;
  }
  function verifyReadBack(sent, readBack, receipt) {
    try { Contract.record(readBack, false); } catch (error) { return Object.freeze({ ok: false, reason: 'invalid_record', message: error.message }); }
    const expected = JSON.parse(JSON.stringify(sent));
    if (receipt && typeof receipt.strokeId === 'string' && expected.target.strokeId === '') expected.target.strokeId = receipt.strokeId;
    return same(expected, readBack) ? Object.freeze({ ok: true }) : Object.freeze({ ok: false, reason: 'mismatch' });
  }

  const bindings = new WeakMap();
  // One binding per host window, as the lane-6 adapters: a host without the native-only session has no vector client.
  function desktop(host) {
    const module = host && host.NemoNativeObjectProject, session = module && module.desktop(host);
    if (!session || !session.blocksLegacy()) return null;
    if (!bindings.has(host)) bindings.set(host, create(session, () => { const c = host.NemoNativeComponentContext; return c && typeof c.contextId === 'function' ? c.contextId(host) : 'scene-root'; }));
    return bindings.get(host);
  }
  // statusOf: the shared rejected-command -> status mapping, for another command route (Fill Brush) to report alike.
  return Object.freeze({ create, desktop, verifyReadBack, stableTarget, statusOf: failed, OPERATIONS: Contract.OPERATIONS });
}));
