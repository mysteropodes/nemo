'use strict';
// What lets a native eraser gesture follow the pointer: one ring for a whole sweep, one reconcile for several commands, a listing carried over the
// client's own erases, project settings not read again after them. Pure modules and simulated owners; the installed app's timing is not claimed here.
const test = require('node:test'), assert = require('node:assert/strict');
const Sweep = require('../src/js/adapters/native-eraser-sweep.js');
const Pages = require('../src/js/adapters/native-presented-strokes-pages.js');
const Subselect = require('../src/js/adapters/native-subselect-contract.js');
const Memo = require('../src/js/adapters/native-project-read-memo.js');
const Component = require('../src/js/adapters/native-object-component-intent.js');

const inside = (ring, p) => ring.reduce((c, a, i) => { const b = ring[(i + 1) % ring.length];
  return (a[1] > p[1]) !== (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] ? !c : c; }, false);
const edge = (ring, p) => Math.min(...ring.map((a, i) => { const b = ring[(i + 1) % ring.length], d = [b[0] - a[0], b[1] - a[1]], l = d[0] ** 2 + d[1] ** 2;
  const t = l ? Math.max(0, Math.min(1, ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l)) : 0; return Math.hypot(a[0] + d[0] * t - p[0], a[1] + d[1] * t - p[1]); }));

test('the ring of a sweep covers exactly what its capsules cover, one after the other', () => {
  let seed = 7; const random = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
  let joined = 0;
  for (let round = 0; round < 300; round++) {
    const parts = []; let last = null, at = [200, 200], turn = random() * 6;
    for (let i = 0; i < 2 + round % 12; i++) { turn += (random() - 0.5) * 1.6; at = [at[0] + 25 * random() * Math.cos(turn), at[1] + 25 * random() * Math.sin(turn)]; parts.push(Sweep.swept(last, at, 5 + random() * 10)); last = at; }
    const ring = Sweep.union(parts);
    if (!ring) continue;
    joined++;
    for (let k = 0; k < 60; k++) { const c = parts[k % parts.length][0], p = [c[0] + (random() - 0.5) * 60, c[1] + (random() - 0.5) * 60];
      if (edge(ring, p) > 1e-3) assert.equal(inside(ring, p), parts.some((part) => inside(part, p)), round + ' ' + p); }
  }
  assert.ok(joined > 270, 'an ordinary sweep is one ring: ' + joined);
});
test('a sweep that closes a loop is never sent as a ring that would fill it: the plan stops before it and goes on next time', () => {
  const circle = Array.from({ length: 25 }, (_, i) => ({ p: [200 + 60 * Math.cos(i * Math.PI / 12), 200 + 60 * Math.sin(i * Math.PI / 12)], r: 8 }));
  const path = { data: { strokeId: 's' }, hitTest: () => ({}) }, input = { from: null, size: 16, tolerance: () => 8, paths: [path], at: (p) => p };
  const first = Sweep.plan({ ...input, points: circle });
  assert.ok(first.used > 10 && first.used < 25, String(first.used));
  assert.equal(inside(first.cuts[0].ring, [200, 200]), false, 'the middle of the loop stays');
  const second = Sweep.plan({ ...input, points: circle.slice(first.used), from: first.last });
  assert.equal(first.used + second.used, 25, 'nothing dropped');
  assert.equal(inside(second.cuts[0].ring, [200, 200]), false);
});

// A listing as native pages it: an erased record replaced in place by its islands. `sent` tells how many records each page carried.
const item = (id, x) => ({ stableTarget: { contextId: 'c', layerUid: 'l', frameScope: { kind: 'authored', frame: 0 }, strokeId: id }, role: 'plain', matrix: [1, 0, 0, 1, 0, 0], bounds: [x, 0, x + 1, 1], count: 4, closed: true });
function listing(items, sent) {
  return async (cursor, limit) => { const end = Math.min(items.length, cursor + limit); sent.push(end - cursor); return { total: items.length, items: items.slice(cursor, end).map((i) => structuredClone(i)), nextCursor: end === items.length ? null : end, layerMatrix: [1, 0, 0, 1, 0, 0] }; };
}
test('after the client\'s own erases only the pages around the cut records are read, and the listing is the one a full read gives', async () => {
  const old = Array.from({ length: 200 }, (_, i) => item('s' + i, i)), sent = [], full = [];
  const prior = await Subselect.readItems(listing(old, []));
  assert.deepEqual(prior.items, old);
  const now = old.slice(); now.splice(150, 1); now.splice(60, 1, item('s60', 60), item('n1', 60.3), item('n2', 60.6));
  const carried = await Pages.carry(listing(now, sent), prior, { frame: 0, strokeIds: ['s150', 's60'] });
  assert.deepEqual(carried, await Subselect.readItems(listing(now, full)));
  assert.deepEqual([sent, full], [[8, 8], [201]]);
});
test('a listing that changed in any other way is never carried', async () => {
  const old = Array.from({ length: 40 }, (_, i) => item('s' + i, i)), prior = { items: old, pose: [1, 0, 0, 1, 0, 0] }, change = { frame: 0, strokeIds: ['s20'] };
  const cut = old.slice(); cut.splice(20, 1, item('s20', 20), item('n', 20.5));
  const elsewhere = cut.slice(); elsewhere.splice(3, 1); assert.equal(await Pages.carry(listing(elsewhere, []), prior, change), null, 'another record is gone');
  const moved = cut.slice(); moved[19] = item('s19', 999); assert.equal(await Pages.carry(listing(moved, []), prior, change), null, 'a neighbour moved');
  assert.equal(await Pages.carry(listing(cut, []), { ...prior, pose: [2, 0, 0, 2, 0, 0] }, change), null, 'the layer pose changed');
  const held = old.map((i) => ({ ...i, stableTarget: { ...i.stableTarget, frameScope: { kind: 'authored', frame: 9 } } }));
  assert.equal(await Pages.carry(listing(cut, []), { items: held, pose: prior.pose }, change), null, 'a held cell was keyed by the cut');
});
test('after an erase the outlines of the other records are kept, and none of the erased one', async () => {
  const cache = Pages.cache({ same: (a, b) => a.contentRevision === b.contentRevision, stable: (t) => t.strokeId, list: () => { throw new Error('the whole listing is not read again'); } });
  const at = (revision) => ({ info: { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: revision, documentSnapshotId: 's' + revision }, workId: 'w' + revision, viewGeneration: 1 });
  const old = Array.from({ length: 40 }, (_, i) => item('s' + i, i)), layer = { layerUid: 'L', frame: 0 }, prior = cache.entry(at(0), layer);
  Object.assign(prior, { items: old, pose: [1, 0, 0, 1, 0, 0] });
  for (const id of ['s19', 's20', 's21']) for (const end of ['', '|c', '|c-motion']) prior.geometry.set(id + end, { of: id + end });
  const cut = old.slice(); cut.splice(20, 1, item('s20', 20), item('n', 20.5)); // the first island keeps the id of the record that was cut
  const now = cache.entry(at(1), layer);
  assert.equal((await cache.list(now, listing(cut, []), { revision: 0, strokeIds: ['s20'] })).items.length, 41);
  assert.deepEqual([...now.geometry.keys()], ['s19', 's19|c', 's19|c-motion', 's21', 's21|c', 's21|c-motion']);
});

function queue(outcome) {
  const seen = [];
  const session = { isActive: () => true, info: () => ({ contentRevision: 4 }), requestId: (l) => l, runResourceCommand: async (action) => { seen.push('action'); return action({
    dispatch: async (q) => { seen.push('dispatch ' + q.expectedRevision); return outcome(q); }, reconcile: async (r) => { seen.push('reconcile ' + r); } }); } };
  return { seen, ports: Component.portsFromSession(session) };
}
const ok = (q, step = 1) => ({ requestId: q.requestId, ok: true, contentRevision: q.expectedRevision + step });
test('several commands ride one queue action and the project is reconciled once, at the last revision', async () => {
  const f = queue((q) => ok(q));
  await f.ports.batch(async (submit) => { for (let r = 4; r < 7; r++) await submit({ requestId: 'q' + r, expectedRevision: r }); });
  assert.deepEqual(f.seen, ['action', 'dispatch 4', 'dispatch 5', 'dispatch 6', 'reconcile 7']);
  const idle = queue((q) => ok(q, 0)); await idle.ports.batch((submit) => submit({ requestId: 'q', expectedRevision: 4 }));
  assert.deepEqual(idle.seen, ['action', 'dispatch 4'], 'nothing changed: nothing to repaint');
});
test('a refusal or a lost answer inside a batch reconciles to whatever the owner now holds', async () => {
  const f = queue((q) => (q.expectedRevision === 5 ? { requestId: q.requestId, ok: false, contentRevision: 5, error: { code: 'stale_revision' } } : ok(q)));
  await f.ports.batch(async (submit) => { await submit({ requestId: 'a', expectedRevision: 4 }); await submit({ requestId: 'b', expectedRevision: 5 }); });
  assert.equal(f.seen.at(-1), 'reconcile undefined');
  const lost = queue(() => { throw new Error('ipc'); });
  await assert.rejects(lost.ports.batch((submit) => submit({ requestId: 'a', expectedRevision: 4 })), /ipc/);
  assert.equal(lost.seen.at(-1), 'reconcile undefined');
});

test('project settings are read from native once and answered again only across this client\'s own erases', async () => {
  const memo = Memo.create(), sent = [], READ = Memo.READS[0], ERASE = 'command.document.object.boolean.erase';
  const send = async (q) => { sent.push(q.operation + '@' + (q.payload.atRevision ?? q.expectedRevision)); const read = q.operation.startsWith('query.');
    return { apiVersion: 2, requestId: q.requestId, instanceId: q.instanceId, documentId: q.documentId, contentRevision: read ? q.payload.atRevision : q.expectedRevision + 1, ok: true,
      result: read ? { atRevision: q.payload.atRevision, documentSnapshotId: q.payload.documentSnapshotId, guides: [q.payload.atRevision] } : { applied: true } }; };
  const base = { apiVersion: 2, instanceId: 'i', documentId: 'd' }; let n = 0;
  const read = (r) => memo.dispatch({ ...base, requestId: 'r' + ++n, operation: READ, payload: { atRevision: r, documentSnapshotId: 'snap:' + r } }, send);
  const write = (operation, r) => memo.dispatch({ ...base, requestId: 'w' + ++n, operation, expectedRevision: r, payload: {} }, send);
  await read(1); await write(ERASE, 1); await write(ERASE, 2);
  const held = await read(3);
  assert.deepEqual([held.requestId, held.contentRevision, held.result], ['r4', 3, { atRevision: 3, documentSnapshotId: 'snap:3', guides: [1] }], 're-pinned to the revision that asks');
  assert.equal(sent.filter((s) => s.startsWith(READ)).length, 1);
  await write('command.document.object.project.guide.edit', 3); await read(4);
  assert.equal(sent.at(-1), READ + '@4', 'any other write is followed by a real read');
  await read(9); assert.equal(sent.at(-1), READ + '@9', 'so is a revision someone else made');
});
