#!/usr/bin/env node
'use strict';
// Assign a primary acceptance owner to every parity surface with several contributing issues,
// by the fixed rules of lib/parity-owner-rules.cjs (CS8 #2349).
//
//   node scripts/nemo/parity-owners.cjs             write primaryOwner into mapping.json (only where none is
//                                                   recorded: an existing decision is never overwritten),
//                                                   then run node scripts/nemo/parity-matrix.cjs
//   node scripts/nemo/parity-owners.cjs --report    print the full ledger as JSON, write nothing
//   node scripts/nemo/parity-owners.cjs --refresh-scope   re-read the issue text through `gh api` into
//                                                   issue-scope.json (needs network; the rules read the file)
// Inputs: matrix.json, owners.json, ownership.json, tasks.json, baseline-surfaces.json, issue-scope.json.
// Generated: mapping.json primaryOwner entries (curated file, written here), then matrix.json and PARITY.md
// by parity-matrix.cjs.
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const lib = require('./lib/parity-matrix.cjs');
const rules = require('./lib/parity-owner-rules.cjs');

const DIR = path.resolve(__dirname, '..', '..', 'engineering', 'inventory', 'parity');
const file = (n) => path.join(DIR, n);
const readJson = (n) => JSON.parse(fs.readFileSync(file(n), 'utf8'));
const json = (v) => JSON.stringify(v, null, 2) + '\n';

function inputs() {
  const owners = lib.mergedOwners(readJson('owners.json'), readJson('ownership.json'));
  return { matrix: readJson('matrix.json'), owners, tasks: readJson('tasks.json'), baseline: readJson('baseline-surfaces.json'),
    scope: fs.existsSync(file('issue-scope.json')) ? readJson('issue-scope.json').issues : {}, mapping: readJson('mapping.json') };
}

function run() { return rules.assign(inputs()); }

// Apply: returns the new mapping. Surfaces already carrying a primaryOwner are left untouched.
function applyTo(mapping, placed) {
  const next = JSON.parse(JSON.stringify(mapping));
  for (const r of placed) {
    const m = next.surfaces[r.id];
    if (m && m.primaryOwner === undefined) m.primaryOwner = r.owner;
  }
  return next;
}

function scopeEntry(issue, surfaceIds) {
  const text = `${issue.title}\n${issue.body || ''}`;
  const files = [...new Set((text.match(/[A-Za-z0-9_.-]+\.(?:js|cjs|rs|html|css)\b/g) || []))].sort();
  const surfaces = surfaceIds.filter((id) => {
    const tail = id.slice(id.indexOf(':') + 1);
    if (tail.length < 5) return false;
    const esc = tail.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return new RegExp(`(?<![\\w-])${esc}(?![\\w-])`).test(text);
  }).sort();
  return { title: issue.title, files, surfaces };
}

function refreshScope() {
  const { matrix } = inputs();
  const wanted = [...new Set(matrix.surfaces.filter((s) => s.contributors.length > 1).flatMap((s) => s.contributors))].sort((a, b) => a - b);
  const ids = matrix.surfaces.map((s) => s.id);
  const issues = {};
  for (const n of wanted) {
    const raw = execFileSync('gh', ['api', `repos/mysteropodes/nemo/issues/${n}`], { encoding: 'utf8', maxBuffer: 1 << 26 });
    issues[n] = scopeEntry(JSON.parse(raw), ids);
  }
  return { schema: 'nemo.parity-issue-scope/1', snapshotAt: new Date().toISOString().slice(0, 10),
    note: 'Per contributing issue: title, source file names and parity surface ids its text mentions. Input of lib/parity-owner-rules.cjs; regenerate with parity-owners.cjs --refresh-scope.', issues };
}

function main() {
  const args = process.argv.slice(2);
  if (args.includes('--refresh-scope')) { fs.writeFileSync(file('issue-scope.json'), json(refreshScope())); return; }
  const res = run();
  if (args.includes('--report')) { console.log(JSON.stringify(res, null, 1)); return; }
  const next = applyTo(readJson('mapping.json'), res.placed);
  fs.writeFileSync(file('mapping.json'), json(next));
  execFileSync(process.execPath, [path.join(__dirname, 'parity-matrix.cjs')], { stdio: 'inherit' });
  console.log(`parity owners: ${res.placed.length} placed, ${res.unplaced.length} unplaced`);
}

if (require.main === module) main();
module.exports = { inputs, run, applyTo, scopeEntry };
