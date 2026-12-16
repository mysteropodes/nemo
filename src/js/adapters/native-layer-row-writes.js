/* #2371 U11: the writes of the native layer list rows (inline rename, delete, duplicate, drag reorder, colour label, folder
 * collapse, split into layers) over the pinned native project session, and the script's layer marker (#2354). Each method is
 * ONE typed request, so one user gesture is one revision and one history entry: rename / delete / duplicate / reorder go through
 * the layer lifecycle intent, the colour label is the declared layer.color.set, the folder chevron is the compositing edit,
 * "split into layers" is the declared layer.split and the marker is the declared layer.marker.add / layer.marker.edit. The adapter holds no document
 * state and has no fallback writer: an absent project, route or declaration is a typed refusal, and a layer uid the owner no
 * longer lists is refused as stale before anything is sent. Resolves {ok, applied, ...}. */
(function (root, factory) {
  const commonjs = typeof module === 'object' && module.exports;
  // The lifecycle intent is a sibling adapter: it is taken from the page globals (tests install it there), never imported.
  const Intent = root.NemoNativeObjectLayerLifecycleIntent;
  const Edit = commonjs ? require('./native-object-edit-contract.js') : root.NemoNativeObjectEditContract;
  const Command = commonjs ? require('./native-object-rig-command.js') : root.NemoNativeObjectRigCommand;
  const Contract = commonjs ? require('./native-object-rig-contract.js') : root.NemoNativeObjectRigContract;
  const api = factory(Intent, Edit, Command, Contract);
  if (commonjs) module.exports = api;
  else root.NemoNativeLayerRowWrites = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Intent, Edit, Command, Contract) {
  'use strict';
  const CONTEXT = 'scene-root', HEX = /^#[0-9a-fA-F]{6}$/;
  const refused = (code, extra) => Object.freeze(Object.assign({ ok: false, applied: false, code }, extra || {}));
  const applied = (r) => Object.freeze({ ok: true, applied: r.applied === true, layerUid: r.layerUid });
  const fromIntent = (r) => (r && r.ok === true ? applied(r) : refused(r && r.code || 'unavailable', { reason: r && r.reason || null }));
  const guarded = (fn) => Promise.resolve().then(fn).catch((e) => refused(e && typeof e.code === 'string' ? e.code : 'unavailable', { reason: e && e.reason || null, message: String(e && e.message || e) }));

  // session: the native project session (info, isActive, requestId, runResourceCommand). `hooks.compositing` answers the
  // compositing adapter, `hooks.labels` the two locale words the split names its pieces with and `hooks.frame` the playhead.
  const KINDS = ['null', 'effect', 'guide', 'folder', 'effector'];
  function create(session, hooks) {
    hooks = hooks || {};
    const intent = Intent.createLayerLifecycleIntent({
      pin: () => (session.isActive() ? session.info() : null),
      declared: (operation) => Edit.admitted(operation) && session.isActive() === true,
      requestId: (label) => session.requestId(label),
      submit: (request) => session.runResourceCommand(async (ctx) => {
        const response = await ctx.dispatch(request);
        if (response && response.ok === true) await ctx.reconcile(response.contentRevision);
        return response;
      }),
    });
    const commands = Command.create(session, 'layer-row', Contract, 4096);
    const rows = () => { const info = session.isActive() ? session.info() : null; return info && Array.isArray(info.layers) ? info.layers : []; };
    const has = (uid) => typeof uid === 'string' && rows().some((row) => row.layerUid === uid);
    const stale = (uids) => uids.filter((uid) => !has(uid));
    const sel = (selection) => ({ active: selection.active, selected: selection.selected.slice() });
    const gone = (uids) => refused('stale_selection', { ids: uids });

    return Object.freeze({
      rows, has,
      rename(layerUid, name) {
        if (typeof name !== 'string') return Promise.resolve(refused('invalid_request'));
        return guarded(() => intent.renameLayer({ layerUid, name }).then(fromIntent));
      },
      remove(selection) {
        const ids = [selection.active].concat(selection.selected);
        if (stale(ids).length) return Promise.resolve(gone(stale(ids)));
        if (rows().length <= 1) return Promise.resolve(refused('last_layer'));
        return guarded(() => intent.deleteLayers({ selection: sel(selection) }).then(fromIntent));
      },
      duplicate(layerUid) {
        if (!has(layerUid)) return Promise.resolve(gone([layerUid]));
        return guarded(() => intent.duplicateLayer({ layerUid }).then(fromIntent));
      },
      reorder(layerUids, gap, selection) {
        const ids = layerUids.concat([selection.active], selection.selected);
        if (stale(ids).length) return Promise.resolve(gone(stale(ids)));
        if (!Number.isFinite(gap)) return Promise.resolve(refused('invalid_request'));
        return guarded(() => intent.reorderLayers({ layerUids: layerUids.slice(), gap, selection: sel(selection) }).then(fromIntent));
      },
      // The colour label of a layer, or of the whole selection when the clicked layer is one of several selected (baseline applyLayerColor).
      recolor(layerUid, selected, hex) {
        const ids = [layerUid].concat(selected || []);
        if (stale(ids).length) return Promise.resolve(gone(stale(ids)));
        if (typeof hex !== 'string' || !HEX.test(hex.slice(0, 7))) return Promise.resolve(refused('invalid_request'));
        const body = { command: 'object.layer.color.set', layerUid, color: hex.slice(0, 7).toLowerCase() };
        if (selected && selected.length > 1) body.selected = selected.slice();
        return guarded(() => commands.execute(Contract.COLOR_SET, () => body).then(applied));
      },
      setFolderCollapsed(layerUid, collapsed) {
        const at = rows().findIndex((row) => row.layerUid === layerUid), comp = hooks.compositing && hooks.compositing();
        if (at < 0) return Promise.resolve(gone([layerUid]));
        if (!comp) return Promise.resolve(refused('unavailable'));
        return guarded(() => comp.setFolderCollapsed(at, collapsed === true).then(applied));
      },
      // #2371 D36: a Null, Effect, Guide, Folder or Effector layer, ONE layer.kind.create (so one revision and one history entry): `name` is
      // chosen by the caller, `children` are the layers a Null or Folder adopts, `target` the duplicator an Effector reads, `pos` an anchor.
      createKind(kind, name, options) {
        const o = options || {}, children = Array.isArray(o.children) ? o.children.slice() : [], frame = hooks.frame ? hooks.frame() : 0;
        if (!KINDS.includes(kind) || typeof name !== 'string' || !Number.isSafeInteger(frame) || frame < 0) return Promise.resolve(refused('invalid_request'));
        if (stale(children.concat(o.target ? [o.target] : [])).length) return Promise.resolve(gone(children.concat(o.target ? [o.target] : [])));
        const body = { command: 'object.layer.kind.create', kind, name, frame };
        if (children.length) body.children = children;
        if (o.target) body.target = o.target;
        if (Array.isArray(o.pos)) body.pos = o.pos.slice();
        return guarded(() => commands.execute(Contract.KIND_CREATE, () => body).then(applied));
      },
      // Folder membership: `moveIntoFolder` parents the layers to a folder; `leaveFolder` frees those that sit in one, and with a `gap`
      // also lands the block there (a drag-out drop), all in ONE layer.folder.reparent.
      moveIntoFolder(layerUids, folderUid) {
        const ids = layerUids.concat([folderUid]), frame = hooks.frame ? hooks.frame() : 0;
        if (stale(ids).length) return Promise.resolve(gone(stale(ids)));
        const body = { command: 'object.layer.folder.reparent', layerUids: layerUids.slice(), folderUid, frame };
        return guarded(() => commands.execute(Contract.FOLDER_REPARENT, () => body).then(applied));
      },
      leaveFolder(layerUids, gap, selection) {
        const ids = layerUids.concat(selection ? [selection.active].concat(selection.selected) : []), frame = hooks.frame ? hooks.frame() : 0;
        if (stale(ids).length) return Promise.resolve(gone(stale(ids)));
        const body = { command: 'object.layer.folder.reparent', layerUids: layerUids.slice(), folderUid: null, frame };
        if (selection) body.reorder = { gap, selection: sel(selection) };
        return guarded(() => commands.execute(Contract.FOLDER_REPARENT, () => body).then(applied));
      },
      // #2354: a layer marker (the baseline addLayerMarker), ONE layer.marker.add: the owner clamps the frame into the composition, keeps
      // one marker per frame (a marker already there is an unchanged no-op) and colours it with the layer's label.
      addMarker(layerUid, frame, name) {
        if (!has(layerUid)) return Promise.resolve(gone([layerUid]));
        if (!Number.isSafeInteger(frame) || frame < 0 || typeof name !== 'string') return Promise.resolve(refused('invalid_request'));
        const body = { command: 'object.layer.marker.add', layerUid, frame };
        if (name) body.name = name;
        return guarded(() => commands.execute(Contract.MARKER_ADD, () => body).then(applied));
      },
      // A drawn layer marker renamed, dragged or removed (the baseline renameMarker / startDrag / removeMarker): ONE layer.marker.edit,
      // `body` built by native-layer-marker-ui.js (layerUid, frame, occurrence?, edit, newFrame?, name?) for a scene layer.
      // `revision`: the revision of the range read the marker was drawn from; a newer one is stale_revision, since its frame + occurrence
      // address may now name another marker.
      editMarker(body, revision) {
        if (!body || body.command !== 'object.layer.marker.edit' || body.contextId !== undefined || !Number.isSafeInteger(revision)) return Promise.resolve(refused('invalid_request'));
        if (!has(body.layerUid)) return Promise.resolve(gone([body.layerUid]));
        return guarded(() => commands.execute(Contract.MARKER_EDIT, (pin) => {
          if (pin.contentRevision !== revision) throw Command.fault('stale_revision', 'The marker was drawn from an older revision');
          return Object.assign({}, body);
        }).then(applied));
      },
      // "Split into layers": one layer per shape of the playhead frame, named with the locale's shape and stroke words.
      split(layerUid, frame) {
        if (!has(layerUid)) return Promise.resolve(gone([layerUid]));
        const labels = hooks.labels && hooks.labels();
        if (!labels || !labels.shape || !labels.stroke || !Number.isInteger(frame) || frame < 0) return Promise.resolve(refused('invalid_request'));
        return guarded(() => intent.splitLayer({ contextId: CONTEXT, layerUid, frame, labels: { shape: labels.shape, stroke: labels.stroke } }).then(fromIntent));
      },
    });
  }
  return Object.freeze({ create });
}));
