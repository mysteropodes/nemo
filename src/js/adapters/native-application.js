/* N15 pure v2 transport/validation adapter. N16 owns host bindings. */
(function (root, factory) {
  const vectorContract = typeof module === 'object' && module.exports ? require('./native-object-vector-contract.js') : root.NemoNativeObjectVectorContract, fontContract = [typeof module === 'object' && module.exports ? require('./native-audio-track-contract.js') : root.NemoNativeAudioTrackContract, typeof module === 'object' && module.exports ? require('./native-layer-playhead-cut-contract.js') : root.NemoNativeLayerPlayheadCutContract, typeof module === 'object' && module.exports ? require('./native-project-placement-contract.js') : root.NemoNativeProjectPlacementContract, typeof module === 'object' && module.exports ? require('./native-text-read-contract.js') : root.NemoNativeTextReadContract, typeof module === 'object' && module.exports ? require('./native-object-rig-contract.js') : root.NemoNativeObjectRigContract, typeof module === 'object' && module.exports ? require('./native-object-component-contract.js') : root.NemoNativeObjectComponentContract, typeof module === 'object' && module.exports ? require('./native-media-export-contract.js') : root.NemoNativeMediaExportContract, typeof module === 'object' && module.exports ? require('./native-import-contract.js') : root.NemoNativeImportContract, typeof module === 'object' && module.exports ? require('./native-bitmap-brush-resources-contract.js') : root.NemoNativeBitmapBrushResourcesContract, typeof module === 'object' && module.exports ? require('./native-composition-contract.js') : root.NemoNativeCompositionContract, typeof module === 'object' && module.exports ? require('./native-palette-contract.js') : root.NemoNativePaletteContract, typeof module === 'object' && module.exports ? require('./native-guide-contract.js') : root.NemoNativeGuideContract, typeof module === 'object' && module.exports ? require('./native-shadow-contract.js') : root.NemoNativeShadowContract, typeof module === 'object' && module.exports ? require('./native-perspective-contract.js') : root.NemoNativePerspectiveContract, typeof module === 'object' && module.exports ? require('./native-symmetry-contract.js') : root.NemoNativeSymmetryContract, typeof module === 'object' && module.exports ? require('./native-workspace-contract.js') : root.NemoNativeWorkspaceContract, typeof module === 'object' && module.exports ? require('./native-custom-brush-contract.js') : root.NemoNativeCustomBrushContract, typeof module === 'object' && module.exports ? require('./native-comments-contract.js') : root.NemoNativeCommentsContract, typeof module === 'object' && module.exports ? require('./native-history-read-contract.js') : root.NemoNativeHistoryReadContract, typeof module === 'object' && module.exports ? require('./native-object-component-read-contract.js') : root.NemoNativeObjectComponentReadContract, typeof module === 'object' && module.exports ? require('./native-object-workspace-context-contract.js') : root.NemoNativeObjectWorkspaceContextContract, typeof module === 'object' && module.exports ? require('./native-camera-contract.js') : root.NemoNativeCameraContract,
    typeof module === 'object' && module.exports ? require('./native-tween-arcs-contract.js') : root.NemoNativeTweenArcsContract, // #2358 the motion-arc read
    vectorContract].reduce((base, lane) => (lane ? lane.compose(base) : base), ((base, item) => item ? item.compose(base) : base)(typeof module === 'object' && module.exports ? require('./native-object-edit-seam.js') : root.NemoNativeObjectEditSeam, typeof module === 'object' && module.exports ? require('./native-object-item-contract.js') : root.NemoNativeObjectItemContract));
  const propertyContract = typeof module === 'object' && module.exports ? require('./native-property-contract.js') : root.NemoNativePropertyContract;
  const queryContract = typeof module === 'object' && module.exports ? require('./native-object-query-contract.js') : root.NemoNativeObjectQueryContract;
  const api = factory((typeof module === 'object' && module.exports ? require('./native-frame-edit-contract.js') : root.NemoNativeFrameEditContract || { join: (base) => base }).join(fontContract), vectorContract, propertyContract, queryContract);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeApplicationAdapter = api;
}(typeof globalThis === 'object' ? globalThis : this, function (fontContract, vectorContract, propertyContract, queryContract) {
  'use strict';

  const editOperation = 'command.document.object.property.edit';
  const trackOperation = 'command.document.object.property.track.edit';
  const readOperation = 'query.document.object.property.read', objectHistoryOperations = ['command.document.object.undo', 'command.document.object.redo'];
  const operations = new Set([
    editOperation, trackOperation, readOperation, ...objectHistoryOperations,
    'command.document.apply',
    'query.document.opacity', 'query.document.revision', 'query.document.snapshot.acquire',
    'query.document.serialize', 'query.document.evaluate',
    'query.document.object', 'command.document.object.layer.visibility.set', 'command.document.object.layer.create',
    'command.document.object.project.settings.edit', 'command.document.object.layer.policy.edit',
    'query.document.object.layer.timing', 'query.document.object.property.metadata',
    'query.diagnostics.recent', 'query.reproduction.report',
    'transaction.begin', 'transaction.update', 'transaction.commit', 'transaction.cancel',
    'transaction.status', 'history.undo', 'history.redo',
    'job.export.png.begin', 'job.export.png.status', 'job.export.png.cancel',
  ]);
  const requiredRevision = new Set([
    editOperation, trackOperation, ...objectHistoryOperations,
    'command.document.apply', 'transaction.begin', 'history.undo', 'history.redo',
    'job.export.png.begin',
    'command.document.object.layer.visibility.set', 'command.document.object.layer.create',
    'command.document.object.project.settings.edit', 'command.document.object.layer.policy.edit',
  ]);
  const commonErrors = new Set([
    'invalid_request', 'wrong_instance', 'wrong_document', 'stale_revision', 'busy_conflict',
    'unavailable', 'not_found', 'cancelled_before_dispatch', 'internal',
  ]);
  const jobErrors = new Set([
    'staging_failed', 'frame_failed', 'write_failed', 'publish_failed',
    'cleanup_failed', 'document_replaced',
  ]);
  const identifier = /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/;
  const opacityCurve = [[0, 0], [0.25, 0.156], [0.5, 0.5], [0.75, 0.844], [1, 1]];
  const has = (value, key) => Object.prototype.hasOwnProperty.call(value, key);

  const property = propertyContract && propertyContract.create({ exact, revision, objectUid, frame, id, plain, has });

  function plain(value) {
    return value !== null && typeof value === 'object' &&
      (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null);
  }
  function exact(value, required, optional, label) {
    if (!plain(value)) throw new TypeError(`${label} must be a plain object`);
    const allowed = new Set([...required, ...(optional || [])]);
    if (!required.every((key) => has(value, key)) || Object.keys(value).some((key) => !allowed.has(key))) {
      throw new TypeError(`${label} has missing or unknown fields`);
    }
    return value;
  }
  function id(value, label) {
    if (typeof value !== 'string' || !identifier.test(value)) throw new TypeError(`${label} must be a bounded identifier`);
    return value;
  }
  function revision(value, label) {
    if (!Number.isSafeInteger(value) || value < 0) throw new TypeError(`${label} must be a non-negative safe integer`);
    return value;
  }
  function objectIdPaths(operation) {
    if (operation === editOperation) return { has: p => /^payload\.(?:property|action\.code|target\.(?:contextId|layerUid|strokeId))$/.test(p) };
    if (operation === readOperation) return property.readPaths;
    if (operation === trackOperation) return { has: p => /^payload\.selections\.\d+\.(?:property|target\.(?:contextId|layerUid|strokeId))$/.test(p) };
    if (fontContract && fontContract.admitted(operation)) return fontContract.paths(operation);
    if(operation==='query.document.object.property.metadata') return {has:p=>p==='payload.view.property'||/^(?:payload\.view\.target|result\.target|result\.items\.\d+\.target)\.(?:contextId|layerUid|strokeId)$/.test(p)||/^result\.items\.\d+\.(?:contextId|controlName|property)$/.test(p)};
    if (operation === 'query.document.object.layer.timing') return new Set(['payload.layerUid', 'result.layerUid']);
    if (operation === 'query.document.object') return {has: (p) => queryContract.paths.has(p) || !!(vectorContract && vectorContract.readPaths.has(p))};
    if (operation === 'command.document.object.layer.create') return new Set(['payload.name', 'result.layerUid']);
    return ['command.document.object.layer.visibility.set', 'command.document.object.layer.policy.edit'].includes(operation) ? new Set(['payload.layerUid']) : null;
  }
  function rejectForbidden(value, seen, opaquePaths, at) {
    if (typeof value === 'string') {
      if (/^(data|blob):/i.test(value) && !(opaquePaths && opaquePaths.has(at))) throw new TypeError('raw or binary resource payload is forbidden');
      return;
    }
    if (value === null || ['number', 'boolean'].includes(typeof value)) return;
    if (typeof value !== 'object') throw new TypeError('request must contain JSON values only');
    if ((typeof ArrayBuffer !== 'undefined' && (value instanceof ArrayBuffer || ArrayBuffer.isView(value))) ||
        (typeof Buffer !== 'undefined' && Buffer.isBuffer && Buffer.isBuffer(value)) ||
        (typeof Blob !== 'undefined' && value instanceof Blob) ||
        (typeof ImageData !== 'undefined' && value instanceof ImageData) ||
        typeof value.getContext === 'function' || has(value, 'canvas')) {
      throw new TypeError('raw pixel, canvas, geometry, or binary resource payload is forbidden');
    }
    const visited = seen || new Set();
    if (visited.has(value)) throw new TypeError('cyclic payload is forbidden');
    visited.add(value);
    const child = (key) => at ? `${at}.${key}` : key;
    if (Array.isArray(value)) value.forEach((item, index) => rejectForbidden(item, visited, opaquePaths, child(index)));
    else {
      if (!plain(value)) throw new TypeError('unadmitted object payload is forbidden');
      Object.entries(value).forEach(([key, item]) => rejectForbidden(item, visited, opaquePaths, child(key)));
    }
    visited.delete(value);
  }
  function empty(payload, label) { exact(payload, [], [], label); }
  function target(payload, label) {
    exact(payload, ['stableTarget'], [], label);
    exact(payload.stableTarget, ['layerUid'], [], `${label}.stableTarget`);
    id(payload.stableTarget.layerUid, `${label}.stableTarget.layerUid`);
  }
  function transactionId(payload, label) {
    exact(payload, ['transactionId'], [], label);
    id(payload.transactionId, `${label}.transactionId`);
  }
  function objectUid(value) {
    if (typeof value !== 'string' || !value.length) throw new TypeError('object UID must be a nonempty opaque string');
  }
  function heldContext(id) {
    try { const c = typeof globalThis === 'object' ? globalThis.NemoNativeComponentContext : undefined; return typeof id === 'string' && !!id && !!c && typeof c.contextId === 'function' && c.contextId(globalThis) === id; } catch (_) { return false; }
  }
  function objectTarget(value) {
    exact(value, ['contextId', 'frameScope', 'layerUid', 'strokeId'], [], 'object target');
    // #2256: the scene root or the component context the workspace controller holds (the id the owner declared on enter); never free text.
    if (value.contextId !== 'scene-root' && !heldContext(value.contextId)) throw new TypeError('unsupported object context');
    objectUid(value.layerUid); objectUid(value.strokeId);
    exact(value.frameScope, ['kind', 'frame'], [], 'object frame scope');
    if (!['authored', 'reference'].includes(value.frameScope.kind)) throw new TypeError('unsupported object frame scope');
    frame(value.frameScope.frame);
  }
  function objectRecord(value) {
    if (vectorContract && plain(value) && value.family === vectorContract.FAMILY) return vectorContract.readRecord(value);
    exact(value, ['schemaVersion', 'family', 'target', 'geometry', 'fill'], [], 'object record');
    if (value.schemaVersion !== 1 || value.family !== 'closed-solid-fill-cubic-path') throw new TypeError('unsupported object family');
    objectTarget(value.target);
    const geometry = value.geometry;
    exact(geometry, ['kind', 'closed', 'coordinateSpace', 'handleSpace', 'segments'], [], 'object geometry');
    if (geometry.kind !== 'cubic-path' || geometry.closed !== true || geometry.coordinateSpace !== 'document-world' ||
        geometry.handleSpace !== 'relative' || !Array.isArray(geometry.segments) || geometry.segments.length < 2 ||
        geometry.segments.length > 256) throw new TypeError('unsupported object geometry');
    geometry.segments.forEach((segment) => {
      exact(segment, ['point', 'handleIn', 'handleOut'], [], 'object segment');
      [segment.point, segment.handleIn, segment.handleOut].forEach((point) => {
        exact(point, ['x', 'y'], [], 'object point');
        if (![point.x, point.y].every(Number.isFinite)) throw new TypeError('invalid object coordinates');
      });
    });
    exact(value.fill, ['kind', 'r', 'g', 'b', 'a'], [], 'object fill'); if (value.fill.kind !== 'solid' || !['r', 'g', 'b', 'a'].every((key) =>
      Number.isFinite(value.fill[key]) && value.fill[key] >= 0 && value.fill[key] <= 1)) throw new TypeError('unsupported object fill');
  }
  function projectSettingsPayload(payload) {
    exact(payload, ['command', 'action'], [], 'project settings');
    if (payload.command !== 'object.project.settings.edit') throw new TypeError('invalid project settings command');
    const action = payload.action;
    if (!plain(action)) throw new TypeError('project settings action must be an object');
    const fields = {setCanvasSize:['width','height'],setFps:['fps'],setCanvasBackground:['color'],setWorkArea:['inFrame','outFrame'],setTotalFrames:['frames'],trimToWorkArea:[]};
    if (!has(fields, action.kind)) throw new TypeError('unsupported project settings action');
    exact(action, ['kind', ...fields[action.kind]], [], 'project settings action');
    if (action.kind === 'setCanvasSize') {
      if (![action.width, action.height].every(v => Number.isInteger(v) && v > 0 && v <= 4294967295)) throw new TypeError('invalid canvas dimensions');
    } else if (action.kind === 'setCanvasBackground') {
      if (typeof action.color !== 'string' || !/^#?(?:[a-fA-F0-9]{3}|[a-fA-F0-9]{6}|[a-fA-F0-9]{8})$/.test(action.color)) throw new TypeError('invalid canvas background');
    } else if (!fields[action.kind].every(key => Number.isFinite(action[key]))) throw new TypeError('invalid numeric project setting');
  }
  function validatePayload(operation, payload, envelope) {
    if (operation === editOperation) return property.editPayload(payload);
    if (operation === readOperation) return property.readPayload(payload);
    if (operation === trackOperation) return property.trackPayload(payload);
    if (fontContract && fontContract.admitted(operation)) return fontContract.payload(operation, payload, envelope);
    if(operation==='query.document.object.property.metadata') property.metadataPayload(payload);
    else if (operation === 'query.document.object') {
      queryContract.payload(payload, { exact, revision, objectTarget });
    } else if (operation === 'query.document.object.layer.timing') {
      exact(payload, ['atRevision', 'documentSnapshotId', 'contextId', 'layerUid', 'frame'], ['view'], 'timing selector');
      if(has(payload,'view')&&!['range','placement','cells'].includes(payload.view))throw new TypeError('invalid timing view');
      revision(payload.atRevision, 'atRevision'); frame(payload.frame);
      ['documentSnapshotId', 'contextId', 'layerUid'].forEach(key => objectUid(payload[key]));
    } else if (operation === 'command.document.object.project.settings.edit') {
      projectSettingsPayload(payload);
    } else if (operation === 'command.document.object.layer.create') {
      exact(payload, ['command', 'name'], ['contextId'], 'object layer create'); if (has(payload, 'contextId')) objectUid(payload.contextId); // #2256: the entered component
      if (payload.command !== 'object.layer.create' || typeof payload.name !== 'string') throw new TypeError('invalid object layer create');
    } else if (['command.document.object.layer.visibility.set', 'command.document.object.layer.policy.edit'].includes(operation)) {
      const policy = operation === 'command.document.object.layer.policy.edit';
      exact(payload, policy ? ['command', 'layerUid', 'flag', 'value'] : ['command', 'layerUid', 'visible'], ['contextId'], 'object layer command'); if (has(payload, 'contextId')) objectUid(payload.contextId); // #2256
      // D37: the keyLock flag carries the layer key-lock mode (null clears); locked, shy and threeD stay booleans.
      const keyLock = policy && payload.flag === 'keyLock' && (payload.value === null || ['in', 'out', 'layer'].includes(payload.value));
      if (payload.command !== (policy ? 'object.layer.policy.edit' : 'object.layer.visibility.set') || !keyLock && typeof payload[policy ? 'value' : 'visible'] !== 'boolean' || policy && !keyLock && !['locked', 'shy', 'threeD'].includes(payload.flag)) throw new TypeError('invalid object layer command');
      objectUid(payload.layerUid);
    } else if (objectHistoryOperations.includes(operation)) { exact(payload, ['command'], ['steps'], 'object history command'); if (payload.command !== operation.slice('command.document.'.length) || has(payload, 'steps') && !(Number.isSafeInteger(payload.steps) && payload.steps >= 1)) throw new TypeError('invalid object history command'); } else if (operation === 'query.document.serialize' || operation === 'query.document.evaluate') {
      const evaluate = operation === 'query.document.evaluate';
      exact(payload, evaluate ? ['atRevision', 'contextId', 'frame'] : ['atRevision'], [], 'pinned read');
      revision(payload.atRevision, 'atRevision');
      if (evaluate) { id(payload.contextId, 'contextId'); frame(payload.frame); }
    } else if (operation === 'query.reproduction.report') {
      exact(payload, ['expectedContentRevision', 'expectedSequence'], [], 'report token');
      revision(payload.expectedContentRevision, 'expectedContentRevision'); revision(payload.expectedSequence, 'expectedSequence');
    } else if (operation === 'query.diagnostics.recent') empty(payload, operation);
    else if (operation === 'command.document.apply') {
      exact(payload, ['command', 'stableTarget', 'value'], [], 'command payload');
      if (payload.command !== 'layer.opacity.set') throw new TypeError('unsupported command');
      target({ stableTarget: payload.stableTarget }, 'command target');
      if (typeof payload.value !== 'number' || !Number.isFinite(payload.value) || payload.value < 0 || payload.value > 100) throw new TypeError('opacity value is invalid');
    } else if (operation === 'query.document.opacity') {
      exact(payload, ['stableTarget'], ['atRevision'], 'opacity query');
      target({ stableTarget: payload.stableTarget }, 'opacity query target');
      if (has(payload, 'atRevision')) revision(payload.atRevision, 'atRevision');
    } else if (operation === 'query.document.revision') {
      exact(payload, [], ['frame', 'contextId', 'viewGeneration'], 'revision query');
      if (has(payload, 'frame')) revision(payload.frame, 'frame');
      if (has(payload, 'contextId')) id(payload.contextId, 'contextId');
      if (has(payload, 'viewGeneration')) revision(payload.viewGeneration, 'viewGeneration');
    } else if (operation === 'query.document.snapshot.acquire') {
      exact(payload, [], ['atRevision'], 'snapshot query');
      if (has(payload, 'atRevision')) revision(payload.atRevision, 'atRevision');
    } else if (operation === 'transaction.begin') target(payload, 'transaction begin');
    else if (operation === 'transaction.update') {
      exact(payload, ['transactionId', 'value'], [], 'transaction update');
      id(payload.transactionId, 'transactionId');
      if (typeof payload.value !== 'number' || !Number.isFinite(payload.value) || payload.value < 0 || payload.value > 100) throw new TypeError('opacity value is invalid');
    } else if (['transaction.commit', 'transaction.cancel', 'transaction.status'].includes(operation)) transactionId(payload, operation);
    else if (['history.undo', 'history.redo'].includes(operation)) empty(payload, operation);
    else if (operation === 'job.export.png.begin') validateJobBegin(payload);
    else {
      exact(payload, ['jobId'], [], operation);
      id(payload.jobId, 'jobId');
    }
  }
  function validateJobBegin(payload) {
    exact(payload, ['contextId', 'quality', 'outputHandle', 'frames'], [], 'PNG begin');
    id(payload.contextId, 'contextId'); id(payload.outputHandle, 'outputHandle');
    if (payload.quality !== 'final') throw new TypeError('quality must be final');
    if (!Array.isArray(payload.frames) || payload.frames.length < 1 || payload.frames.length > 120) throw new TypeError('frames must be bounded');
    let prior = -1;
    payload.frames.forEach((frame) => {
      exact(frame, ['sourceFrame', 'geometryHandle'], [], 'PNG frame');
      revision(frame.sourceFrame, 'sourceFrame');
      if (frame.sourceFrame <= prior) throw new TypeError('sourceFrame values must be strictly ascending');
      prior = frame.sourceFrame;
      exact(frame.geometryHandle, ['resourceId', 'resourceVersion'], [], 'geometryHandle');
      id(frame.geometryHandle.resourceId, 'resourceId'); id(frame.geometryHandle.resourceVersion, 'resourceVersion');
    });
  }
  function validateRequest(value) {
    rejectForbidden(value, undefined, objectIdPaths(value && value.operation));
    exact(value, ['apiVersion', 'requestId', 'instanceId', 'documentId', 'operation', 'payload'], ['expectedRevision', 'cancelledBeforeDispatch'], 'request');
    if (value.apiVersion !== 2) throw new TypeError('apiVersion must be 2');
    ['requestId', 'instanceId', 'documentId'].forEach((key) => id(value[key], key));
    if (!operations.has(value.operation) && !(fontContract && fontContract.admitted(value.operation))) throw new TypeError('operation is not admitted');
    const needsRevision = requiredRevision.has(value.operation) || !!(fontContract && fontContract.requiresRevision(value.operation));
    if (needsRevision !== has(value, 'expectedRevision')) throw new TypeError(`${value.operation} has invalid expectedRevision presence`);
    if (needsRevision) revision(value.expectedRevision, 'expectedRevision');
    if (has(value, 'cancelledBeforeDispatch') && typeof value.cancelledBeforeDispatch !== 'boolean') throw new TypeError('cancelledBeforeDispatch must be boolean');
    validatePayload(value.operation, value.payload, value);
    const encoded = JSON.stringify(value);
    const encodedBytes = typeof TextEncoder === 'function' ? new TextEncoder().encode(encoded).length : unescape(encodeURIComponent(encoded)).length;
    const limit = Math.max(vectorContract ? vectorContract.requestByteLimit(value.operation) : 4096,
      fontContract && fontContract.requestByteLimit ? fontContract.requestByteLimit(value.operation) : 4096);
    if (typeof encoded !== 'string' || encodedBytes > limit) throw new TypeError(`request exceeds ${limit} encoded bytes`);
    return value;
  }
  function validateError(value) {
    exact(value, ['code', 'message'], ['details'], 'error');
    if (!commonErrors.has(value.code) || typeof value.message !== 'string') throw new TypeError('invalid dispatch error');
  }
  function validateJobReceipt(value) {
    exact(value, ['jobId', 'status', 'pinnedRevision', 'documentSnapshotId', 'progress', 'artifact', 'cleanup', 'externalEffectDisposition'], ['error'], 'JobReceipt');
    id(value.jobId, 'jobId'); id(value.documentSnapshotId, 'documentSnapshotId'); revision(value.pinnedRevision, 'pinnedRevision');
    if (!['running', 'succeeded', 'failed', 'cancelled'].includes(value.status) || typeof value.progress !== 'number' || value.progress < 0 || value.progress > 1) throw new TypeError('invalid job status or progress');
    if (!['none', 'contained', 'committed', 'indeterminate'].includes(value.externalEffectDisposition)) throw new TypeError('invalid external effect disposition');
    exact(value.cleanup, ['status'], ['error'], 'cleanup');
    if (!['not_required', 'pending', 'complete', 'failed'].includes(value.cleanup.status)) throw new TypeError('invalid cleanup status');
    if (value.artifact !== null) {
      exact(value.artifact, ['target', 'files'], [], 'artifact'); id(value.artifact.target, 'artifact.target');
      if (!Array.isArray(value.artifact.files) || value.artifact.files.some((file) => typeof file !== 'string')) throw new TypeError('artifact files are invalid');
    }
    for (const error of [value.cleanup.error, value.error]) if (error !== undefined) {
      exact(error, ['code', 'message'], ['details'], 'job error');
      if (!jobErrors.has(error.code) || typeof error.message !== 'string') throw new TypeError('invalid job error');
    }
  }
  function opacityVector(value, label) {
    if (!Array.isArray(value) || value.length !== 1 || typeof value[0] !== 'number' ||
        !Number.isFinite(value[0]) || value[0] < 0 || value[0] > 100) throw new TypeError(`${label} is invalid`);
  }
  function validateCurve(points) {
    if (!Array.isArray(points) || points.length !== opacityCurve.length) throw new TypeError('opacity curve is unsupported');
    points.forEach((point, index) => {
      exact(point, ['x', 'y'], [], 'opacity curve point');
      if (![point.x, point.y].every(Number.isFinite) || point.x !== opacityCurve[index][0] || point.y !== opacityCurve[index][1]) throw new TypeError('opacity curve is unsupported');
    });
  }
  function validateSerializedDocument(document) {
    exact(document, ['format', 'formatVersion', 'totalFrames', 'layers'], [], 'serialized document');
    if (document.format !== 'nemo.native-opacity-document' || document.formatVersion !== 1) throw new TypeError('serialized document format is invalid');
    frame(document.totalFrames); if (document.totalFrames === 0) throw new TypeError('serialized totalFrames must be positive');
    if (!Array.isArray(document.layers) || !document.layers.length) throw new TypeError('serialized layers must be nonempty');
    const ids = new Set();
    document.layers.forEach((layer) => {
      exact(layer, ['layerUid'], ['motionStatic', 'motion'], 'serialized layer'); id(layer.layerUid, 'layerUid');
      if (ids.has(layer.layerUid) || (!has(layer, 'motionStatic') && !has(layer, 'motion'))) throw new TypeError('serialized layer identity or motion is invalid');
      ids.add(layer.layerUid);
      if (has(layer, 'motionStatic')) {
        exact(layer.motionStatic, ['opacity'], [], 'motionStatic'); opacityVector(layer.motionStatic.opacity, 'motionStatic.opacity');
      }
      if (has(layer, 'motion')) {
        exact(layer.motion, ['opacity'], [], 'motion'); exact(layer.motion.opacity, ['keys'], [], 'motion.opacity');
        const keys = layer.motion.opacity.keys; if (!Array.isArray(keys) || !keys.length) throw new TypeError('opacity keys must be nonempty');
        let prior = -1;
        keys.forEach((key) => {
          exact(key, ['frame', 'v', 'curvePoints', 'hOut', 'hIn'], [], 'opacity key'); frame(key.frame);
          if (key.frame >= document.totalFrames || key.frame <= prior) throw new TypeError('opacity key frames must be strictly ascending and in range');
          prior = key.frame; opacityVector(key.v, 'opacity key value');
          validateCurve(key.curvePoints);
          if (![key.hOut, key.hIn].every((handle) => Array.isArray(handle) && handle.length === 2 && handle.every((part) => part === 0))) throw new TypeError('opacity curve is unsupported');
        });
      }
    });
  }
  function validateNativeObjectLayerTimingResult(value) {
    if(value&&value.kind==='layerRange')return property.rangeResult(value);if(value&&value.kind==='layerPlacement')return property.placementResult(value);if(value&&value.kind==='layerCells')return property.cellsResult(value);
    exact(value, ['instanceId', 'documentId', 'atRevision', 'documentSnapshotId', 'contextId', 'layerUid', 'frame',
      'cellKind', 'sourceFrame', 'hasContent', 'manualEdit'], [], 'timing result');
    id(value.instanceId, 'instanceId'); id(value.documentId, 'documentId'); revision(value.atRevision, 'atRevision');
    objectUid(value.documentSnapshotId); objectUid(value.layerUid); frame(value.frame);
    if (typeof value.contextId !== 'string' || !/^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(value.contextId) || typeof value.hasContent !== 'boolean' || typeof value.manualEdit !== 'boolean') throw new TypeError('invalid timing result');
    if (value.sourceFrame !== null) frame(value.sourceFrame);
    const valid = value.cellKind === 'unexposed' ? value.sourceFrame === null && !value.hasContent && !value.manualEdit
      : value.cellKind === 'held' ? value.sourceFrame !== null && value.sourceFrame < value.frame && !value.manualEdit
      : ['key', 'interpolated'].includes(value.cellKind) && value.sourceFrame === value.frame && (value.cellKind === 'interpolated' || !value.manualEdit);
    if (!valid) throw new TypeError('invalid timing exposure disposition');
  }
  function validateResult(value, operation) {
    if (operation === editOperation) return property.trackResult(value);
    if (operation === readOperation) return property.readResult(value);
    if (!operation) return;
    if (operation === trackOperation) return property.trackResult(value);
    if (fontContract && fontContract.admitted(operation)) return fontContract.result(operation, value);
    if(operation==='query.document.object.property.metadata') property.metadataResult(value);
    else if (operation === 'query.document.object') {
      queryContract.result(value, { exact, revision, objectUid, objectRecord });
    } else if (operation === 'query.document.object.layer.timing') {
      validateNativeObjectLayerTimingResult(value);
    } else if (operation === 'command.document.object.layer.create') {
      exact(value, ['applied', 'historyEntriesAdded', 'layerUid'], [], 'object layer create result');
      if (value.applied !== true || value.historyEntriesAdded !== 1) throw new TypeError('invalid layer creation disposition');
      objectUid(value.layerUid);
    } else if (['command.document.object.layer.visibility.set', 'command.document.object.project.settings.edit', 'command.document.object.layer.policy.edit'].includes(operation)) {
      exact(value, ['applied', 'historyEntriesAdded'], [], 'visibility result');
      if (typeof value.applied !== 'boolean' || value.historyEntriesAdded !== (value.applied ? 1 : 0) && !(operation === 'command.document.object.layer.policy.edit' && value.applied && value.historyEntriesAdded === 0)) throw new TypeError('invalid visibility disposition'); // #2520: the 3D switch saves a revision with no undo entry
    } else if (objectHistoryOperations.includes(operation)) { exact(value, ['applied', 'historyEntriesAdded'], [], 'object history result'); if (value.applied !== true || value.historyEntriesAdded !== 0) throw new TypeError('invalid object history disposition'); } else if (operation === 'query.diagnostics.recent') {
      exact(value, ['records', 'truncated'], [], 'diagnostics result');
      if (!Array.isArray(value.records) || value.records.length > 32 || typeof value.truncated !== 'boolean') throw new TypeError('invalid diagnostics bounds');
      let prior = 0;
      value.records.forEach((record) => {
        exact(record, ['sequence', 'operation', 'contentRevision', 'ok'],
          ['requestId', 'requestIdRedacted', 'targetId', 'errorCode'], 'diagnostics record');
        revision(record.sequence, 'sequence'); revision(record.contentRevision, 'contentRevision');
        if (record.sequence <= prior) throw new TypeError('diagnostics sequence must be strictly ascending');
        prior = record.sequence;
        if (!['command.document.apply', 'transaction.begin', 'transaction.update', 'transaction.commit',
          'transaction.cancel', 'history.undo', 'history.redo'].includes(record.operation) || typeof record.ok !== 'boolean') throw new TypeError('invalid diagnostics operation or status');
        if (has(record, 'requestId') === has(record, 'requestIdRedacted') ||
            (has(record, 'requestIdRedacted') && record.requestIdRedacted !== true)) throw new TypeError('invalid diagnostics redaction');
        for (const key of ['requestId', 'targetId']) if (has(record, key)) {
          id(record[key], key);
          if (/[:/]/.test(record[key])) throw new TypeError('diagnostics identifier must be redacted');
        }
        if (record.ok === has(record, 'errorCode') ||
            (has(record, 'errorCode') && !commonErrors.has(record.errorCode))) throw new TypeError('invalid diagnostics error code');
      });
    } else if (operation === 'query.reproduction.report') {
      exact(value, ['bundle', 'verifiedContentRevision', 'verifiedSequence'], [], 'report result');
      revision(value.verifiedContentRevision, 'verifiedContentRevision'); revision(value.verifiedSequence, 'verifiedSequence');
      if (!plain(value.bundle)) throw new TypeError('native bundle must be an object');
    } else if (operation === 'query.document.serialize') {
      exact(value, ['atRevision', 'documentSnapshotId', 'document'], [], 'serialize result');
      revision(value.atRevision, 'atRevision'); id(value.documentSnapshotId, 'documentSnapshotId');
      validateSerializedDocument(value.document);
    } else if (operation === 'query.document.evaluate') {
      exact(value, ['documentSnapshotId', 'documentId', 'contentRevision', 'contextId', 'frame', 'layers'], [], 'evaluate result');
      ['documentSnapshotId', 'documentId', 'contextId'].forEach((key) => id(value[key], key));
      revision(value.contentRevision, 'contentRevision'); frame(value.frame);
      if (!Array.isArray(value.layers)) throw new TypeError('evaluated layers must be an array');
      const seen = new Set();
      value.layers.forEach((layer) => {
        exact(layer, ['layerUid', 'value'], [], 'evaluated layer'); id(layer.layerUid, 'layerUid');
        if (seen.has(layer.layerUid) || typeof layer.value !== 'number' || !Number.isFinite(layer.value) || layer.value < 0 || layer.value > 100) throw new TypeError('invalid evaluated opacity');
        seen.add(layer.layerUid);
      });
    } else if (['command.document.apply', 'history.undo', 'history.redo'].includes(operation)) {
      exact(value, ['applied', 'historyEntriesAdded'], [], 'command result');
      if (typeof value.applied !== 'boolean' || ![0, 1].includes(value.historyEntriesAdded)) throw new TypeError('invalid command result');
    } else if (operation === 'query.document.opacity') {
      exact(value, ['atRevision', 'layerUid', 'value'], [], 'opacity result');
      revision(value.atRevision, 'atRevision'); id(value.layerUid, 'layerUid');
      if (typeof value.value !== 'number' || !Number.isFinite(value.value)) throw new TypeError('invalid opacity result');
    } else if (operation === 'query.document.revision') {
      exact(value, ['contentRevision', 'frame', 'contextId', 'viewGeneration'], [], 'revision result');
      revision(value.contentRevision, 'contentRevision');
      if (value.frame !== null) revision(value.frame, 'frame');
      if (value.contextId !== null) id(value.contextId, 'contextId');
      if (value.viewGeneration !== null) revision(value.viewGeneration, 'viewGeneration');
    } else if (operation === 'query.document.snapshot.acquire') {
      exact(value, ['atRevision', 'documentSnapshotId'], [], 'snapshot result');
      revision(value.atRevision, 'atRevision'); id(value.documentSnapshotId, 'documentSnapshotId');
    } else if (operation.startsWith('transaction.')) {
      exact(value, ['transactionId', 'baseRevision', 'workingGeneration', 'workingState', 'committedRevision', 'terminalDisposition', 'historyEntriesAdded'], [], 'transaction result');
      id(value.transactionId, 'transactionId'); revision(value.baseRevision, 'baseRevision'); revision(value.workingGeneration, 'workingGeneration');
      if (value.committedRevision !== null) revision(value.committedRevision, 'committedRevision');
      if (![null, 'succeeded', 'cancelled'].includes(value.terminalDisposition) || ![0, 1].includes(value.historyEntriesAdded)) throw new TypeError('invalid transaction disposition');
      exact(value.workingState, ['stableTarget', 'value'], [], 'workingState'); target({ stableTarget: value.workingState.stableTarget }, 'workingState target');
      if (typeof value.workingState.value !== 'number' || !Number.isFinite(value.workingState.value) || value.workingState.value < 0 || value.workingState.value > 100) throw new TypeError('invalid working opacity');
    } else if (operation.startsWith('job.export.png.')) validateJobReceipt(value);
  }
  function validateResponse(value, requestId, operation) {
    rejectForbidden(value, undefined, objectIdPaths(operation));
    if (objectHistoryOperations.includes(operation) || (fontContract && fontContract.admitted(operation)) || ['query.document.object', 'query.document.object.layer.timing', 'query.document.object.property.metadata', 'command.document.object.layer.visibility.set', 'command.document.object.layer.create',
    'command.document.object.project.settings.edit', 'command.document.object.layer.policy.edit', editOperation, trackOperation, readOperation, 'query.document.serialize', 'query.document.evaluate', 'query.diagnostics.recent', 'query.reproduction.report'].includes(operation)) {
      const encoded = JSON.stringify(value);
      const bytes = typeof TextEncoder === 'function' ? new TextEncoder().encode(encoded).length : unescape(encodeURIComponent(encoded)).length;
      const limit = fontContract && fontContract.responseByteLimit ? fontContract.responseByteLimit(operation) : 4096;
      if (bytes > limit) throw new TypeError(`response exceeds ${limit} encoded bytes`);
    }
    exact(value, ['apiVersion', 'requestId', 'instanceId', 'documentId', 'contentRevision', 'ok'], value.ok ? ['result'] : ['error'], 'response');
    if (value.apiVersion !== 2 || value.requestId !== requestId || typeof value.ok !== 'boolean') throw new TypeError('response identity is invalid');
    id(value.instanceId, 'instanceId'); id(value.documentId, 'documentId'); revision(value.contentRevision, 'contentRevision');
    if (value.ok) {
      if (!has(value, 'result') || has(value, 'error')) throw new TypeError('successful response must contain only result');
      validateResult(value.result, operation);
      if (operation === 'query.document.object' && (value.result.atRevision !== value.contentRevision ||
          value.result.documentSnapshotId !== `native-object:${value.documentId}:${value.result.atRevision}`)) throw new TypeError('object read snapshot mismatch');
      if (['query.document.object.layer.timing','query.document.object.property.metadata',readOperation].includes(operation) && (value.result.atRevision !== value.contentRevision ||
          value.result.instanceId !== value.instanceId || value.result.documentId !== value.documentId)) throw new TypeError('timing response identity mismatch');
    } else {
      if (!has(value, 'error') || has(value, 'result')) throw new TypeError('failed response must contain only error');
      validateError(value.error);
    }
    return value;
  }
  function clone(value) { return JSON.parse(JSON.stringify(value)); }
  function frame(value) {
    revision(value, 'frame');
    if (value > 4294967295) throw new TypeError('frame exceeds native u32 range');
  }
  function createNativeApplicationAdapter(label, transport) {
    id(label, 'port label');
    if (!transport || typeof transport.dispatch !== 'function') throw new TypeError('injected transport requires dispatch(request)');
    return Object.freeze({
      label,
      readProperty(request) {
        if (!request || request.operation !== readOperation) throw new TypeError('invalid property read operation');
        return this.dispatch(request);
      },
      editProperty(request) {
        if (!request || request.operation !== editOperation) throw new TypeError('invalid property edit operation');
        return this.dispatch(request);
      },
      editPropertyTrack(request) {
        if (!request || request.operation !== trackOperation) throw new TypeError('invalid property track operation');
        return this.dispatch(request);
      },
      editLayerPolicy(request) { if (!request || request.operation !== 'command.document.object.layer.policy.edit') throw new TypeError('invalid layer policy operation'); return this.dispatch(request); },
      dispatch(request) {
        validateRequest(request);
        const outbound = clone(request);
        return Promise.resolve(transport.dispatch(outbound)).then((response) => {
          validateResponse(response, outbound.requestId, outbound.operation);
          if (objectHistoryOperations.includes(outbound.operation) || ['query.document.object', 'query.document.object.layer.timing', 'query.document.object.property.metadata', 'command.document.object.layer.visibility.set', 'command.document.object.layer.create', 'command.document.object.project.settings.edit', 'command.document.object.layer.policy.edit', editOperation, trackOperation, readOperation].includes(outbound.operation)) {
            const replacement = !response.ok && response.error.code === 'wrong_document';
            if (response.instanceId !== outbound.instanceId || response.documentId !== outbound.documentId && !replacement) throw new TypeError('object response identity mismatch');
            if (response.ok && outbound.operation === 'query.document.object') {
              queryContract.correlate(outbound.payload, response.result, undefined, outbound.documentId);
            }
            if (response.ok && outbound.operation==='query.document.object.property.metadata') property.metadataCorrelated(outbound.payload,response.result);
            if (response.ok && outbound.operation === readOperation) property.readCorrelated(outbound.payload, response.result);
            if (response.ok && outbound.operation === 'query.document.object.layer.timing' &&
                (['atRevision', 'documentSnapshotId', 'contextId', 'layerUid', 'frame'].some(key => response.result[key] !== outbound.payload[key]) || (outbound.payload.view==='range')!==(response.result.kind==='layerRange') || (outbound.payload.view==='placement')!==(response.result.kind==='layerPlacement') || (outbound.payload.view==='cells')!==(response.result.kind==='layerCells'))) throw new TypeError('timing read selector mismatch');
            if (response.ok && (objectHistoryOperations.includes(outbound.operation) || outbound.operation === 'command.document.object.layer.create') &&
                response.contentRevision !== outbound.expectedRevision + 1) throw new TypeError(objectHistoryOperations.includes(outbound.operation) ? 'object history receipt revision mismatch' : 'creation receipt revision mismatch');
            if (response.ok && ['command.document.object.layer.visibility.set', 'command.document.object.project.settings.edit', 'command.document.object.layer.policy.edit', editOperation, trackOperation].includes(outbound.operation) &&
                response.contentRevision !== outbound.expectedRevision + (response.result.applied ? 1 : 0)) throw new TypeError('visibility receipt revision mismatch');
            if (response.ok && outbound.operation === 'command.document.object.layer.policy.edit' && response.result.applied && response.result.historyEntriesAdded === 0 && outbound.payload.flag !== 'threeD') throw new TypeError('invalid visibility disposition');
          }
          if (['query.diagnostics.recent', 'query.reproduction.report'].includes(outbound.operation) &&
              (response.instanceId !== outbound.instanceId || response.documentId !== outbound.documentId)) throw new TypeError('diagnostics response identity mismatch');
          if (outbound.operation === 'query.reproduction.report' && response.ok &&
              (response.contentRevision !== outbound.payload.expectedContentRevision ||
                response.result.verifiedContentRevision !== outbound.payload.expectedContentRevision ||
                response.result.verifiedSequence !== outbound.payload.expectedSequence)) throw new TypeError('report freshness mismatch');
          if (response.ok && ['query.document.serialize', 'query.document.evaluate'].includes(outbound.operation)) {
            const result = response.result, evaluate = outbound.operation === 'query.document.evaluate';
            if (response.instanceId !== outbound.instanceId || response.documentId !== outbound.documentId ||
                (evaluate ? result.contentRevision : result.atRevision) !== outbound.payload.atRevision ||
                (evaluate && (result.documentId !== outbound.documentId || result.contextId !== outbound.payload.contextId || result.frame !== outbound.payload.frame))) throw new TypeError('pinned read identity mismatch');
          }
          if (fontContract && fontContract.admitted(outbound.operation)) fontContract.correlate(outbound, response);
          return response;
        });
      },
    });
  }
  return Object.freeze({ createNativeApplicationAdapter, validateRequest, validateResponse });
}));
