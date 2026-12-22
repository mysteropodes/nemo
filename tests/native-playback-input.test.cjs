'use strict';
// What a user can do while a native document plays with late frames, against origin/main: an eye / lock / shy / 3D click changes the layer
// once and playback goes on; a wheel zoom goes on; a frame number typed in the field, a ruler press or a ruler drag stops and jumps.
// Real session, queue, revision transport, layer list, navigator, play clock and page handlers; the engine is a double that draws its
// preview requests one by one in the order they arrive, each taking `ms`.
const test = require('node:test'), assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const { extractFunction } = require('./fixtures/lib/sandbox.cjs');
const adapter = (name) => require('../src/js/adapters/' + name + '.js');
const Project = adapter('native-object-project'), Files = adapter('native-object-project-file'), UI = adapter('native-object-ui');
const Surface = adapter('native-opacity-motion-surface'), Tick = adapter('native-playback-tick'), Input = adapter('native-playback-input');
const source = (name) => fs.readFileSync(path.join(__dirname, '../src/js', name), 'utf8');
const between = (text, from, to) => { const i = text.indexOf(from), j = text.indexOf(to, i); assert.ok(i >= 0 && j > i, from); return text.slice(i, j); };
const timeline = source('timeline.js');
const page = 'var playInt=null,playRaf=null,nativePlayScheduler=null,_nativeFrameNavigator=null,nativeFlipPreview=null;\n' +
  ['startNativePlay', 'advancePlayFrame', 'startPlay', 'stopPlay'].map((name) => extractFunction(timeline, name)).join('\n') +
  extractFunction(source('app.js'), 'goToFrame') + extractFunction(source('tweens.js'), 'undo') + extractFunction(source('tools.js'), 'nativeViewportNavigation') +
  between(timeline, "document.getElementById('tl-cf').addEventListener('change'", '// "+" ') +
  between(source('tools.js'), "canvasEl.addEventListener('wheel'", '{passive:false});') + '{passive:false});\n' +
  between(source('ui.js'), 'var scrubbing=false,_scrubPending', '// Fill well toggle');

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function until(done, label, ms = 4000) {
  for (const end = Date.now() + ms; !done();) { if (Date.now() > end) assert.fail(label + ' did not happen'); await wait(2); }
}

class Element {
  constructor(tag) { this.tagName = tag.toUpperCase(); this.children = []; this.parentNode = null; this.dataset = {}; this.attrs = {}; this.on = {}; this.text = ''; this.value = ''; this.className = ''; this.disabled = false;
    this.style = { setProperty() {}, removeProperty() {}, getPropertyValue: () => '', getPropertyPriority: () => '' };
    const names = new Set(); this.classList = { add: (n) => names.add(n), remove: (n) => names.delete(n), contains: (n) => names.has(n), toggle: (n, v) => (v === undefined ? !names.has(n) : v) ? names.add(n) : names.delete(n) }; }
  get textContent() { return this.text + this.children.map((c) => c.textContent).join(''); }
  set textContent(v) { this.replaceChildren(); this.text = String(v); }
  appendChild(n) { this.children.push(n); n.parentNode = this; return n; }
  replaceChildren(...nodes) { this.children.forEach((c) => { c.parentNode = null; }); this.children = []; this.text = ''; nodes.forEach((n) => this.appendChild(n)); }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  removeAttribute(k) { delete this.attrs[k]; }
  addEventListener(type, fn) { (this.on[type] = this.on[type] || []).push(fn); }
  removeEventListener() {}
  querySelector() { return null; }
  querySelectorAll() { return []; }
  getBoundingClientRect() { return { left: 0, top: 0, width: 320, height: 180 }; }
  fire(type, event) { return (this.on[type] || []).map((fn) => fn.call(this, Object.assign({ type, target: this, button: 0, preventDefault() {}, stopPropagation() {} }, event))); }
  // A browser sends no click to a disabled button.
  click() { assert.equal(this.disabled, false, 'the button is disabled: ' + (this.attrs['aria-label'] || this.className)); return this.fire('click'); }
}

async function playing(ms, fps = 24) {
  const nodes = {}, listeners = {}, toasts = [], r = { shown: [], commands: [], toasts, inFlight: 0 };
  ['layer-list', 'frame-hdr', 'frame-grid', 'drawing-canvas', 'btn-shy', 'btn-play', 'tl-cf', 'fg-wrap', 'playhead', 'playhead-flag', 'info-frame', 'zoom-scrub'].forEach((id) => { nodes[id] = new Element('div'); });
  nodes['fg-wrap'].scrollLeft = 0;
  const document = Object.assign(new Element('document'), { activeElement: null, createElement: (tag) => new Element(tag), getElementById: (id) => nodes[id] || null, documentElement: Object.assign(new Element('html'), { clientWidth: 1280, clientHeight: 900 }) });
  // ---- the engine
  let installed = false, revision = 0, work = 0, drawing = Promise.resolve();
  const layers = [{ layerUid: 'a', name: 'A' }, { layerUid: 'b', name: 'B' }], undo = [];
  const info = () => ({ apiVersion: 2, instanceId: 'instance', documentId: 'document', lifecycleGeneration: 1, contentRevision: revision, documentSnapshotId: 's' + revision, documentDigest: 'a'.repeat(64), byteCount: 100,
    canvasW: 320, canvasH: 180, fps, totalFrames: 200, undoDepth: undo.length, redoDepth: 0, reference: null, layers: structuredClone(layers) });
  function commit(request, change) {
    assert.equal(request.expectedRevision, revision);
    if (request.payload.flag !== 'threeD') undo.push(structuredClone(layers)); // as in the engine: the 3D switch is a revision, not an undo step
    change(); if (r.alongside) r.alongside(layers); revision++;
    r.commands.push(request.payload);
    return { apiVersion: 2, requestId: request.requestId, instanceId: 'instance', documentId: 'document', contentRevision: revision, ok: true, result: { applied: true, historyEntriesAdded: request.payload.flag === 'threeD' ? 0 : 1 } };
  }
  async function invoke(command, args) {
    const q = args && (args.request || JSON.parse(args.requestJson));
    if (command === 'nemo_native_status' || command === 'nemo_native_object_client_status') return { ...info(), available: installed };
    if (command === 'nemo_native_object_bootstrap') { installed = true; return { ...info(), requestId: q.requestId, resourceCount: 0, viewportAvailable: false }; }
    if (command === 'nemo_native_revision_sync') return q.action === 'binding' ? { ...info(), subscriptionId: 'subscription' } : q.action === 'subscribe' ? q.binding : null;
    if (command === 'nemo_native_object_reference') return { ...info(), requestId: q.requestId };
    if (command === 'nemo_native_object_preview') {
      r.inFlight++;
      drawing = drawing.then(() => wait(ms));
      await drawing;
      r.inFlight--;
      const nav = q.navigation;
      if (r.refuse && q.contentRevision === r.refuse.revision) { const status = r.refuse.status; r.refuse = null; return { status }; }
      if (q.contentRevision !== revision) return { status: 'stale-discarded' };
      r.shown.push({ frame: q.frame, zoom: nav ? nav.zoom : 1, revision: q.contentRevision });
      return Object.assign({ status: 'presented', workId: 'w' + (++work), viewGeneration: work }, q.alphaChecker ? { alphaChecker: true } : {}, nav ? { view: projected(nav) } : {});
    }
    if (q.operation === 'command.document.object.layer.policy.edit') return commit(q, () => { const layer = layers.find((l) => l.layerUid === q.payload.layerUid); layer[q.payload.flag] = q.payload.value; if (layer.threeD === false) delete layer.threeD; });
    if (command === 'nemo_native_object_dispatch') {
      assert.deepEqual([q.payload.command, q.expectedRevision], ['object.undo', revision]);
      layers.splice(0, layers.length, ...undo.pop()); revision++;
      return { apiVersion: 2, requestId: q.requestId, instanceId: 'instance', documentId: 'document', contentRevision: revision, ok: true, result: {} };
    }
    if (q.operation === 'command.document.object.layer.visibility.set') return commit(q, () => { layers.find((l) => l.layerUid === q.payload.layerUid).visible = q.payload.visible; });
    return { apiVersion: 2, requestId: q.requestId, instanceId: 'instance', documentId: 'document', contentRevision: revision, ok: false, error: { code: 'unavailable', message: 'outside this test' } };
  }
  function projected(nav) {
    const z = nav.zoom, e = 160 - z * (160 + nav.pan[0]), f = 90 - z * (90 + nav.pan[1]), det = z * z;
    return { mode: 'canvas', cameraAvailable: false, navigation: nav, documentToComposition: [z, 0, 0, z, e, f], compositionToDocument: [z / det, 0, 0, z / det, -z * e / det, -z * f / det] };
  }
  // ---- the page
  // The page's own `window`: the adapters key their state by it.
  const context = vm.createContext({}), root = Object.assign(vm.runInContext('globalThis', context), {
    document, canvasEl: nodes['drawing-canvas'], performance, setTimeout, clearTimeout, clearInterval, MessageChannel: undefined, console, Promise, Math, Number, Object,
    requestAnimationFrame: (fn) => setTimeout(() => fn(performance.now()), 8), cancelAnimationFrame: (id) => clearTimeout(id),
    addEventListener: (type, fn) => { (listeners[type] = listeners[type] || []).push(fn); }, removeEventListener() {},
    devicePixelRatio: 1, FC: 10, _totalF: 200, selectedPaths: [], userLayers: [], _nodeSel: [], stageLayer: { visible: true }, paper: { view: { update() {} } },
    state: { currentFrame: 0, totalFrames: 200, fps, waIn: 0, waOut: 199, loopPlayback: true, playing: false, playDir: 1, appMode: 'drawing', tool: 'select', activeLayerIdx: 0, layers: [] },
    showToast: (text) => toasts.push(text),
    NemoNativeOpacityMotionSurface: Surface, NemoNativePlaybackTick: Tick, NemoNativePlaybackInput: Input, NemoNativeObjectProject: Project, NemoNativeObjectProjectFile: Files, NemoNativeObjectUI: UI,
    NemoNativeApplicationAdapter: adapter('native-application'), NemoApplicationMcpTransport: adapter('application-mcp'), NemoNativeLayerThreeD: adapter('native-layer-three-d'), NemoNativeViewportUnderlay: adapter('native-viewport-underlay'),
    __TAURI__: { core: { invoke }, event: { listen: async (name, fn) => { listeners[name] = [fn]; return () => {}; } } },
  });
  root.window = root;
  root.SM = { t: (k) => k, importJSON() { throw Error('legacy'); }, stopPlay: () => root.stopPlay(), goToFrame: (f) => root.goToFrame(f), toggleLayerLock() { throw Error('legacy'); }, toggleLayerShy() { throw Error('legacy'); }, toggleShyMode() { throw Error('legacy'); }, toggleLayerVis() { throw Error('legacy'); } };
  root.updateUI = (frameOnly) => Project.paintUI(root, frameOnly);
  Project.bindUIComposition(root, (base, policy) => ({ ...policy }));
  const session = Project.desktop(root);
  // The page's own entry to the session, as native-opacity-application.js publishes it.
  const ports = adapter('native-opacity-legacy-surface').desktopPorts(root, {}), app = (name) => require('../src/js/application/native-opacity-' + name + '.js');
  const surface = { installGuard() {}, wrap: () => () => {}, betweenPlayedFrames: ports.surface.betweenPlayedFrames, publish(_admission, cutover) { root.NemoNativeOpacityCutover = cutover; return () => {}; } };
  app('operations').create(new Proxy({}, { get: () => () => { throw Error('the old opacity route'); } }), { ...ports, surface }, app('contract'), app('viewport'), app('v1')).install();
  vm.runInContext(page, context);
  await session.openPath('/fake.json', { reveal: async (i) => { Files.projectView(root, i); }, commit: (i) => { Files.projectView(root, i); } });
  root.updateUI();
  await until(() => session.readPresentedObjectSession(), 'the opened frame');
  Object.assign(r, { root, session, state: root.state, field: nodes['tl-cf'], undo, layer: (i) => session.info().layers[i],
    button: (i, name) => { const row = nodes['layer-list'].children[i]; return name === '3d' ? row.children.find((c) => /motion-col-3d/.test(c.className)) : row.children[{ eye: 1, lock: 2, shy: 3 }[name]]; },
    wheel: (deltaY) => nodes['drawing-canvas'].fire('wheel', { clientX: 160, clientY: 90, deltaY }),
    ruler: (type, frame) => type === 'mousedown' ? nodes['frame-hdr'].fire(type, { clientX: frame * 10 + 5 }) : listeners[type].forEach((fn) => fn({ clientX: frame * 10 + 5 })),
    // The next moment a played frame is on its way to the engine, as it nearly always is with late frames.
    late: () => until(() => r.inFlight === 1, 'a played frame on its way'),
    played: async (count) => { const from = r.shown.length; await until(() => r.shown.length >= from + count, count + ' more frames'); } });
  root.startPlay();
  await r.played(2);
  r.stop = async () => { if (root.state.playing) root.stopPlay(); await until(() => r.inFlight === 0 && session.readPresentedObjectSession(), 'the last frame'); await wait(20); };
  return r;
}
const goesOn = async (r) => {
  await r.played(3);
  assert.equal(r.state.playing, true, 'playback goes on');
  const frames = r.shown.map((s) => s.frame);
  assert.deepEqual(frames, frames.slice().sort((a, b) => a - b), 'and never steps back');
  assert.deepEqual(r.toasts, []);
};

for (const ms of [20, 45, 100]) {
  test(`${ms} ms per frame: eye, lock, shy and 3D clicks during Play apply once each and playback goes on`, async (t) => {
    const r = await playing(ms);
    t.after(r.stop);
    for (const [name, read] of [['eye', (l) => l.visible === false], ['lock', (l) => l.locked === true], ['shy', (l) => l.shy === true], ['3d', (l) => l.threeD === true]]) {
      const commands = r.commands.length, steps = r.undo.length;
      await r.late();
      r.button(1, name).click();
      await until(() => read(r.layer(1)), name);
      await goesOn(r);
      assert.equal(r.commands.length, commands + 1, name + ': one command');
      assert.equal(r.undo.length, steps + (name === '3d' ? 0 : 1), name + ': the undo step of the same click with playback stopped');
      assert.equal(r.shown.at(-1).revision, r.commands.length, 'the frames show the edit');
    }
  });
  test(`${ms} ms per frame: two quick clicks are two changes, in order`, async (t) => {
    const r = await playing(ms);
    t.after(r.stop);
    await r.late();
    r.button(0, 'lock').click(); r.button(0, 'lock').click(); r.button(1, 'eye').click(); r.button(1, 'eye').click(); r.button(1, 'eye').click();
    await until(() => r.commands.length === 5, 'five commands');
    await goesOn(r);
    assert.deepEqual(r.commands.map((c) => c.flag ? c.value : c.visible), [true, false, false, true, false]);
  });
  test(`${ms} ms per frame: Undo during Play takes the click back in one step and playback goes on`, async (t) => {
    const r = await playing(ms);
    t.after(r.stop);
    await r.late();
    r.button(1, 'eye').click(); r.button(1, 'lock').click();
    r.root.undo();
    await until(() => r.session.info().contentRevision === 3, 'the undo');
    await goesOn(r);
    assert.deepEqual([r.layer(1).visible, r.layer(1).locked, r.undo.length], [false, undefined, 1]);
  });
  test(`${ms} ms per frame: Stop or a jump right after a click loses neither`, async (t) => {
    const r = await playing(ms);
    t.after(r.stop);
    await r.late();
    r.button(0, 'lock').click();
    r.root.stopPlay();
    const at = r.state.currentFrame;
    await until(() => r.layer(0).locked === true, 'the lock');
    await until(() => r.session.readPresentedObjectSession(), 'the stopped frame');
    assert.deepEqual([r.state.playing, r.state.currentFrame, r.shown.at(-1).frame, r.commands.length], [false, at, at, 1]);
    r.root.startPlay();
    await r.played(2); await r.late();
    r.button(0, 'eye').click();
    await until(() => r.commands.length === 2, 'the eye command'); // the edit is with the engine, its frame is not drawn yet
    r.ruler('mousedown', 120); r.ruler('mouseup', 120);
    await until(() => r.state.currentFrame === 120, 'the jump');
    await until(() => r.session.readPresentedObjectSession(), 'the jumped frame');
    assert.deepEqual([r.state.playing, r.shown.at(-1).frame, r.layer(0).visible], [false, 120, false]);
    assert.deepEqual(r.toasts, []);
  });
  test(`${ms} ms per frame: a click while the last frame is still on its way after Stop applies once, without a message`, async (t) => {
    const r = await playing(ms);
    t.after(r.stop);
    for (const [name, read] of [['eye', (l) => l.visible === false], ['lock', (l) => l.locked === true], ['shy', (l) => l.shy === true], ['3d', (l) => l.threeD === true]]) {
      const commands = r.commands.length, steps = r.undo.length;
      if (!r.state.playing) { r.root.startPlay(); await r.played(2); }
      await r.late();
      r.root.stopPlay();
      const at = r.state.currentFrame;
      r.button(1, name).click();
      await until(() => read(r.layer(1)), name);
      await until(() => r.session.readPresentedObjectSession(), 'the edited frame'); await wait(2 * ms);
      assert.deepEqual([r.state.playing, r.state.currentFrame, r.shown.at(-1)], [false, at, { frame: at, zoom: 1, revision: r.commands.length }], name);
      assert.deepEqual([r.commands.length, r.undo.length], [commands + 1, steps + (name === '3d' ? 0 : 1)], name);
    }
    assert.deepEqual(r.toasts, []);
  });
  test(`${ms} ms per frame: a click with playback stopped, then Play before its frame is drawn, loses neither`, async (t) => {
    const r = await playing(ms);
    t.after(r.stop);
    for (const [name, read] of [['eye', (l) => l.visible === false], ['lock', (l) => l.locked === true], ['shy', (l) => l.shy === true], ['3d', (l) => l.threeD === true]]) {
      for (const pause of [0, 5, ms / 2, ms, 1.5 * ms]) {
        await r.stop();
        const commands = r.commands.length, before = read(r.layer(1));
        r.button(1, name).click();
        if (pause) await wait(pause);
        r.root.startPlay();
        await until(() => r.commands.length === commands + 1, name + ' ' + pause);
        await r.played(3);
        assert.deepEqual([r.state.playing, read(r.layer(1)), r.shown.at(-1).revision, r.toasts], [true, !before, r.commands.length, []], name + ' ' + pause);
      }
    }
  });
  test(`${ms} ms per frame: wheel zoom during Play zooms every tick and playback goes on`, async (t) => {
    const r = await playing(ms);
    t.after(r.stop);
    for (let i = 0; i < 12; i++) { r.wheel(-100); await wait(16); }
    await goesOn(r);
    assert.ok(Math.abs(r.shown.at(-1).zoom - 1.1 ** 12) < 1e-6, 'every tick counts: ' + r.shown.at(-1).zoom);
    assert.deepEqual(r.commands, []);
  });
  test(`${ms} ms per frame: a number typed in the frame field stays while it is typed, then stops and jumps`, async (t) => {
    const r = await playing(ms);
    t.after(r.stop);
    r.root.document.activeElement = r.field;
    r.field.value = '1';
    await r.played(3);
    assert.equal(r.field.value, '1', 'playback does not write over it');
    r.field.value = '150';
    await r.late();
    r.field.fire('change');
    await until(() => r.state.currentFrame === 149, 'the jump');
    await until(() => r.session.readPresentedObjectSession(), 'the jumped frame');
    assert.deepEqual([r.state.playing, r.shown.at(-1).frame, Number(r.field.value)], [false, 149, 150]);
    assert.deepEqual(r.toasts, []);
  });
  test(`${ms} ms per frame: a ruler press or drag during Play stops and lands where the pointer is`, async (t) => {
    const r = await playing(ms);
    t.after(r.stop);
    await r.late();
    r.ruler('mousedown', 90);
    assert.equal(r.state.playing, false);
    for (let frame = 91; frame <= 110; frame++) { r.ruler('mousemove', frame); await wait(4); }
    r.ruler('mouseup', 110);
    await until(() => r.state.currentFrame === 110, 'the scrub');
    await until(() => r.session.readPresentedObjectSession(), 'the scrubbed frame');
    assert.deepEqual([r.shown.at(-1).frame, r.toasts], [110, []]);
  });
}
test('Ctrl+L and the menu shy wait during Play for the layer they were asked for, whatever row it is on by then', async (t) => {
  const r = await playing(45);
  t.after(r.stop);
  await r.late();
  r.alongside = (layers) => { r.alongside = null; layers.reverse(); };
  r.button(0, 'eye').click(); r.root.SM.toggleLayerLock(1); r.root.SM.toggleLayerShy();
  r.state.activeLayerIdx = 1;
  await until(() => r.commands.length === 3, 'three commands');
  await goesOn(r);
  assert.deepEqual(r.commands.map((c) => [c.layerUid, c.flag || 'visible']), [['a', 'visible'], ['b', 'locked'], ['a', 'shy']]);
});
test('a click just after playback ends by itself applies, on the last frame', async (t) => {
  const r = await playing(45);
  t.after(r.stop);
  r.state.loopPlayback = false; r.state.waOut = r.state.currentFrame + 4;
  await until(() => !r.state.playing, 'the end');
  r.button(0, 'eye').click();
  await until(() => r.layer(0).visible === false, 'the eye');
  await until(() => r.session.readPresentedObjectSession(), 'the last frame');
  assert.deepEqual([r.state.playing, r.shown.at(-1), r.toasts], [false, { frame: r.state.waOut, zoom: 1, revision: 1 }, []]);
});
test('a click that waits when another document is opened is said, not lost in silence', async (t) => {
  const r = await playing(45), { desktop } = r.root.NemoNativeObjectProject;
  t.after(r.stop);
  await r.late();
  r.root.NemoNativeObjectProject = { ...r.root.NemoNativeObjectProject, desktop };
  r.button(0, 'eye').click(); r.root.SM.toggleLayerLock(1);
  r.root.NemoNativeObjectProject.desktop = () => null;
  await until(() => r.toasts.length === 2, 'both notices');
  r.root.NemoNativeObjectProject.desktop = desktop;
  assert.deepEqual(r.toasts, ['Native layer visibility was not confirmed.', 'Native layer policy was not confirmed.']);
  assert.deepEqual(r.commands, []);
});
for (const status of ['failed-validation', 'deferred-timeout', 'stale-discarded']) {
  test(`Play starts at once after a click whose picture was answered with ${status}`, async (t) => {
    const r = await playing(20);
    t.after(r.stop);
    for (const name of ['eye', 'lock']) {
      await r.stop();
      const commands = r.commands.length;
      r.refuse = { status, revision: commands + 1 };
      r.button(1, name).click();
      await until(() => r.commands.length === commands + 1 && !r.refuse, name + ' and its failed picture');
      await wait(200);
      assert.equal(r.session.readPresentedObjectSession(), null, 'nothing is on screen and nothing is on its way');
      const from = r.shown.length, start = Date.now();
      r.root.startPlay();
      await until(() => r.shown.length > from, name + ': a frame');
      assert.ok(Date.now() - start < 1000, name + ': ' + (Date.now() - start) + ' ms');
      r.toasts.length = 0;
    }
  });
}
test('a click right after a click, Play and Stop is applied too', async (t) => {
  const r = await playing(45);
  t.after(r.stop);
  for (const [play, stop, click] of [[0, 0, 0], [0, 0, 20], [5, 0, 0], [5, 10, 50], [5, 30, 20], [20, 0, 20]]) {
    await r.stop();
    const commands = r.commands.length, was = r.layer(1);
    r.button(1, 'lock').click();
    if (play) await wait(play);
    r.root.startPlay();
    if (stop) await wait(stop);
    r.root.stopPlay();
    if (click) await wait(click);
    r.button(1, '3d').click();
    await until(() => r.commands.length === commands + 2, 'both, ' + [play, stop, click]);
    await r.stop();
    assert.deepEqual([r.layer(1).locked === true, r.layer(1).threeD === true, r.toasts], [was.locked !== true, was.threeD !== true, []], String([play, stop, click]));
  }
});
test('a view change while the picture of a click is being drawn does not make the click report a failure', async (t) => {
  const r = await playing(45);
  t.after(r.stop);
  for (const name of ['eye', 'lock']) {
    await r.stop();
    const commands = r.commands.length;
    const work = r.button(1, name).click()[0];
    await until(() => r.commands.length === commands + 1 && r.inFlight === 1, name + ' being drawn');
    r.state.previewAlphaBg = name === 'eye'; r.session.renderPreview(r.state.currentFrame);
    await until(() => r.inFlight === 0 && r.session.readPresentedObjectSession(), 'the frame in the new view');
    assert.deepEqual([!!await work, r.shown.at(-1).revision, r.toasts], [true, r.commands.length, []], name);
  }
});
test('a zoom between two frames of a slow document is drawn at once, on the frame that is on screen', async (t) => {
  const r = await playing(20, 2);
  t.after(r.stop);
  await until(() => r.inFlight === 0, 'a pause between two frames');
  const drawn = r.shown.length, frame = r.shown.at(-1).frame;
  r.wheel(-100);
  await until(() => r.shown.length > drawn, 'the zoomed frame', 200);
  assert.deepEqual(r.shown.at(-1), { frame, zoom: 1.1, revision: 0 });
  await goesOn(r);
});
