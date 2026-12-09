'use strict';
// Mac trial 7d8d0e32 (point 12): File > Close Project with two native tabs was refused. Closing the active tab now activates
// the retained project through the ordinary switch and closes the project that became retained, after the unsaved prompt.
const test = require('node:test'), assert = require('node:assert/strict');
const TabsUI = require('../src/js/adapters/native-object-project-tabs-ui.js');
function harness({ dirty = false, confirm = true, activate = 'activated', close = 'closed' } = {}) {
  const calls = [], notices = [];
  let held = { preparationToken: 'p1' };
  const inactive = {
    held: () => held, isBusy: () => false,
    activateClick: async meta => { calls.push(['activate', meta.preparationToken]); if (activate === 'activated') held = { preparationToken: 'outgoing' }; return { status: activate }; },
    close: async meta => { calls.push(['close', meta.preparationToken]); if (close === 'closed') held = null; return { status: close }; },
  };
  const root = { NemoNativeObjectInactiveProjectTabs: { create: () => inactive },
    confirm: () => { calls.push(['confirm']); return confirm; } };
  const ui = TabsUI.bind(root, { dirty: () => dirty, notice: m => notices.push(m), read: () => ({ tabs: [], activeTabId: null }) });
  return { ui, calls, notices, setHeld: v => { held = v; } };
}
test('a clean active tab: activate the retained project, then close the one that became retained', async () => {
  const h = harness();
  assert.deepEqual(await h.ui.closeActive(), { status: 'closed' });
  assert.deepEqual(h.calls, [['activate', 'p1'], ['close', 'outgoing']]);
});
test('a dirty active tab asks first; Cancel changes nothing', async () => {
  const h = harness({ dirty: true, confirm: false });
  assert.deepEqual(await h.ui.closeActive(), { status: 'cancelled' });
  assert.deepEqual(h.calls, [['confirm']]);
  const ok = harness({ dirty: true, confirm: true });
  assert.equal((await ok.ui.closeActive()).status, 'closed');
  assert.deepEqual(ok.calls[0], ['confirm']);
});
test('an unconfirmed switch never closes anything, and no retained project keeps the old refusal', async () => {
  const h = harness({ activate: 'indeterminate' });
  assert.equal((await h.ui.closeActive()).status, 'indeterminate');
  assert.deepEqual(h.calls, [['activate', 'p1']]);
  const none = harness(); none.setHeld(null);
  assert.equal((await none.ui.closeActive()).status, 'unavailable');
  assert.match(none.notices[0], /unavailable/);
});
