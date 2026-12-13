'use strict';
// Primary acceptance owner by rule (CS8 #2349). Pure: no git, no network, no file access.
//
// The parity matrix (lib/parity-matrix.cjs) already derives `contributors` for every surface and
// accepts a `primaryOwner` in mapping.json only when it is one of them. This module chooses among
// those contributors for the surfaces where several issues contribute. It never invents an issue:
// the answer is always a contributor, and a surface no rule can place is returned as unplaced.
//
// Candidates start as the OPEN contributors (an open leaf still carries work to accept; closed is
// not acceptance, so a closed contributor is considered only when none is open). Then, in order,
// each rule keeps the candidates it supports, but only when that leaves at least one and strictly
// fewer than before; the first moment a single candidate remains, it is the owner.
//   open-sole      exactly one open contributor (no tie at all)
//   presenter      the candidate owning a task of a presenter outcome (B01-B11, the UI presenter and
//                  consumer-exit outcomes, whose leaves are named CS8-B05-TIMELINE and so on)
//   most-tasks     the candidate declaring the most of the surface's own tasks
//   scope-surface  the candidate whose issue text names this very surface (id)
//   scope-module   the candidate whose issue text names the surface's handler source file
// A title containing 'adapter' or 'presenter' was tried as a last rule and dropped: it put a kernel-less
// Figma import adapter on a layer-menu surface. What these rules cannot separate stays unassigned.
// Order is fixed; changing it changes the result, so tests pin it.

const RULES = ['open-sole', 'presenter', 'most-tasks', 'scope-surface', 'scope-module'];
const PRESENTER_OUTCOME = /^B\d/;

function handlerFile(row) {
  const m = ((row && row.handler || [])[0] || '').match(/src\/[^:\s]+/);
  return m ? m[0].split('/').pop() : null;
}

// ctx: { owners (merged task -> [{issue,state}]), tasks (tasks.json), baseline rows, scope (issues map) }
function assignOne(surface, ctx) {
  const outcomeOf = ctx.outcomeOf;
  const stateOf = ctx.stateOf;
  const scope = (n) => (ctx.scope[n] || {});
  const cov = {}, presenter = new Set();
  for (const t of surface.tasks) for (const o of ctx.owners[t] || []) {
    cov[o.issue] = (cov[o.issue] || 0) + 1;
    if (PRESENTER_OUTCOME.test(outcomeOf[t] || '')) presenter.add(o.issue);
  }
  const open = surface.contributors.filter((i) => stateOf[i] === 'open');
  let pool = open.length ? open : surface.contributors.slice();
  const allClosed = open.length === 0;
  const start = pool.slice();
  const tail = surface.id.slice(surface.id.indexOf(':') + 1);
  const file = handlerFile(ctx.baselineById[surface.id]);
  const steps = [
    ['presenter', (p) => p.filter((i) => presenter.has(i))],
    ['most-tasks', (p) => { const mx = Math.max(...p.map((i) => cov[i])); return p.filter((i) => cov[i] === mx); }],
    ['scope-surface', (p) => p.filter((i) => (scope(i).surfaces || []).includes(surface.id))],
    ['scope-module', (p) => (file ? p.filter((i) => (scope(i).files || []).includes(file)) : [])],
  ];
  let rule = pool.length === 1 ? 'open-sole' : null;
  for (const [name, keep] of steps) {
    if (pool.length === 1) break;
    const next = keep(pool);
    if (next.length >= 1 && next.length < pool.length) { pool = next; rule = name; }
  }
  const base = { id: surface.id, tasks: surface.tasks, contributors: surface.contributors, candidates: start, tail };
  if (pool.length === 1) return { ...base, owner: pool[0], rule, allClosed, tie: start.length > 1 };
  return { ...base, owner: null, rule: null, allClosed, remaining: pool };
}

// Surfaces needing a choice: several contributors and no explicit decision recorded in the mapping.
function assign({ matrix, owners, tasks, baseline, scope, mapping }) {
  const ctx = { owners, scope: scope || {}, outcomeOf: {}, stateOf: {}, baselineById: {} };
  for (const t of tasks) ctx.outcomeOf[t.task] = t.outcome;
  for (const list of Object.values(owners)) for (const o of list) ctx.stateOf[o.issue] = o.state;
  // Live state recorded with the issue text wins over the owners.json snapshot.
  for (const [n, e] of Object.entries(ctx.scope)) if (e.state) ctx.stateOf[n] = e.state;
  for (const r of baseline.rows) ctx.baselineById[r.id] = r;
  const decided = (id) => mapping && mapping.surfaces[id] && mapping.surfaces[id].primaryOwner !== undefined;
  const placed = [], unplaced = [];
  for (const s of matrix.surfaces) {
    if (s.contributors.length < 2) continue;
    const prior = decided(s.id) ? mapping.surfaces[s.id].primaryOwner : undefined;
    const r = assignOne(s, ctx);
    if (prior !== undefined) { r.existing = prior; }
    (r.owner ? placed : unplaced).push(r);
  }
  return { placed, unplaced };
}

module.exports = { RULES, assign, assignOne, handlerFile };
