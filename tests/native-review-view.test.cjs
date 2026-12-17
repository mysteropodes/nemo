'use strict';
// #2371 Review view, slice 3: the "Tout / Mes traits / Corrections" cycle on a native object project. Baseline origin/main
// timeline.js:11191-11202 cycles state.revisionView all -> mine -> revisions and the live scene builder filters and outlines
// with it (engine-bridge.js:1334-1344, 3408-3430). Natively the view and the profile id ride the preview request (`review`);
// the engine side is native-engine/tests/object_viewport_review.rs, the request/receipt exposure is in native-object-project.test.cjs.
const test = require('node:test'), assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path');
const View = require('../src/js/adapters/native-review-view.js');
const LABELS = { all: 'Tout', mine: 'Mes traits', revisions: 'Corrections' };

function button() {
  const set = new Set();
  return { textContent: 'Tout', classList: { toggle: (c, on) => (on ? set.add(c) : set.delete(c)), contains: (c) => set.has(c) } };
}
function rootFor({ native = true, profile = { id: 'u_ana', name: 'Ana', color: '#4a9eff' }, refuse = false } = {}) {
  const asked = [], toasts = [];
  const root = { state: { revisionView: 'all', userProfile: profile }, asked, toasts, showToast: (m) => toasts.push(m),
    NemoSelectCanvasIntent: { objectProject: () => native },
    NemoNativeViewAids: { presentAgain: (_root, refused) => { asked.push(root.state.revisionView); if (refuse) refused(); } } };
  return root;
}

test('the request carries the view and the profile id, and nothing for All without a profile', () => {
  const root = rootFor();
  assert.deepEqual(View.request(root), { view: 'all', ownerId: 'u_ana' }, 'All still outlines the corrections of others');
  root.state.revisionView = 'mine';
  assert.deepEqual(View.request(root), { view: 'mine', ownerId: 'u_ana' });
  root.state.revisionView = 'revisions';
  assert.deepEqual(View.request(root), { view: 'revisions', ownerId: 'u_ana' });
  const anonymous = rootFor({ profile: null });
  assert.equal(View.request(anonymous), null, 'All without a profile changes nothing');
  anonymous.state.revisionView = 'revisions';
  assert.deepEqual(View.request(anonymous), { view: 'revisions' });
  anonymous.state.revisionView = 'other';
  assert.equal(View.request(anonymous), null, 'an unknown view reads as All');
  assert.equal(View.request(rootFor({ profile: { id: '' } })), null, 'a profile without an id is no profile');
});

test('a click cycles All -> Mine -> Corrections -> All with the baseline labels, one native preview each, no toast', () => {
  const root = rootFor(), b = button();
  const seen = [];
  for (let i = 0; i < 3; i++) {
    assert.equal(View.toggle(root, b, LABELS), true);
    seen.push([root.state.revisionView, b.textContent, b.classList.contains('active')]);
  }
  assert.deepEqual(seen, [['mine', 'Mes traits', true], ['revisions', 'Corrections', true], ['all', 'Tout', false]]);
  assert.deepEqual(root.asked, ['mine', 'revisions', 'all'], 'each view asks for one more preview with the new view');
  assert.deepEqual(root.toasts, []);
});

test('a refused preview puts the previous view back and says so once; a legacy project keeps its own click', () => {
  const root = rootFor({ refuse: true }), b = button();
  assert.equal(View.toggle(root, b, LABELS), true);
  assert.deepEqual([root.state.revisionView, b.textContent, b.classList.contains('active')], ['all', 'Tout', false]);
  assert.deepEqual(root.toasts, ['Revision view could not be shown.']);
  const legacy = rootFor({ native: false });
  assert.equal(View.toggle(legacy, button(), LABELS), false);
  assert.equal(legacy.state.revisionView, 'all', 'the legacy handler owns the state');
  assert.deepEqual(legacy.asked, []);
});

test('the button hands the native route first, the desktop port reads the view, and no export builder reads it', () => {
  const timeline = fs.readFileSync(path.join(__dirname, '../src/js/timeline.js'), 'utf8');
  const at = timeline.indexOf("getElementById('btn-revision-view').addEventListener");
  const handler = timeline.slice(at, at + 700);
  assert.ok(handler.indexOf('NemoNativeReviewView.toggle(window,this,REVISION_VIEW_LABELS))return;') > 0);
  assert.ok(handler.indexOf('NemoNativeReviewView.toggle') < handler.indexOf('SMEngineBridge.renderNow()'), 'native route before the legacy repaint');
  const desktop = fs.readFileSync(path.join(__dirname, '../src/js/adapters/native-object-project-desktop.js'), 'utf8');
  assert.match(desktop, /review:function\(\)\{var R=root\.NemoNativeReviewView;return R&&typeof R\.request==='function'\?R\.request\(root\):null;\}/);
  for (const file of ['native-object-project.js', 'native-object-project-desktop.js', 'native-object-project-export.js']) {
    const text = fs.readFileSync(path.join(__dirname, '../src/js/adapters', file), 'utf8');
    for (const m of text.matchAll(/function (?:exportPng|exportSvg|exportFrames)[\s\S]{0,1200}/g)) assert.doesNotMatch(m[0], /review|revisionView/, file);
  }
  const html = fs.readFileSync(path.join(__dirname, '../src/index.html'), 'utf8');
  assert.ok(html.indexOf('js/adapters/native-review-owner.js') < html.indexOf('js/adapters/native-review-view.js'), 'the profile reader loads first');
});
