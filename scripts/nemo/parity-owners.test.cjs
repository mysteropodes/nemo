'use strict';
const test = require('node:test');
const assert = require('node:assert');
const rules = require('./lib/parity-owner-rules.cjs');
const owners = require('./parity-owners.cjs');

// Synthetic world: tasks X1 (outcome C01, kernel) and X2 (outcome B05, presenter).
function world(extra = {}) {
  const tasks = [{ task: 'X1', outcome: 'C01' }, { task: 'X2', outcome: 'B05' }, { task: 'X3', outcome: 'C02' }];
  const ownersByTask = extra.owners || {
    X1: [{ issue: 10, state: 'open' }, { issue: 11, state: 'closed' }],
    X2: [{ issue: 20, state: 'open' }],
    X3: [{ issue: 10, state: 'open' }, { issue: 30, state: 'open' }],
  };
  const surface = { id: 'dom:#btn-x', tasks: extra.tasks || ['X1', 'X2'], contributors: extra.contributors };
  const matrix = { surfaces: [surface] };
  const baseline = { rows: [{ id: 'dom:#btn-x', handler: ['src/js/timeline.js:12 init()'] }] };
  return { matrix, owners: ownersByTask, tasks, baseline, scope: extra.scope || {}, mapping: { surfaces: { 'dom:#btn-x': {} } } };
}
const one = (w) => rules.assign(w);

test('one open contributor owns the surface even when closed ones declare more', () => {
  const w = world({ contributors: [10, 11, 20], tasks: ['X1'] });
  w.owners.X1 = [{ issue: 11, state: 'closed' }, { issue: 10, state: 'open' }];
  w.matrix.surfaces[0].contributors = [10, 11];
  const r = one(w).placed[0];
  assert.deepStrictEqual([r.owner, r.rule, r.tie], [10, 'open-sole', false]);
});

test('presenter outcome beats task coverage', () => {
  const w = world({ contributors: [10, 20] });
  w.owners.X1 = [{ issue: 10, state: 'open' }, { issue: 10, state: 'open' }];
  const r = one(w).placed[0];
  assert.deepStrictEqual([r.owner, r.rule, r.tie], [20, 'presenter', true]);
});

test('most tasks, then scope naming the surface, then handler module; a title alone never decides', () => {
  const base = { X1: [{ issue: 10, state: 'open' }, { issue: 12, state: 'open' }], X3: [{ issue: 10, state: 'open' }] };
  let w = world({ contributors: [10, 12], tasks: ['X1', 'X3'], owners: base });
  assert.deepStrictEqual([one(w).placed[0].owner, one(w).placed[0].rule], [10, 'most-tasks']);

  const tied = { X1: [{ issue: 10, state: 'open' }], X3: [{ issue: 12, state: 'open' }] };
  w = world({ contributors: [10, 12], tasks: ['X1', 'X3'], owners: tied });
  assert.strictEqual(one(w).unplaced.length, 1, 'no data separates the two: left unassigned');
  assert.deepStrictEqual(one(w).unplaced[0].remaining, [10, 12]);

  w.scope = { 12: { title: 't', surfaces: ['dom:#btn-x'], files: [] } };
  assert.deepStrictEqual([one(w).placed[0].owner, one(w).placed[0].rule], [12, 'scope-surface']);
  w.scope = { 10: { title: 't', surfaces: [], files: ['timeline.js'] } };
  assert.deepStrictEqual([one(w).placed[0].owner, one(w).placed[0].rule], [10, 'scope-module']);
  w.scope = { 12: { title: 'Thin JS adapters for the thing', surfaces: [], files: [] }, 10: { title: 'Kernel', surfaces: [], files: [] } };
  assert.strictEqual(one(w).unplaced.length, 1, 'a title alone never decides');
});

test('a rule that would keep nobody or everybody is skipped, not applied', () => {
  const tied = { X1: [{ issue: 10, state: 'open' }], X3: [{ issue: 12, state: 'open' }] };
  const w = world({ contributors: [10, 12], tasks: ['X1', 'X3'], owners: tied });
  w.scope = { 10: { title: 'adapters', surfaces: ['dom:#btn-x'], files: [] }, 12: { title: 'adapters', surfaces: ['dom:#btn-x'], files: [] } };
  assert.strictEqual(one(w).unplaced.length, 1);
});

test('closed contributors are used only when none is open', () => {
  const closed = { X1: [{ issue: 11, state: 'closed' }, { issue: 13, state: 'closed' }], X2: [{ issue: 13, state: 'closed' }] };
  const w = world({ contributors: [11, 13], owners: closed });
  const r = one(w).placed[0];
  assert.deepStrictEqual([r.owner, r.allClosed], [13, true]);
});

test('a surface with a single contributor is not touched', () => {
  const w = world({ contributors: [10] });
  const r = one(w);
  assert.deepStrictEqual([r.placed.length, r.unplaced.length], [0, 0]);
});

test('applyTo writes only where no primaryOwner is recorded', () => {
  const mapping = { surfaces: { a: { tasks: ['X1'] }, b: { tasks: ['X1'], primaryOwner: 5 } } };
  const next = owners.applyTo(mapping, [{ id: 'a', owner: 1 }, { id: 'b', owner: 2 }]);
  assert.strictEqual(next.surfaces.a.primaryOwner, 1);
  assert.strictEqual(next.surfaces.b.primaryOwner, 5);
  assert.strictEqual(mapping.surfaces.a.primaryOwner, undefined, 'input is not mutated');
});

test('scopeEntry records the surfaces and files an issue text names, on word boundaries', () => {
  const e = owners.scopeEntry({ title: 'T', body: 'Wires #btn-save-as in timeline.js, not #btn-save-all.' },
    ['dom:#btn-save-as', 'dom:#btn-save', 'dom:#btn-save-all']);
  assert.deepStrictEqual(e.surfaces, ['dom:#btn-save-all', 'dom:#btn-save-as']);
  assert.deepStrictEqual(e.files, ['timeline.js']);
});

test('committed data: every multi-contributor surface is placed or listed, owners are contributors, sole and dispositions untouched', () => {
  const fs = require('node:fs');
  const path = require('node:path');
  const dir = path.resolve(__dirname, '..', '..', 'engineering', 'inventory', 'parity');
  const matrix = JSON.parse(fs.readFileSync(path.join(dir, 'matrix.json'), 'utf8'));
  const mapping = JSON.parse(fs.readFileSync(path.join(dir, 'mapping.json'), 'utf8'));
  const sidecar = JSON.parse(fs.readFileSync(path.join(dir, 'owner-rules.json'), 'utf8'));
  const res = owners.run();
  const byId = Object.fromEntries(matrix.surfaces.map((s) => [s.id, s]));
  for (const r of res.placed) {
    const recorded = mapping.surfaces[r.id].primaryOwner;
    assert.ok(byId[r.id].contributors.includes(recorded), r.id);
    // A hand-written override (r.existing) legitimately differs from the rule's choice.
    if (r.existing === undefined) assert.strictEqual(recorded, r.owner, `${r.id}: mapping.json is not up to date (run parity-owners.cjs)`);
    else assert.strictEqual(recorded, r.existing);
    assert.strictEqual(byId[r.id].primaryOwnerBasis, 'explicit');
    assert.ok(sidecar.surfaces[r.id] && sidecar.surfaces[r.id].rule === r.rule, `${r.id}: owner-rules.json is not up to date`);
  }
  for (const r of res.unplaced) {
    if (r.existing === undefined) assert.strictEqual(byId[r.id].primaryOwnerBasis, 'undecided', r.id);
  }
  for (const s of matrix.surfaces) {
    if (s.contributors.length < 2) {
      assert.ok(s.primaryOwnerBasis === 'sole' || s.primaryOwnerBasis === 'n/a', s.id);
      assert.strictEqual(mapping.surfaces[s.id].primaryOwner, undefined, s.id);
    }
  }
  const multi = matrix.surfaces.filter((s) => s.contributors.length > 1).length;
  assert.strictEqual(res.placed.length + res.unplaced.length, multi);
  const c = matrix.counts.primaryOwner;
  assert.strictEqual((c.explicit || 0) + (c.undecided || 0), multi);
  assert.strictEqual(Object.keys(sidecar.surfaces).length, res.placed.length);
});
