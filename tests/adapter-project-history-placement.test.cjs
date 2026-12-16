'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const { plan, create, bind } = require('../src/js/adapters/project-history-placement.js');
function deferred() { let resolve, reject; const promise = new Promise((done, fail) => { resolve = done; reject = fail; }); return { promise, resolve, reject }; }
test('actual History callback retains original seconds, minutes and rounded hours labels', () => {
  const source = fs.readFileSync('src/js/project.js', 'utf8');
  const match = source.match(/function relTime\(ts\)\s*\{[\s\S]*?\n  \}/);
  assert.ok(match, 'one named formatter is wired into the History adapter');
  assert.match(source, /relTime:\s*relTime\b/);
  const now = 10_000_000;
  // The baseline French wording comes back through the fr table (i18n-native-labels.js); English is the sentence itself.
  const fr = require('../src/js/adapters/i18n-native-labels.js').fr;
  const formatIn = (t) => vm.runInNewContext('(' + match[0] + ')', { Date: { now: () => now }, Math, SM: { t } });
  const format = formatIn((k) => fr[k] || k), english = formatIn((k) => k);
  for (const [seconds, expected, en] of [[-1, 'il y a 0s', '0s ago'], [0, 'il y a 0s', '0s ago'], [59, 'il y a 59s', '59s ago'],
    [60, 'il y a 1 min', '1 min ago'], [3540, 'il y a 59 min', '59 min ago'], [3600, 'il y a 1h', '1h ago'],
    [3660, 'il y a 1h1min', '1h1min ago'], [5400, 'il y a 2h30min', '2h30min ago'], [7200, 'il y a 2h', '2h ago']]) {
    assert.equal(format(now - seconds * 1000), expected);
    assert.equal(english(now - seconds * 1000), en);
  }
});
function harness() {
  const events = []; let available = 900, context = 'document-A/revision-2';
  const ports = {
    measure: () => ({ available, height: 600 }),
    reserve: width => { events.push(['reserve', width]); return true; },
    release: () => events.push('release'), show: () => events.push('show'), hide: () => events.push('hide'),
    loading: () => events.push('loading'), enable: value => events.push(['enable', value]),
    present: async () => { events.push('presented'); }, context: () => context,
    list: async () => [{ path: 'version40.json', ts: 100 }],
    render: rows => events.push(['rows', rows]),
    confirm: async () => true, restore: async () => false, notice: message => events.push(['notice', message]),
  };
  return { ports, events, controller: create(ports), set available(v) { available = v; }, set context(v) { context = v; } };
}
test('column allocation preserves at least 160px native width and supports a bounded narrow layout', () => {
  assert.deepEqual(plan({ available: 900, height: 600 }), { width: 340 });
  assert.deepEqual(plan({ available: 410, height: 250 }), { width: 234 });
  for (const bounds of [{ available: 395, height: 600 }, { available: 900, height: 199 }, { available: NaN, height: 600 }]) assert.equal(plan(bounds), null);
});
test('controls and version list wait for presentation; close releases temporary layout', async () => {
  const h = harness(), frame = deferred(); h.ports.present = () => frame.promise;
  const pending = h.controller.open();
  assert.equal(h.events.some(e => Array.isArray(e) && e[0] === 'rows'), false);
  assert.equal(await h.controller.restore('version40.json'), false);
  frame.resolve(); assert.equal(await pending, true);
  assert.ok(h.events.find(e => Array.isArray(e) && e[0] === 'rows'));
  assert.equal(await h.controller.close(), true);
  assert.ok(h.events.includes('release')); assert.ok(h.events.includes('hide'));
});
test('closing while listing cannot republish stale rows', async () => {
  const h = harness(), rows = deferred(); h.ports.list = () => rows.promise;
  const pending = h.controller.open(); await new Promise(done => setImmediate(done));
  await h.controller.close(); rows.resolve([{ path: 'late.json' }]);
  assert.equal(await pending, false);
  assert.equal(h.events.some(e => Array.isArray(e) && e[0] === 'rows'), false);
});
test('reopening ignores the older generation even when its listing finishes last', async () => {
  const h = harness(), old = deferred(); let count = 0;
  h.ports.list = () => ++count === 1 ? old.promise : Promise.resolve([{ path: 'new.json' }]);
  const pending = h.controller.open(); await new Promise(done => setImmediate(done));
  assert.equal(await h.controller.open(), true); old.resolve([{ path: 'old.json' }]);
  assert.equal(await pending, false);
  assert.deepEqual(h.events.filter(e => Array.isArray(e) && e[0] === 'rows'), [['rows', [{ path: 'new.json' }]]]);
});
for (const failure of ['present', 'list', 'reserve']) test(failure + ' failure rolls back layout and never enables Restore', async () => {
  const h = harness(); h.ports[failure] = () => { throw Error('failure'); };
  assert.equal(await h.controller.open(), false);
  assert.ok(h.events.includes('release')); assert.ok(h.events.includes('hide'));
  assert.equal(h.events.some(e => Array.isArray(e) && e[0] === 'enable' && e[1]), false);
});
test('unsupported resize releases layout; supported resize waits for a new presentation', async () => {
  const h = harness(); await h.controller.open(); h.available = 410;
  assert.equal(await h.controller.refresh(), true);
  assert.ok(h.events.some(e => Array.isArray(e) && e[0] === 'reserve' && e[1] === 234));
  h.available = 300; assert.equal(await h.controller.refresh(), false);
  assert.ok(h.events.includes('release')); assert.equal(await h.controller.restore('version40.json'), false);
});
test('document/revision drift refuses stale History before dispatch', async () => {
  const h = harness(); let calls = 0; h.ports.restore = async () => { calls++; return true; };
  await h.controller.open(); h.context = 'document-B/revision-0';
  assert.equal(await h.controller.restore('version40.json'), false); assert.equal(calls, 0);
  assert.ok(h.events.includes('release'));
});
test('exported controller refuses Restore when its confirmation port is missing', async () => {
  const h = harness(); delete h.ports.confirm; let calls = 0;
  h.ports.restore = async () => { calls++; return true; };
  await h.controller.open(); assert.equal(await h.controller.restore('version40.json'), false);
  assert.equal(calls, 0); assert.equal(h.events.includes('release'), false);
});
test('Restore holds layout and prevents close/double dispatch until publication settles', async () => {
  const h = harness(), restored = deferred(); h.ports.restore = () => restored.promise;
  await h.controller.open(); const before = h.events.length, pending = h.controller.restore('version40.json');
  assert.equal(await h.controller.close(), false); assert.equal(await h.controller.restore('another.json'), false);
  assert.equal(h.events.slice(before).includes('release'), false);
  restored.resolve(false); assert.equal(await pending, false);
  assert.equal(h.events.slice(before).includes('release'), false, 'failure keeps the visible controls and prior layout lease');
  h.ports.restore = async () => true; assert.equal(await h.controller.restore('version40.json'), true);
  assert.ok(h.events.slice(before).includes('release'), 'success restores the original layout');
});
test('production registers the lazy History adapter before DOM-ready and reserves space', () => {
  const html = fs.readFileSync('src/index.html', 'utf8'), css = fs.readFileSync('src/css/style.css', 'utf8');
  const adapter = html.indexOf('js/adapters/project-history-placement.js');
  assert.ok(adapter > html.indexOf('js/project.js') && adapter < html.indexOf('</body>'));
  assert.match(css, /history-column-open[^}]+#props-panel/);
  assert.match(css, /#history-column-space/);
});

function domHarness(width, collapsed, windowWidth = 1000) {
  const notices = [], elements = new Map(), listeners = new Map();
  function element(id) {
    const classes = new Set(), style = {
      getPropertyValue(k) { return this[k.replace(/-([a-z])/g, (_, c) => c.toUpperCase())] || ''; },
      getPropertyPriority() { return ''; },
      setProperty(k, v) { this[k.replace(/-([a-z])/g, (_, c) => c.toUpperCase())] = v; },
      removeProperty(k) { delete this[k.replace(/-([a-z])/g, (_, c) => c.toUpperCase())]; },
    };
    const node = { id, style, children: [], listeners: {}, classList: {
      add(v) { classes.add(v); }, remove(v) { classes.delete(v); }, contains(v) { return classes.has(v); },
    }, setAttribute() {}, addEventListener(k, f) { this.listeners[k] = f; },
    appendChild(child) { this.children.push(child); child.parent = this; },
    remove() { this.parent.children = this.parent.children.filter(v => v !== this); },
    querySelector() { return elements.get('box'); },
    getBoundingClientRect() {
      const space = elements.get('top-area').children.find(v => v.id === 'history-column-space');
      const panelWidth = space ? parseFloat(space.style.width) : collapsed ? 36 : width;
      const actualWidth = id === 'canvas-area' ? windowWidth - 66 - panelWidth : id === 'top-area' ? windowWidth : panelWidth;
      const left = id === 'canvas-area' ? 50 : id === 'top-area' ? 0 : windowWidth - panelWidth;
      return { left, top: 70, width: actualWidth, height: 400, right: left + actualWidth };
    } };
    Object.defineProperty(node, 'textContent', { get() { return this.text || ''; }, set(v) { this.text = v; this.children = []; } });
    return node;
  }
  for (const id of ['top-area', 'canvas-area', 'props-panel', 'history-modal', 'history-close', 'history-list', 'box']) elements.set(id, element(id));
  const props = elements.get('props-panel'); props.style.width = width + 'px'; if (collapsed) props.classList.add('collapsed');
  elements.get('box').style.width = '340px';
  const identity = { instanceId: 'i', documentId: 'A', contentRevision: 2 };
  const root = { innerWidth: windowWidth, document: { getElementById: id => elements.get(id), createElement: () => element('new') },
    __TAURI__: {}, state: { currentFrame: 10 }, NemoNativeOpacityProject: {},
    NemoNativeOpacityCutover: { isActive: () => true, identity: () => identity,
      getNativeIdentity: () => ({ documentId: 'A', generation: 1 }),
      presentPreview: async frame => ({ ...identity, owner: 'native', lifecycleGeneration: 1,
        viewGeneration: 1, workId: 'present-1', status: 'presented', frame }) },
    Event: class { constructor(type) { this.type = type; } },
    addEventListener(type, handler) { listeners.set(type, handler); }, dispatchEvent(event) { listeners.get(event.type)?.(); },
    setTimeout, clearTimeout, requestAnimationFrame: f => f(), confirm: () => true,
  };
  const ui = { context: () => ({ path: 'A.json' }), notice: message => notices.push(message),
    list: async () => [{ ts: 100, path: 'version40.json' }], restore: async () => false, relTime: () => '30s' };
  return { root, props, identity, elements, notices, ui, controller: bind(root, ui) };
}
function confirmationHarness() {
  const h = domHarness(280, false), calls = [];
  h.root.confirm = () => { throw Error('desktop must not use intercepted plain confirm'); };
  h.controller = bind(h.root, { ...h.ui, restore: async path => { calls.push(path); return true; } });
  h.calls = calls;
  h.clickRestore = () => h.elements.get('history-list').children[0].children[1].listeners.click();
  return h;
}
test('actual Restore button waits for explicit desktop approval and dispatches only once', async () => {
  const h = confirmationHarness(), decision = deferred(); let confirmations = 0;
  h.root.__TAURI__.dialog = { confirm: () => { confirmations++; return decision.promise; } };
  await h.controller.open(); const pending = h.clickRestore();
  assert.equal(confirmations, 1); assert.deepEqual(h.calls, []);
  assert.equal(await h.clickRestore(), false); assert.equal(confirmations, 1);
  assert.equal(await h.controller.close(), false, 'in-flight confirmation retains the History lease');
  assert.equal(h.elements.get('history-list').children[0].children[1].disabled, true);
  decision.resolve(true); assert.equal(await pending, true);
  assert.deepEqual(h.calls, ['version40.json']);
  assert.equal(h.elements.get('history-modal').style.display, 'none');
  assert.equal(h.elements.get('top-area').children.length, 0);
});
for (const answer of [false, undefined, null, 1, 'true']) {
  test('desktop confirmation must resolve boolean true: ' + JSON.stringify(answer), async () => {
    const h = confirmationHarness(), before = JSON.stringify(h.identity);
    h.root.__TAURI__.dialog = { confirm: async () => answer };
    await h.controller.open(); assert.equal(await h.clickRestore(), false);
    assert.deepEqual(h.calls, []); assert.equal(JSON.stringify(h.identity), before);
    assert.equal(h.elements.get('history-modal').style.display, 'flex');
    assert.equal(h.elements.get('history-list').children[0].children[1].disabled, false);
  });
}
for (const mode of ['missing', 'reject', 'throw']) {
  test('unavailable or failed desktop confirmation refuses Restore: ' + mode, async () => {
    const h = confirmationHarness(), before = JSON.stringify(h.identity);
    if (mode !== 'missing') h.root.__TAURI__.dialog = { confirm: () => {
      if (mode === 'throw') throw Error('dialog failed');
      return Promise.reject(Error('dialog failed'));
    } };
    await h.controller.open(); assert.equal(await h.clickRestore(), false);
    assert.deepEqual(h.calls, []); assert.equal(JSON.stringify(h.identity), before);
    assert.equal(h.elements.get('history-modal').style.display, 'flex');
    assert.equal(h.elements.get('history-list').children[0].children[1].disabled, false);
    assert.equal(h.notices.length, 1);
  });
}
for (const drift of ['document', 'revision', 'lifecycle', 'path']) {
  test('late desktop approval cannot restore a changed History context: ' + drift, async () => {
    const h = confirmationHarness(), decision = deferred();
    h.root.__TAURI__.dialog = { confirm: () => decision.promise };
    let path = 'A.json', generation = 1;
    h.root.NemoNativeOpacityCutover.getNativeIdentity = () => ({ documentId: h.identity.documentId, generation });
    h.root.NemoNativeOpacityCutover.presentPreview = async frame => ({ ...h.identity, owner: 'native',
      lifecycleGeneration: generation, viewGeneration: 1, workId: 'current-frame', status: 'presented', frame });
    h.controller = bind(h.root, { ...h.ui, context: () => ({ path }),
      restore: async value => { h.calls.push(value); return true; } });
    await h.controller.open(); const pending = h.clickRestore();
    if (drift === 'document') h.identity.documentId = 'B';
    if (drift === 'revision') h.identity.contentRevision++;
    if (drift === 'lifecycle') generation++;
    if (drift === 'path') path = 'B.json';
    const changed = JSON.stringify(h.identity); decision.resolve(true);
    assert.equal(await pending, false); assert.deepEqual(h.calls, []);
    assert.equal(JSON.stringify(h.identity), changed);
    assert.deepEqual(h.notices, ['The document changed; reopen History.']);
  });
}
test('denied confirmation releases the busy gate so a later explicit decision can Restore', async () => {
  const h = confirmationHarness(); let confirmations = 0;
  h.root.__TAURI__.dialog = { confirm: async () => ++confirmations === 2 };
  await h.controller.open(); assert.equal(await h.clickRestore(), false);
  assert.equal(await h.clickRestore(), true); assert.equal(confirmations, 2);
  assert.deepEqual(h.calls, ['version40.json']);
});
for (const mode of ['true', 'false', 'promise-true', 'promise-reject']) {
  test('browser fallback never treats Promise truthiness as confirmation: ' + mode, async () => {
    const h = confirmationHarness(); delete h.root.__TAURI__;
    h.root.confirm = () => mode === 'promise-true' ? Promise.resolve(true) :
      mode === 'promise-reject' ? Promise.reject(Error('unsupported dialog')) : mode === 'true';
    await h.controller.open(); assert.equal(await h.clickRestore(), mode === 'true');
    assert.deepEqual(h.calls, mode === 'true' ? ['version40.json'] : []);
    await new Promise(done => setImmediate(done));
  });
}
for (const [width, collapsed, viewport] of [[280, false, 1000], [520, false, 1000], [520, true, 1000], [280, false, 500]]) {
  test(`real DOM binding preserves panel preferences and positive viewport (${width}/${collapsed}/${viewport})`, async () => {
    const h = domHarness(width, collapsed, viewport), before = h.props.style.width;
    assert.equal(await h.controller.open(), true);
    assert.ok(h.elements.get('canvas-area').getBoundingClientRect().width >= 160);
    const box = h.elements.get('box'), canvas = h.elements.get('canvas-area').getBoundingClientRect();
    assert.ok(parseFloat(box.style.left) > canvas.right, 'History controls lie outside the native canvas rectangle');
    assert.equal(h.props.style.width, before); assert.equal(h.props.classList.contains('collapsed'), collapsed);
    assert.equal(await h.controller.close(), true);
    assert.equal(h.props.style.width, before); assert.equal(h.props.classList.contains('collapsed'), collapsed);
    assert.equal(h.elements.get('top-area').children.length, 0);
    assert.equal(box.style.width, '340px'); assert.equal(box.style.left, undefined);
  });
}
test('intentional History reserve does not refresh again; external geometry changes coalesce once', async () => {
  const h = domHarness(520, true), timers = new Map(), scheduled = [], reached = deferred(), frame = deferred();
  const externalReady = deferred(), real = h.root.NemoNativeOpacityCutover.presentPreview;
  let timerId = 0, presents = 0, lists = 0, notifications = 0;
  h.root.setTimeout = (callback, delay) => { const id = ++timerId; timers.set(id, { callback, delay }); scheduled.push(delay); return id; };
  h.root.clearTimeout = id => timers.delete(id);
  const dispatch = h.root.dispatchEvent;
  h.root.dispatchEvent = event => { if (event.type === 'resize') notifications++; dispatch(event); };
  h.root.NemoNativeOpacityCutover.presentPreview = value => {
    presents++; reached.resolve(); return presents === 1 ? frame.promise : real(value);
  };
  const list = h.elements.get('history-list'), append = list.appendChild;
  list.appendChild = function (row) {
    append.call(this, row);
    const button = row.children[1]; let disabled = button.disabled;
    Object.defineProperty(button, 'disabled', { get: () => disabled, set(value) {
      disabled = value; if (!value && lists === 2) externalReady.resolve();
    } });
  };
  const controller = bind(h.root, { ...h.ui, list: async () => { lists++; return [{ ts: 100, path: 'version40.json' }]; } });
  const pending = controller.open(); await reached.promise;
  assert.equal(notifications, 2, 'both required native resize notifications remain');
  assert.equal(scheduled.filter(delay => delay === 0).length, 0, 'reserve cannot schedule a second refresh');
  assert.equal(timers.size, 0); assert.equal(presents, 1); assert.equal(lists, 0);
  assert.equal(list.children.length, 0); assert.equal(await controller.restore('version40.json'), false);
  frame.resolve(await real(10)); assert.equal(await pending, true);
  assert.equal(presents, 1); assert.equal(lists, 1); assert.equal(list.children[0].children[1].disabled, false);
  const spacer = h.elements.get('top-area').children.find(node => node.id === 'history-column-space');
  const rect = spacer.getBoundingClientRect;
  spacer.getBoundingClientRect = () => { const value = rect.call(spacer); return { ...value, top: value.top + 1 }; };
  h.root.dispatchEvent(new h.root.Event('resize')); h.root.dispatchEvent(new h.root.Event('resize'));
  assert.equal(scheduled.filter(delay => delay === 0).length, 1); assert.equal(timers.size, 1);
  assert.equal(presents, 1); assert.equal(lists, 1);
  const [id, queued] = [...timers.entries()][0]; assert.equal(queued.delay, 0);
  timers.delete(id); queued.callback(); await externalReady.promise;
  assert.equal(presents, 2); assert.equal(lists, 2); assert.equal(timers.size, 0);
  assert.equal(scheduled.filter(delay => delay === 0).length, 1, 'external refresh cannot recursively schedule another');
  assert.equal(list.children.length, 1); assert.equal(list.children[0].children[1].disabled, false);
  assert.deepEqual(h.notices, []); assert.equal(await controller.close(), true);
});
for (const patch of [{ status: 'deferred-occluded' }, { documentId: 'B' }, { contentRevision: 3 }, { frame: 0 },
  { owner: undefined }, { owner: 'legacy' }, { lifecycleGeneration: undefined }, { lifecycleGeneration: 2 },
  { viewGeneration: undefined }, { viewGeneration: 0 }, { workId: undefined }, { workId: ' ' }]) {
  test('DOM binding rolls layout back on an unpresented or mismatched native receipt ' + JSON.stringify(patch), async () => {
    const h = domHarness(280, false);
    const real = h.root.NemoNativeOpacityCutover.presentPreview;
    h.root.NemoNativeOpacityCutover.presentPreview = async frame => ({ ...await real(frame), ...patch });
    assert.equal(await h.controller.open(), false);
    assert.equal(h.elements.get('top-area').children.length, 0);
    assert.equal(h.elements.get('history-modal').style.display, 'none');
    assert.equal(h.elements.get('history-list').children.length, 0);
    assert.ok(h.notices.length);
  });
}
test('DOM binding refuses lifecycle generation drift even if the document/revision stays the same', async () => {
  const h = domHarness(280, false), real = h.root.NemoNativeOpacityCutover.presentPreview; let generation = 1;
  h.root.NemoNativeOpacityCutover.getNativeIdentity = () => ({ documentId: 'A', generation });
  h.root.NemoNativeOpacityCutover.presentPreview = async frame => { const receipt = await real(frame); generation++; return receipt; };
  assert.equal(await h.controller.open(), false);
  assert.equal(h.elements.get('top-area').children.length, 0);
});
test('DOM binding refuses same-document lifecycle re-entry while version listing is pending', async () => {
  const h = domHarness(280, false), rows = deferred(); let generation = 1;
  h.root.NemoNativeOpacityCutover.getNativeIdentity = () => ({ documentId: 'A', generation });
  h.ui.list = () => rows.promise;
  // The production binding captures its injected list at construction.
  const ui = { ...h.ui, list: () => rows.promise };
  const controller = bind(h.root, ui), pending = controller.open();
  await new Promise(done => setImmediate(done)); generation++;
  rows.resolve([{ ts: 100, path: 'version40.json' }]);
  assert.equal(await pending, false);
  assert.equal(h.elements.get('history-list').children.length, 0);
  assert.equal(h.elements.get('top-area').children.length, 0);
  assert.equal(h.elements.get('history-modal').style.display, 'none');
});

for (const status of ['deferred-occluded', 'deferred-timeout']) {
  test('typed deferred notice preserves rollback without host data or retry: ' + status, async () => {
    const h = domHarness(520, true), before = JSON.stringify(h.identity); let calls = 0;
    h.root.NemoNativeOpacityCutover.presentPreview = async () => {
      calls++; throw Object.assign(Error('PRIVATE HOST DATA'), { code: 'native_preview_deferred', status });
    };
    assert.equal(await h.controller.open(), false);
    assert.deepEqual(h.notices, ['native opacity frame presentation is deferred (' + status + ')']);
    assert.equal(calls, 1); assert.equal(await h.controller.restore('version40.json'), false);
    assert.equal(h.elements.get('top-area').children.length, 0);
    assert.equal(h.elements.get('history-modal').style.display, 'none');
    assert.equal(h.elements.get('history-list').children.length, 0);
    assert.equal(h.props.style.width, '520px'); assert.equal(h.props.classList.contains('collapsed'), true);
    assert.equal(JSON.stringify(h.identity), before);
  });
}
test('unknown typed statuses never expose raw data; an unrelated error cannot borrow a deferred status', async () => {
  for (const status of ['presented', 'deferred-occluded\nPRIVATE HOST DATA', undefined, { raw: 'PRIVATE HOST DATA' }]) {
    const h = harness(); h.ports.present = async () => {
      throw Object.assign(Error('PRIVATE HOST DATA'), { code: 'native_preview_deferred', status });
    };
    assert.equal(await h.controller.open(), false);
    assert.deepEqual(h.events.filter(e => Array.isArray(e) && e[0] === 'notice'),
      [['notice', 'native opacity frame presentation is deferred']]);
    assert.equal(await h.controller.restore('version40.json'), false);
    assert.equal(h.events.some(e => Array.isArray(e) && e[0] === 'enable' && e[1]), false);
  }
  const h = harness(); h.ports.present = async () => {
    throw Object.assign(Error('identity changed'), { code: 'wrong_document', status: 'deferred-occluded' });
  };
  assert.equal(await h.controller.open(), false);
  assert.deepEqual(h.events.filter(e => Array.isArray(e) && e[0] === 'notice'), [['notice', 'identity changed']]);
});
test('closing a pending presentation suppresses its late deferred notice and rows', async () => {
  const h = harness(), frame = deferred(); let calls = 0;
  h.ports.present = () => ++calls === 1 ? frame.promise : Promise.resolve();
  const pending = h.controller.open(); await h.controller.close();
  frame.reject(Object.assign(Error('PRIVATE HOST DATA'), { code: 'native_preview_deferred', status: 'deferred-timeout' }));
  assert.equal(await pending, false); assert.equal(calls, 2);
  assert.equal(h.events.some(e => Array.isArray(e) && ['rows', 'notice'].includes(e[0])), false);
  assert.equal(await h.controller.restore('version40.json'), false);
  assert.ok(h.events.includes('release'));
});
test('a matching frame receipt cannot enable History after revision drift during presentation', async () => {
  const h = domHarness(280, false), frame = deferred(), real = h.root.NemoNativeOpacityCutover.presentPreview;
  const admitted = await real(10); h.root.NemoNativeOpacityCutover.presentPreview = () => frame.promise;
  const pending = h.controller.open(); await new Promise(done => setImmediate(done));
  h.identity.contentRevision++; frame.resolve(admitted);
  assert.equal(await pending, false); assert.equal(await h.controller.restore('version40.json'), false);
  assert.equal(h.elements.get('top-area').children.length, 0);
  assert.equal(h.elements.get('history-list').children.length, 0);
  assert.deepEqual(h.notices, ['Could not present the current document after resizing History.']);
});
for (const [width, collapsed, viewport] of [[520, true, 1000], [280, false, 500]]) {
  test('collapsed/narrow controls wait for the final matching presented frame: ' + viewport, async () => {
    const h = domHarness(width, collapsed, viewport), frame = deferred(), real = h.root.NemoNativeOpacityCutover.presentPreview;
    h.root.NemoNativeOpacityCutover.presentPreview = () => frame.promise;
    const pending = h.controller.open(); await new Promise(done => setImmediate(done));
    assert.equal(h.elements.get('history-list').children.length, 0);
    assert.equal(await h.controller.restore('version40.json'), false);
    frame.resolve(await real(10)); assert.equal(await pending, true);
    const rows = h.elements.get('history-list').children;
    assert.equal(rows.length, 1); assert.equal(rows[0].children[1].disabled, false);
    assert.ok(h.elements.get('canvas-area').getBoundingClientRect().width >= 160);
    assert.deepEqual(h.notices, []); assert.equal(await h.controller.close(), true);
    assert.equal(h.props.style.width, width + 'px'); assert.equal(h.props.classList.contains('collapsed'), collapsed);
  });
}
