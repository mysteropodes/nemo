'use strict';
// Edit > Undo / Redo in the desktop menu bar: the custom menu items (src-tauri lib.rs) emit menu-undo / menu-redo, and the adapter
// runs the app's own undo (SM.undo = tweens.js undo, which on a native project asks the native history) unless a text field has
// focus. The installed-app defect: the predefined items ran the webview's text undo on a field the user had left, and the stale
// Frames value reached the document through the field's change event instead of the layer edit being undone.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const { extractFunction } = require('./fixtures/lib/sandbox.cjs');
const Menu = require('../src/js/adapters/edit-menu-history.js');
const Arbiter = require('../src/js/application/keyboard-arbiter.js');
const ProjectLength = require('../src/js/adapters/native-project-length.js');

const ROOT = path.resolve(__dirname, '..');
const read = (file) => fs.readFileSync(path.join(ROOT, file), 'utf8');

// The production undo / redo of tweens.js against a fake native owner; a legacy stack is present so any legacy write would show.
function appHistory({ blocks = true, active = true } = {}) {
  const tweens = read('src/js/tweens.js'), native = [], legacy = [];
  const sb = { state: { undoStack: [{ type: 'layers' }], redoStack: [{ type: 'layers' }], undoLabels: [], redoLabels: [] },
    showToast(m) { legacy.push(['toast', m]); }, SM: { t: (k) => k } };
  sb.window = sb;
  sb.NemoNativeOpacityCutover = { blocksLegacy: () => blocks, isActive: () => active,
    historyFromUi(kind) { native.push(kind); return Promise.resolve({ status: 'applied-presented' }); } };
  sb.layersSnapshotNow = () => { legacy.push('snapshot'); return {}; };
  sb.restoreLayersSnapshot = () => legacy.push('restore');
  vm.runInNewContext(`${extractFunction(tweens, 'undo')}\n${extractFunction(tweens, 'redo')}`, sb);
  return { native, legacy, sb, SM: { undo: sb.undo, redo: sb.redo } };
}

function element(tagName, extra) { return Object.assign({ tagName, isContentEditable: false }, extra); }

function rig(opts = {}) {
  const history = opts.history || appHistory(), menu = {}, keydown = [], commands = [];
  const document = { activeElement: element('BODY'), execCommand(kind) { commands.push(kind); return true; } };
  const root = { document, SM: 'SM' in opts ? opts.SM : history.SM, NemoKeyboardArbiter: Arbiter,
    addEventListener(type, fn, capture) { if (type === 'keydown') keydown.push({ fn, capture }); } };
  if (opts.tauri !== false) root.__TAURI__ = { event: { listen(name, fn) { menu[name] = fn; return Promise.resolve(() => {}); } } };
  const api = Menu.install(root);
  // One page key press: the adapter's capture listener, then the page keydown as timeline.js runs it (arbiter decision,
  // preventDefault when it asks, undo()/redo() for the app commands).
  function key(init) {
    const event = { key: 'z', metaKey: true, target: document.activeElement, defaultPrevented: false,
      preventDefault() { this.defaultPrevented = true; }, ...init };
    keydown.forEach((l) => l.fn(event));
    const arb = Arbiter.decide(event, {});
    if (arb && arb.preventDefault) event.preventDefault();
    if (arb && arb.kind === 'undo') history.SM.undo();
    if (arb && arb.kind === 'redo') history.SM.redo();
    return event;
  }
  return { api, root, document, history, menu, keydown, commands, key };
}

test('the menu items, events and accelerators are the ones the Rust menu builds', () => {
  const lib = read('src-tauri/src/edit_menu.rs'), shell = read('src-tauri/src/lib.rs');
  assert.equal(Menu.UNDO_EVENT, 'menu-undo'); assert.equal(Menu.REDO_EVENT, 'menu-redo');
  assert.match(lib, /UNDO_MENU_ID => Some\("menu-undo"\)/); assert.match(lib, /REDO_MENU_ID => Some\("menu-redo"\)/);
  assert.match(lib, /\(UNDO_MENU_ID, "Undo", "CmdOrCtrl\+Z"\),\s*\(REDO_MENU_ID, "Redo", "CmdOrCtrl\+Shift\+Z"\),/);
  // Applied inside route_close_window_to_project, which the macOS setup already calls on the default menu.
  assert.match(lib, /edit_history_edits\(&submenu\.text\(\)\?, &texts\)/);
  assert.match(shell, /edit_menu::route_close_window_to_project\(app\.handle\(\), &menu\)\?;/);
  assert.match(shell, /edit_menu::project_menu_event\(event\.id\(\)\.as_ref\(\)\)/);
  // SM.undo / SM.redo are the tweens.js functions the page Cmd+Z already runs.
  assert.match(read('src/js/timeline.js'), /undo:undo,redo:redo,/);
  assert.match(read('src/js/timeline.js'), /case'undo':undo\(\);return;\s*case'redo':redo\(\);return;/);
});

test('Edit > Undo / Redo with no field focused move the native history one step each, never the legacy stack', async () => {
  const r = rig();
  r.menu['menu-undo'](); assert.deepEqual(r.history.native, ['undo']);
  r.menu['menu-redo'](); assert.deepEqual(r.history.native, ['undo', 'redo']);
  assert.equal(r.api.run('undo'), 'app'); assert.deepEqual(r.history.native, ['undo', 'redo', 'undo']);
  assert.deepEqual(r.history.legacy, []); assert.equal(r.history.sb.state.undoStack.length, 1);
  assert.deepEqual(r.commands, [], 'no text undo outside a field');
});

test('a focused text field keeps its own text undo from the menu, and the app history does not move', () => {
  for (const focused of [element('INPUT'), element('TEXTAREA'), element('DIV', { isContentEditable: true })]) {
    const r = rig(); r.document.activeElement = focused;
    r.menu['menu-undo'](); r.menu['menu-redo']();
    assert.deepEqual(r.commands, ['undo', 'redo'], focused.tagName); assert.deepEqual(r.history.native, []);
  }
});

test('the Frames field left after typing is not reverted by Edit > Undo: the layer edit is undone instead', async () => {
  // The installed-app sequence: type 12 in the Frames field, leave it, then Edit > Undo with the mouse.
  const r = rig(), edits = [];
  const length = { state: { totalFrames: 12 }, document: { getElementById: () => null },
    NemoNativeProjectSettingsController: { edit(v) { edits.push(v); return Promise.resolve({ status: 'applied-presented' }); } } };
  r.document.activeElement = element('BODY');
  r.menu['menu-undo']();
  assert.deepEqual(r.history.native, ['undo']); assert.deepEqual(r.commands, []); assert.deepEqual(edits, []);
  // For the record: a change event on that field is one declared native settings edit (project length), not a silent resize.
  await ProjectLength.setTotalFrames(length, '120');
  assert.deepEqual(edits, [{ kind: 'setTotalFrames', frames: 120 }]);
  assert.match(read('src/js/timeline.js'), /getElementById\('tl-total'\)\.addEventListener\('change',function\(\)\{window\.SM\.setTotalFrames\(parseInt\(this\.value\)\);\}\);/);
});

test('one Cmd+Z press reported by the page and by the menu accelerator undoes once', () => {
  const r = rig();
  assert.equal(r.keydown.length, 1); assert.equal(r.keydown[0].capture, true);
  const press = r.key({}); assert.equal(press.defaultPrevented, true);
  assert.equal(r.api.run('undo'), 'deduped'); assert.deepEqual(r.history.native, ['undo']);
  r.key({ key: 'Z', shiftKey: true }); r.menu['menu-redo']();
  assert.deepEqual(r.history.native, ['undo', 'redo']);
  // A different chord does not swallow the other command.
  r.key({}); assert.equal(r.api.run('redo'), 'app'); assert.deepEqual(r.history.native, ['undo', 'redo', 'undo', 'redo']);
});

test('Cmd+Z in a field is left to the field by the page, so the menu accelerator runs the text undo once', () => {
  const r = rig(); r.document.activeElement = element('INPUT');
  const press = r.key({}); assert.equal(press.defaultPrevented, false);
  r.menu['menu-undo']();
  assert.deepEqual(r.commands, ['undo']); assert.deepEqual(r.history.native, []);
});

test('a menu click after the press window runs again', () => {
  const r = rig(), realNow = Date.now; let now = 1000;
  Date.now = () => now;
  try {
    r.key({}); now += 401; r.menu['menu-undo']();
    assert.deepEqual(r.history.native, ['undo', 'undo']);
  } finally { Date.now = realNow; }
});

test('an inactive native project and bad input write nothing, and a missing route reports unavailable', () => {
  const inactive = rig({ history: appHistory({ active: false }) });
  inactive.menu['menu-undo'](); inactive.menu['menu-redo']();
  assert.deepEqual(inactive.history.native, []); assert.deepEqual(inactive.history.legacy, []);
  const r = rig();
  assert.equal(r.api.run('clear'), 'ignored'); assert.equal(r.api.run(), 'ignored'); assert.deepEqual(r.history.native, []);
  assert.equal(rig({ SM: null }).api.run('undo'), 'unavailable');
  assert.equal(rig({ SM: { undo() { throw new Error('boom'); } } }).api.run('undo'), 'failed');
  const noTauri = rig({ tauri: false }); assert.deepEqual(Object.keys(noTauri.menu), []);
  assert.equal(noTauri.api.run('undo'), 'app');
});

test('chordKind reads Cmd/Ctrl+Z and Shift for redo only', () => {
  assert.equal(Menu.chordKind({ key: 'z', metaKey: true }), 'undo');
  assert.equal(Menu.chordKind({ key: 'Z', metaKey: true, shiftKey: true }), 'redo');
  assert.equal(Menu.chordKind({ code: 'KeyZ', ctrlKey: true }), 'undo');
  for (const e of [{ key: 'z' }, { key: 'z', metaKey: true, altKey: true }, { key: 'y', metaKey: true }, null]) assert.equal(Menu.chordKind(e), null);
});

test('the adapter is registered once, after the arbiter, in the page and the manifest', () => {
  const html = read('src/index.html');
  assert.equal(html.split('js/adapters/edit-menu-history.js').length, 2);
  assert.ok(html.indexOf('js/application/keyboard-arbiter.js') < html.indexOf('js/adapters/edit-menu-history.js'));
  assert.match(read('engineering/application/script-manifest.json'), /"js\/adapters\/edit-menu-history\.js"/);
});
