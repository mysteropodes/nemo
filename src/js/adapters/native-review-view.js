/* #2371 Review view, slice 3: the "Tout / Mes traits / Corrections" cycle (#btn-revision-view) on a native object project.
 * Baseline origin/main: the button cycles state.revisionView all -> mine -> revisions (timeline.js:11191-11202), session only
 * (app.js:320), and the scene builder reads it as a render-only filter (engine-bridge.js:1334-1344): 'mine' leaves out every
 * item owned by another profile (an unowned item stays), 'revisions' keeps only the review ghosts and the active corrections.
 * Every live render also outlines another profile's active corrections in their owner colour (engine-bridge.js:3408-3430,
 * buildRevisionOutlineItems, an editor overlay) unless the view is 'mine', and only when there is a profile. Exports never
 * see the filter or the outline, and always leave the ghosts out.
 * Here the cycle is a view fact of the native preview request (`review`: the view and the current profile id), never a command:
 * the engine filters and outlines the presented frame only, so no document revision, history entry or export changes. When the
 * view is All and there is no profile, nothing is filtered or outlined and the request carries nothing. */
(function (root, factory) {
  var api = factory(typeof module === 'object' && module.exports ? require('./native-review-owner.js') : root.NemoNativeReviewOwner);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeReviewView = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Owner) {
  'use strict';
  var VIEWS = ['all', 'mine', 'revisions'];

  function viewOf(state) {
    return state && VIEWS.indexOf(state.revisionView) >= 0 ? state.revisionView : 'all';
  }

  // What the preview request carries for the current view: { view, ownerId? }, or null when it would change nothing.
  function request(root) {
    var view = viewOf(root && root.state);
    var owner = Owner && root ? Owner.profile(root) : null;
    if (view === 'all' && !owner) return null;
    var out = { view: view };
    if (owner) out.ownerId = owner.ownerId;
    return out;
  }

  function objectProject(root) {
    var I = root.NemoSelectCanvasIntent;
    try { return !!(I && typeof I.objectProject === 'function' && I.objectProject(root)); } catch (_) { return false; }
  }

  // The button shows the view as the baseline does: its label, lit for any view but All.
  function show(root, button, view, labels) {
    root.state.revisionView = view;
    if (!button) return;
    if (labels && labels[view]) button.textContent = labels[view];
    if (button.classList) button.classList.toggle('active', view !== 'all');
  }

  // A click on a native object project: the next view of the cycle, then one more preview of the current frame. A refused
  // preview puts the previous view back and says so once. Returns false when the legacy path owns the click.
  function toggle(root, button, labels) {
    if (!root || !root.state || !objectProject(root)) return false;
    var before = viewOf(root.state);
    var next = VIEWS[(VIEWS.indexOf(root.state.revisionView) + 1) % VIEWS.length];
    show(root, button, next, labels);
    var aids = root.NemoNativeViewAids;
    if (aids && typeof aids.presentAgain === 'function') {
      aids.presentAgain(root, function () {
        show(root, button, before, labels);
        if (typeof root.showToast === 'function') root.showToast('Revision view could not be shown.');
      });
    }
    return true;
  }

  return Object.freeze({ VIEWS: VIEWS, request: request, toggle: toggle });
}));
