'use strict';
const ProjectFile = require('../src/js/adapters/native-object-project-file.js');
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), vm = require('node:vm');
const C = require('../src/js/adapters/native-workspace-contract.js');
const copy = value => value === undefined ? undefined : JSON.parse(JSON.stringify(value));
function node(id = '') {
  const listeners = new Map(), names = new Set();
  const el = { id, style: {}, dataset: {}, children: [], parentNode: null, offsetWidth: 280, offsetHeight: 180,
    addEventListener(kind, fn) { if (!listeners.has(kind)) listeners.set(kind, []); listeners.get(kind).push(fn); },
    removeEventListener(kind, fn) { listeners.set(kind, (listeners.get(kind) || []).filter(f => f !== fn)); },
    fire(type, extra = {}) { const event = { type, target: el, clientX: 0, clientY: 0, preventDefault() {}, stopPropagation() {}, ...extra };
      for (const fn of [...(listeners.get(type) || [])]) fn.call(el, event); return event; },
    listenerCount() { return [...listeners.values()].reduce((n, list) => n + list.length, 0); },
    appendChild(child) { return this.insertBefore(child, null); },
    insertBefore(child, next) { if (child.parentNode) child.parentNode.children.splice(child.parentNode.children.indexOf(child), 1);
      const i = next ? this.children.indexOf(next) : -1; this.children.splice(i < 0 ? this.children.length : i, 0, child); child.parentNode = this; return child; },
    getBoundingClientRect() { return { left: 500, right: 900, top: 0, bottom: 400, width: 400, height: 400 }; },
    querySelectorAll(selector) { return this.children.filter(n => n.classList.contains('psec') && (!selector.includes('not') || !n.classList.contains('floating'))); },
    querySelector(selector) { return selector === '.phdr' ? this.header : null; },
    closest(selector) { return selector === '.phdr' && this.isHeader ? this : selector === '.psec' && names.has('psec') ? this : null; }
  };
  el.classList = { add(...values) { values.forEach(v => names.add(v)); }, remove(...values) { values.forEach(v => names.delete(v)); },
    contains: value => names.has(value), toggle(value, flag) { if (flag === undefined) flag = !names.has(value); if (flag) names.add(value); else names.delete(value); return flag; } };
  Object.defineProperty(el, 'nextSibling', { get() { const p = this.parentNode; return p && p.children[p.children.indexOf(this) + 1] || null; } });
  Object.defineProperty(el, 'parentElement', { get() { return this.parentNode; } });
  return el;
}
function actualOrder() {
  const wanted = ['adapters/native-workspace-ui.js', 'ui.js', 'timeline.js', 'motion.js',
    'adapters/native-workspace-contract.js', 'adapters/native-application.js', 'adapters/native-workspace-desktop.js'];
  const html = fs.readFileSync(require.resolve('../src/index.html'), 'utf8');
  const found = [...html.matchAll(/<script\b[^>]*src="js\/([^"\n]+)"[^>]*>/g)].map(m => m[1]).filter(x => wanted.includes(x));
  assert.deepEqual(found, wanted); return found;
}
// The actual dockable tools panel script on a controlled #top-area. Drop zones get fixed rectangles per edge.
function loadDock(elements, doc, body, context) {
  const top = node('top-area'), rects = { left: [0, 50], top: [100, 150], right: [1000, 1100], bottom: [200, 250] };
  Object.defineProperty(top, 'firstChild', { get() { return this.children[0] || null; } });
  top.appendChild(elements['tools-panel']); top.appendChild(elements['props-panel-resize']); body.appendChild(top); elements['top-area'] = top;
  doc.createElement = () => { const n = node(); n.remove = () => { if (n.parentNode) n.parentNode.children.splice(n.parentNode.children.indexOf(n), 1); n.parentNode = null; };
    n.querySelectorAll = selector => selector === '.tools-dock-zone' ? n.children : []; return n; };
  const append = top.appendChild.bind(top);
  top.appendChild = child => { append(child);
    if (child.id === 'tools-dock-zones') child.children.forEach(z => { const [a, b] = rects[z.dataset.dock]; z.getBoundingClientRect = () => ({ left: a, right: b, top: a, bottom: b }); });
    return child; };
  vm.runInContext(fs.readFileSync(require.resolve('../src/js/tools-panel-dock.js'), 'utf8'), context, { filename: 'tools-panel-dock.js' });
}
function dragDock(f, edge) {
  const handle = { closest: selector => selector === '#tools-panel-handle' ? handle : null };
  f.doc.fire('pointerdown', { target: handle }); const [a] = { left: [0], top: [100], right: [1000], bottom: [200] }[edge];
  f.doc.fire('pointermove', { clientX: a + 1, clientY: a + 1 }); f.doc.fire('pointerup', { clientX: a + 1, clientY: a + 1 });
}
// Controlled native metadata, resource-queue, DOM and file ports. These are not installed/native acceptance receipts.
async function fixture(initial, browser = false, dock = false, wait = false) {
  const ids = ['tl-resize', 'timeline-area', 'layer-panel-resize', 'layer-panel', 'tools-panel-resize', 'tools-panel', 'props-panel-resize', 'props-panel', 'props-panel-collapse-btn'];
  const elements = Object.fromEntries(ids.map(id => [id, node(id)])), events = node('window'), doc = node('document'), body = node('body');
  elements['layer-panel'].style.width = '180px'; elements['tools-panel'].style.width = '70px';
  elements['props-panel'].style.width = '300px'; elements['timeline-area'].style.height = '180px';
  for (const id of ['effects', 'transform']) {
    const sec = node(id); sec.classList.add('psec'); sec.header = node(); sec.header.isHeader = true; sec.header.textContent = id;
    sec.appendChild(sec.header); elements[id] = sec; elements['props-panel'].appendChild(sec);
  }
  doc.body = body; ids.forEach(id => body.appendChild(elements[id])); doc.getElementById = id => elements[id] || null;
  doc.createElement = () => node(); doc.querySelectorAll = selector => Object.values(elements).filter(n => n.classList.contains('psec') &&
    (!selector.includes('drag-over') || n.classList.contains('drag-over-sec')) && (!selector.includes('floating') || n.classList.contains('floating')));
  doc.querySelector = selector => doc.querySelectorAll(selector)[0] || null; doc.elementFromPoint = () => elements.transform;
  const storage = new Map(), notices = [], calls = [], history = [copy(initial)]; let historyAt = 0, revision = 0, serial = 0, running = 0;
  let queueHidden = false, metadata = copy(initial), active = true, refused = false, ticket = 1, held = null, tail = Promise.resolve(), controller, context;
  let info = { apiVersion: 2, available: true, kind: 'native-object', instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 0, documentSnapshotId: 's0',
    canvasW: 320, canvasH: 180, fps: 24, totalFrames: 40, layers: [{ layerUid: 'drawing', visible: true }] };
  const shown = pin => ({ ...pin, presentation: { ...pin, owner: 'native', status: 'presented', frame: 0, contextId: 'scene-root', viewGeneration: 1, workId: 'work-' + pin.documentSnapshotId } });
  const root = { document: doc, localStorage: { getItem: key => storage.has(key) ? storage.get(key) : null,
    setItem: (key, value) => storage.set(key, value), removeItem: key => storage.delete(key) }, Event: function (type) { this.type = type; },
    innerHeight: 900, innerWidth: 1200, state: {}, SM: { t: key => key }, showToast: text => notices.push(text),
    addEventListener: events.addEventListener.bind(events), removeEventListener: events.removeEventListener.bind(events),
    dispatchEvent: event => events.fire(event.type, event), syncPropsPanelCollapseTitle() {}, renderPropsPanelRail() {} };
  if (!browser) root.__TAURI__ = { core: {} };
  Object.defineProperty(root.state, 'workspace', { get() { throw Error('legacy workspace read'); }, set() { throw Error('legacy workspace write'); } });
  async function dispatch(q) {
    calls.push(copy(q)); if (held) { const gate = held; held = null; await gate; }
    const response = { apiVersion: 2, requestId: q.requestId, instanceId: info.instanceId, documentId: info.documentId, contentRevision: revision, ok: true };
    if (q.documentId !== info.documentId) { response.ok = false; response.error = { code: 'wrong_document', message: 'replaced' }; }
    else if (refused) { response.ok = false; response.error = { code: 'unavailable', message: 'refused' }; }
    else if (q.operation === C.READ) response.result = { instanceId: info.instanceId, documentId: info.documentId, atRevision: revision,
      documentSnapshotId: info.documentSnapshotId, contextId: 'scene-root', result: metadata === undefined ? { workspacePresent: false } : { workspacePresent: true, workspace: metadata } };
    else {
      assert.equal(q.operation, C.EDIT); assert.equal(q.expectedRevision, revision);
      const changed = metadata === undefined || !C.equal(metadata, copy(q.payload.action.workspace));
      if (changed) { metadata = copy(q.payload.action.workspace); revision++; history.splice(historyAt + 1); history.push(copy(metadata)); historyAt++; }
      response.contentRevision = revision; response.result = { applied: changed, historyEntriesAdded: Number(changed) };
    }
    return vm.runInContext('JSON.parse(' + JSON.stringify(JSON.stringify(response)) + ')', context);
  }
  const session = { info: () => info, isActive: () => active, requestId: () => 'workspace-' + (++serial), readSubscriptionGeneration: () => ticket,
    readPresentedObjectSession: refused => {
      if (queueHidden) { if (typeof refused === 'function') refused('queue-pending'); return null; }
      return active && !running ? shown(info) : null; },
    captureSaveSession() {
      const origin = info, observed = tail, generation = ticket;
      return async () => {
        await observed;
        return observed === tail && generation === ticket && origin === info ? session.readPresentedObjectSession() : null;
      };
    },
    runResourceCommand(fn) {
      running++; const job = tail.then(() => { const origin = info;
        return fn({ dispatch: q => root.NemoNativeApplicationAdapter.createNativeApplicationAdapter('workspace-ui', { dispatch }).dispatch(q),
          readPresentedObjectSession: () => active && running === 1 && origin === info ? shown(origin) : null,
          reconcile: async next => { assert.equal(next, revision); info = { ...info, contentRevision: revision, documentSnapshotId: 's' + revision };
            controller.willProject(info); assert.equal(ProjectFile.refreshLayerTable(browserRoot, info), true);
            controller.presented(info); return info; } });
      }).finally(() => { running--; if (controller) controller.presented(info); }); tail = job.catch(() => {}); return job;
    } };
  root.NemoNativeObjectProject = { desktop: () => session };
  root.NemoNativeObjectProjectFile = { projectionReadyForUI: (valueRoot, value) => active && !running && ProjectFile.projectionReadyForUI(valueRoot, value) };
  root.window = root; root.globalThis = root; context = vm.createContext(root);
  if (wait) { root.setTimeout = fn => setImmediate(fn); vm.runInContext(fs.readFileSync(require.resolve('../src/js/adapters/native-presentation-wait.js'), 'utf8'), context); }
  const browserRoot = vm.runInContext('globalThis', context);
  function project() { ProjectFile.projectView(browserRoot, info); }
  if (!browser) project();
  for (const file of actualOrder()) {
    let source = fs.readFileSync(require.resolve('../src/js/' + file), 'utf8');
    if (file === 'ui.js') {
      const start = source.indexOf("  var rh=document.getElementById('tl-resize')"), end = source.indexOf('\n\n  // No local FC', start);
      const dragStart = source.indexOf('  var secDrag='), dragEnd = source.indexOf('  // Rive-style scrubbable', dragStart);
      source = source.slice(start, end) + '\n' + source.slice(dragStart, dragEnd);
    } else if (file === 'timeline.js') {
      const start = source.indexOf('function togglePropsPanelCollapse(force){'), end = source.indexOf('\n// STATE-dependent', start);
      const register = source.match(/  if\(btn\)btn\.addEventListener\('click',function\(\)\{togglePropsPanelCollapse\(\);\}\);/);
      assert(register, 'use the actual original collapse-button callback');
      source = source.slice(start, end) + "\nvar btn=document.getElementById('props-panel-collapse-btn');\n" + register[0];
    } else if (file === 'motion.js') {
      const start = source.indexOf('  NemoNativeWorkspaceUI.bindMotion(window, {'), end = source.indexOf('  function propHasContent', start);
      const colStart = source.indexOf('        var column=NemoNativeWorkspaceUI.motionColumns('), colEnd = source.indexOf('        var snapRow', colStart);
      source = "var _motionColumnPreset='3d',panel=document.getElementById('layer-panel'),pop=document.createElement('div');\n" + source.slice(start, end) + source.slice(colStart, colEnd) + '\nwindow.fixtureColumn=column;';
    }
    vm.runInContext(source, context, { filename: file });
  }
  if (dock) loadDock(elements, doc, body, context);
  doc.fire('DOMContentLoaded'); controller = root.NemoNativeWorkspaceController;
  async function settled() { for (let i = 0; i < 25; i++) { await tail; await new Promise(resolve => setImmediate(resolve));
    if (!running) return; } throw Error('workspace queue did not settle'); }
  if (!browser) await settled();
  return { root, elements, events, doc, storage, calls, notices, session, controller, settled, metadata: () => copy(metadata),
    edits: () => calls.filter(q => q.operation === C.EDIT), checkpoints: () => history.length - 1,
    resize(kind, move = true) { const handle = elements[{ layer: 'layer-panel-resize', tools: 'tools-panel-resize', props: 'props-panel-resize', timeline: 'tl-resize' }[kind]];
      handle.fire('mousedown', { clientX: 100, clientY: 200 }); if (move) events.fire('mousemove', { clientX: 125, clientY: 170 }); events.fire('mouseup'); },
    hide(value) { queueHidden = value; }, refuse() { refused = true; }, hold() { let resolve; held = new Promise(r => resolve = r); return resolve; },
    fullInfo: () => info, projectionReady: value => ProjectFile.projectionReadyForUI(browserRoot, value),
    drift() { root.state.canvasW++; }, repairProjection: project,
    replace(value) { metadata = copy(value); revision++; info = { ...info, documentId: 'other', lifecycleGeneration: info.lifecycleGeneration + 1,
      contentRevision: revision, documentSnapshotId: 's' + revision }; controller.willProject(info); project(); controller.presented(info); },
    history(delta) { historyAt += delta; metadata = copy(history[historyAt]); revision++; info = { ...info, contentRevision: revision, documentSnapshotId: 's' + revision };
      controller.willProject(info); assert.equal(ProjectFile.refreshLayerTable(browserRoot, info), true);
      controller.presented(info); }, resubscribe() { ticket++; },
    unavailable() { active = false; }, column: root.fixtureColumn };
}
test('actual four resize callbacks capture at mouseup only; stationary mouseup never materializes absent workspace', async () => {
  for (const kind of ['timeline', 'layer', 'tools', 'props']) {
    const f = await fixture(); f.resize(kind, false); await f.settled(); assert.equal(f.edits().length, 0); assert.equal(f.metadata(), undefined);
    const handle = f.elements[{ timeline: 'tl-resize', layer: 'layer-panel-resize', tools: 'tools-panel-resize', props: 'props-panel-resize' }[kind]];
    handle.fire('mousedown', { clientX: 100, clientY: 200 }); f.events.fire('mousemove', { clientX: 125, clientY: 170 });
    assert.equal(f.edits().length, 0, 'mousemove has no workspace command'); f.events.fire('mouseup');
    await f.settled(); assert.equal(f.edits().length, 1, kind); assert.equal(f.checkpoints(), 1);
    assert.equal(f.metadata().propsPanelCollapsed, false); assert(Array.isArray(f.metadata().panelOrder));
  }
});
test('actual changed layout rolls back while pending then applies only confirmed native projection', async () => {
  const f = await fixture(), before = f.elements['layer-panel'].style.width, release = f.hold(); f.resize('layer');
  assert.equal(f.elements['layer-panel'].style.width, before); release(); await f.settled();
  assert.equal(f.elements['layer-panel'].style.width, f.metadata().layerPanelWidth); assert.equal(f.edits().length, 1);
  f.resize('layer', false); await f.settled(); assert.equal(f.edits().length, 1);
});
test('actual collapse and motion columns callbacks use the same native capture owner and restore suppression', async () => {
  const f = await fixture(); f.elements['props-panel-collapse-btn'].fire('click'); await f.settled();
  assert.equal(f.metadata().propsPanelCollapsed, true); f.column.select.value = 'compact'; f.column.select.fire('change'); await f.settled();
  assert.equal(f.metadata().motionColumns, 'compact'); assert.equal(f.elements['layer-panel'].dataset.motionColumns, 'compact');
  assert.equal(f.edits().length, 2); const count = f.edits().length;
  f.replace({ propsPanelCollapsed: false, motionColumns: 'unknown imported spelling', layerPanelWidth: '123.50px' }); await f.settled();
  assert.equal(f.elements['props-panel'].classList.contains('collapsed'), false);
  assert.equal(f.elements['layer-panel'].dataset.motionColumns, 'unknown imported spelling'); assert.equal(f.column.select.value, 'unknown imported spelling');
  assert.equal(f.edits().length, count, 'open/restore never capture');
});
test('actual docked section drop commits once and canceled floating drag cannot capture', async () => {
  const f = await fixture(), header = f.elements.effects.header;
  f.doc.fire('mousedown', { target: header, clientX: 520, clientY: 10 }); f.events.fire('mousemove', { clientX: 520, clientY: 220 });
  assert.equal(f.edits().length, 0); f.events.fire('mouseup', { clientX: 520, clientY: 220 }); await f.settled();
  assert.deepEqual(f.metadata().panelOrder, ['transform', 'effects']); assert.equal(f.edits().length, 1);
  f.doc.fire('mousedown', { target: header, clientX: 520, clientY: 10 }); f.events.fire('mousemove', { clientX: 20, clientY: 50 });
  f.events.fire('keydown', { key: 'Escape' }); f.events.fire('mouseup', { clientX: 20, clientY: 50 }); await f.settled(); assert.equal(f.edits().length, 1);
});
test('unavailable read, rejected edit, stale ticket and replacement cannot become absent or rewrite a project', async () => {
  const f = await fixture({ layerPanelWidth: '145px', panelOrder: null }); assert.equal(f.elements['layer-panel'].style.width, '145px');
  f.refuse(); f.resize('layer'); await f.settled(); assert.equal(f.metadata().layerPanelWidth, '145px'); assert.equal(f.checkpoints(), 0);
  const g = await fixture(); g.elements['layer-panel-resize'].fire('mousedown'); g.events.fire('mousemove', { clientX: 20 }); g.resubscribe();
  g.events.fire('mouseup'); await g.settled(); assert.equal(g.edits().length, 0);
  const h = await fixture(); h.elements['layer-panel-resize'].fire('mousedown'); h.events.fire('mousemove', { clientX: 20 }); h.replace({ layerPanelWidth: '99px' });
  h.events.fire('mouseup'); await h.settled(); assert.equal(h.edits().length, 0); assert.equal(h.elements['layer-panel'].style.width, '99px');
  const u = await fixture(); u.unavailable(); u.resize('layer'); await u.settled(); assert.equal(u.edits().length, 0);
  assert.equal(u.root.SMWorkspace.apply({ layerPanelWidth: '1px' }), false); assert.equal(u.elements['layer-panel'].style.width, '180px');
});
test('undo to absent preserves the original current-layout fallback without capture; redo projects only native data', async () => {
  const f = await fixture(); f.resize('layer'); await f.settled(); const width = f.elements['layer-panel'].style.width;
  f.history(-1); await f.settled(); assert.equal(f.metadata(), undefined); assert.equal(f.elements['layer-panel'].style.width, width); assert.equal(f.edits().length, 1);
  f.history(1); await f.settled(); assert.equal(f.elements['layer-panel'].style.width, f.metadata().layerPanelWidth); assert.equal(f.edits().length, 1);
});
test('cancel and disposal roll back transient geometry and remove native listeners/picker handlers', async () => {
  for (const kind of ['blur', 'pointercancel', 'mouseleave']) {
    const f = await fixture(); f.elements['tools-panel-resize'].fire('mousedown'); f.events.fire('mousemove', { clientX: 100 }); f.events.fire(kind);
    f.events.fire('mouseup'); await f.settled(); assert.equal(f.edits().length, 0); assert.equal(f.elements['tools-panel'].style.width, '70px');
    const before = f.events.listenerCount(); f.controller.dispose(); assert(f.events.listenerCount() < before); assert.equal(f.column.select.listenerCount(), 0);
  }
});
test('browser capture/apply retains original raw storage presentation semantics', async () => {
  const f = await fixture(undefined, true); f.resize('layer'); assert.equal(f.edits().length, 0);
  assert.equal(f.root.SMWorkspace.apply({ layerPanelWidth: '111px', timelineHeight: null, propsPanelCollapsed: false, motionColumns: '[]' }), true);
  assert.equal(f.elements['layer-panel'].style.width, '111px'); assert.equal(f.elements['timeline-area'].style.height, '180px');
  assert.equal(f.root.SMWorkspace.capture().motionColumns, '[]');
});
test('actual Save As keeps its acquired authoritative pin and cancel/failure add no workspace edit', async () => {
  const Files = require('../src/js/adapters/native-object-project-file.js');
  const Workflow = require('../src/js/application/native-object-save-as-workflow.js');
  for (const mode of ['cancel', 'picker-failure', 'save-failure', 'saved']) {
    const f = await fixture(), log = [], pin = f.session.info();
    f.root.SMWorkspace = { capture() { throw Error('Save must not capture a workspace'); } };
    const session = { ...f.session, blocksLegacy: () => true,
      acquirePin: async request => { log.push('pin'); return { apiVersion: 2, requestId: request.requestId, instanceId: pin.instanceId,
        documentId: pin.documentId, contentRevision: pin.contentRevision, ok: true, result: { atRevision: pin.contentRevision,
          documentSnapshotId: pin.documentSnapshotId, documentDigest: 'a'.repeat(64), byteCount: 99 } }; },
      savePinned: async request => { log.push('save'); assert.equal(request.documentSnapshotId, pin.documentSnapshotId);
        if (mode === 'save-failure') throw Error('controlled disk failure'); const { destinationPath, ...receipt } = request; return { ...receipt, byteCount: 99, published: true, cleanupPending: false }; } };
    const acknowledgement = { create: () => ({ begin: () => ({}), isCurrent: () => true,
      acknowledge: async (ticket, result) => ({ status: result.written.status, acknowledged: false }) }) };
    const file = Files.create(session, { readUI: () => ({}), commit: () => true, repaint() {}, notice() {},
      pick: async () => { log.push('picker'); if (mode === 'picker-failure') throw Error('controlled picker failure'); return mode === 'cancel' ? null : '/private/tmp/workspace-controlled-save.json'; } }, Workflow, acknowledgement);
    const result = await file.saveAs(); assert.equal(log[0], 'pin'); assert.equal(log[1], 'picker');
    assert.equal(result.status, { cancel: 'cancelled', 'picker-failure': 'refused', 'save-failure': 'indeterminate', saved: 'published-current' }[mode]);
    assert.equal(f.edits().length, 0); assert.equal(f.checkpoints(), 0); assert.equal(f.session.info().contentRevision, pin.contentRevision);
  }
});
test('oversized native record is unavailable rather than absent, and held old-owner completion cannot repaint replacement', async () => {
  const large = await fixture({ motionColumns: 'x'.repeat(4096) });
  assert.equal(large.controller.read(), null); large.resize('layer'); await large.settled(); assert.equal(large.edits().length, 0);
  const f = await fixture(), release = f.hold(); f.resize('layer'); await Promise.resolve();
  f.replace({ layerPanelWidth: '88px', motionColumns: 'data:raw saved value' }); release(); await f.settled();
  assert.equal(f.elements['layer-panel'].style.width, '88px'); assert.equal(f.metadata().layerPanelWidth, '88px');
  assert.equal(f.elements['layer-panel'].dataset.motionColumns, 'data:raw saved value'); assert.equal(f.checkpoints(), 0);
});

test('ordinary outside section drop retains transient floating presentation without a workspace command', async () => {
  const f = await fixture(), section = f.elements.effects;
  f.doc.fire('mousedown', { target: section.header, clientX: 520, clientY: 10 });
  f.events.fire('mousemove', { clientX: 20, clientY: 50 }); f.events.fire('mouseup', { clientX: 20, clientY: 50 }); await f.settled();
  assert.equal(section.classList.contains('floating'), true); assert.equal(f.edits().length, 0); assert.equal(f.metadata(), undefined);
});

test('replacement with truly absent workspace retires the old transient drag before preserving layout fallback', async () => {
  const f = await fixture(); f.elements['layer-panel-resize'].fire('mousedown'); f.events.fire('mousemove', { clientX: 50 });
  f.replace(undefined); f.events.fire('mouseup'); await f.settled();
  assert.equal(f.metadata(), undefined); assert.equal(f.elements['layer-panel'].style.width, '180px'); assert.equal(f.edits().length, 0);
});

test('workspace uses full project readiness and retains narrow immutable authority pins', async () => {
  const f = await fixture();
  assert.equal(f.projectionReady(f.fullInfo()), true);
  const origin = f.controller.read(); assert.ok(origin);
  assert.deepEqual(Object.keys(origin.info).sort(),
    ['contentRevision', 'documentId', 'documentSnapshotId', 'instanceId', 'lifecycleGeneration']);
  assert.equal(Object.isFrozen(origin.info), true);
  assert.equal(f.projectionReady(origin.info), false, 'identity pins cannot stand in for project metadata');
  const calls = f.calls.length;
  f.drift(); assert.equal(f.controller.read(), null);
  assert.equal(await f.controller.presented(), null); await f.settled();
  assert.equal(f.controller.read(), null);
  assert.equal(f.calls.length, calls, 'invalid full projection refuses before dispatch');
  assert.equal(f.edits().length, 0);
  f.repairProjection(); await f.controller.presented(); await f.settled();
  assert.ok(f.controller.read());
  assert.equal(f.edits().length, 0, 'restoring readiness does not replay a gesture');
});

test('actual tools dock drop captures toolsDock once, rolls back while pending, then projects only the confirmed native value', async () => {
  const f = await fixture(undefined, false, true), panel = f.elements['tools-panel'], release = f.hold();
  assert.equal(f.root.NemoToolsDock.read(), 'left'); dragDock(f, 'right');
  assert.equal(panel.classList.contains('tools-dock-right'), false, 'pending drop is a transient draft rolled back');
  assert.equal(f.storage.get('nemo-tools-dock'), 'left'); release(); await f.settled();
  assert.equal(f.metadata().toolsDock, 'right'); assert.equal(f.edits().length, 1); assert.equal(f.checkpoints(), 1);
  assert.equal(panel.classList.contains('tools-dock-right'), true); assert.equal(f.root.NemoToolsDock.read(), 'right');
  assert.equal(f.storage.get('nemo-tools-dock'), 'right');
  dragDock(f, 'right'); await f.settled(); assert.equal(f.edits().length, 1, 'same dock is unchanged: no command or checkpoint');
  dragDock(f, 'bottom'); await f.settled(); assert.equal(f.metadata().toolsDock, 'bottom'); assert.equal(f.checkpoints(), 2);
});
test('tools dock refusal rolls back to the previous dock and storage; reopen/undo project the saved dock without capture', async () => {
  const f = await fixture({ toolsDock: 'top' }, false, true), panel = f.elements['tools-panel'];
  assert.equal(panel.classList.contains('tools-dock-top'), true, 'open projects the saved dock');
  f.refuse(); dragDock(f, 'bottom'); await f.settled();
  assert.equal(f.root.NemoToolsDock.read(), 'top'); assert.equal(f.storage.get('nemo-tools-dock'), 'top'); assert.equal(f.metadata().toolsDock, 'top');
  assert.equal(f.checkpoints(), 0);
  const g = await fixture({ layerPanelWidth: '1px' }, false, true); dragDock(g, 'right'); await g.settled();
  g.history(-1); await g.settled(); assert.equal(g.root.NemoToolsDock.read(), 'left', 'undo to a record without toolsDock restores the default dock (#2256)');
  assert.equal(g.elements['tools-panel'].classList.contains('tools-dock-right'), false);
  g.replace({ toolsDock: 'left' }); await g.settled(); assert.equal(g.root.NemoToolsDock.read(), 'left');
  g.replace({ toolsDock: 'diagonal' }); await g.settled(); assert.equal(g.root.NemoToolsDock.read(), 'left', 'unknown saved spelling is ignored, never applied');
  assert.equal(g.edits().length, 1, 'projection never captures');
});
test('tools dock port refuses unknown spellings and capture omits toolsDock when no dock script is present', async () => {
  const f = await fixture(undefined, false, true);
  for (const bad of ['', 'diagonal', 'LEFT', null, 3]) assert.equal(f.root.NemoToolsDock.apply(bad), false);
  assert.equal(f.root.NemoToolsDock.read(), 'left');
  assert.equal(f.root.SMWorkspace.capture().toolsDock, 'left');
  const plain = await fixture(); assert.equal('toolsDock' in plain.root.SMWorkspace.capture(), false);
});

// #2372: a layout gesture whose origin is read while the native queue hides the presentation (queue-pending) waits for it instead of refusing.
const ticks = async (n = 6) => { for (let i = 0; i < n; i++) await new Promise(done => setImmediate(done)); };
test('queue-pending: a resize begun and released while the presentation is hidden captures once when it returns', async () => {
  const f = await fixture(undefined, false, false, true), before = f.elements['layer-panel'].style.width;
  f.hide(true); f.resize('layer'); await ticks(3);
  assert.equal(f.edits().length, 0); assert.deepEqual(f.notices, []); assert.equal(f.elements['layer-panel'].style.width, before);
  f.hide(false); await f.settled(); await ticks();
  assert.equal(f.edits().length, 1); assert.equal(f.checkpoints(), 1); assert.deepEqual(f.notices, []);
  assert.equal(f.elements['layer-panel'].style.width, f.metadata().layerPanelWidth);
});
test('queue-pending: a real change while the origin waits still refuses with no write', async () => {
  const f = await fixture(undefined, false, false, true);
  f.hide(true); f.resize('layer'); await ticks(2); f.replace({ layerPanelWidth: 222 }); f.hide(false); await f.settled(); await ticks();
  assert.equal(f.edits().length, 0); assert.equal(f.checkpoints(), 0); assert.equal(f.notices.length, 1);
});
test('queue-pending: a queue that never frees gives one notice and no write', async () => {
  const f = await fixture(undefined, false, false, true);
  f.hide(true); f.resize('layer'); await ticks(40);
  assert.equal(f.edits().length, 0); assert.equal(f.notices.length, 1);
});
// A window resize presents one more native frame (native-opacity-legacy-surface onWindowResize → renderPreview): the queue hides
// the presentation while it runs, then the presented port re-enters the controller. Applying a stored record fires that resize itself.
function presentsOnResize(f) {
  const seen = { previews: 0 };
  f.events.addEventListener('resize', () => {
    if (++seen.previews > 200) return; f.hide(true);
    setImmediate(() => { f.hide(false); f.controller.presented(); });
  });
  return seen;
}
test('collapse of a new project: applying the stored record does not refuse itself, and no present loop follows', async () => {
  const f = await fixture(undefined, false, false, true), seen = presentsOnResize(f);
  f.elements['props-panel-collapse-btn'].fire('click'); await f.settled(); await ticks(30);
  assert.equal(f.metadata().propsPanelCollapsed, true); assert.deepEqual(f.notices, [], 'a confirmed edit is not "unconfirmed"');
  assert.equal(f.elements['props-panel'].classList.contains('collapsed'), true);
  const after = seen.previews; await ticks(30); assert.equal(seen.previews, after, 'presentations settle: no resize/present loop');
  assert.ok(f.session.readPresentedObjectSession(), 'the canvas is presented (not busy) again');
  f.elements['props-panel-collapse-btn'].fire('click'); await f.settled(); await ticks(30);
  assert.equal(f.metadata().propsPanelCollapsed, false); assert.deepEqual(f.notices, [], 'the reopen is admitted too');
});
test('a project opened with a stored workspace applies it once instead of re-applying on every presentation', async () => {
  const f = await fixture({ layerPanelWidth: '145px' }, false, false, true), seen = presentsOnResize(f);
  f.controller.willProject(f.fullInfo()); f.controller.presented(); await f.settled(); await ticks(30);
  const after = seen.previews; await ticks(30); assert.equal(seen.previews, after); assert.ok(after < 5, 'previews: ' + after);
  f.resize('layer'); await f.settled(); await ticks(10); assert.equal(f.edits().length, 1); assert.deepEqual(f.notices, []);
});
// The desktop presented port fires after EVERY queue drain, the workspace read's own drain included (native-object-project-desktop.js).
test('a refused workspace change and a workspace read that keeps failing are not retried on every queue drain', async () => {
  const f = await fixture(undefined, false, false, true), reads = () => f.calls.filter(q => q.operation === C.READ).length;
  let drains = 0; f.session.runResourceQuery = fn => f.session.runResourceCommand(fn).finally(() => { if (++drains < 300) setImmediate(() => f.controller.presented()); });
  f.refuse(); f.resize('layer'); await f.settled(); f.controller.presented(); await ticks(40);
  assert.equal(f.edits().length, 1); assert.equal(f.checkpoints(), 0); assert.equal(f.notices.length, 1);
  const n = reads(); await ticks(40); assert.equal(reads(), n, 'no read/drain loop after the refusal'); assert.ok(n <= 3, 'reads: ' + n);
  assert.ok(f.session.readPresentedObjectSession(), 'the canvas is presented (not busy)');
});
test('a layer-column resize of a new project: same settle, no self-refusal and no present loop', async () => {
  const f = await fixture(undefined, false, false, true), seen = presentsOnResize(f);
  f.resize('layer'); await f.settled(); await ticks(30);
  assert.equal(f.elements['layer-panel'].style.width, f.metadata().layerPanelWidth); assert.deepEqual(f.notices, []);
  const after = seen.previews; await ticks(30); assert.equal(seen.previews, after, 'presentations settle');
  assert.ok(f.session.readPresentedObjectSession(), 'the canvas is presented (not busy) again');
  f.resize('timeline'); await f.settled(); await ticks(10); assert.equal(f.edits().length, 2); assert.deepEqual(f.notices, []);
});
