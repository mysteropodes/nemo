/* #2371 Review view, slice 2: the current profile a native edit stamps on the records it writes.
 * The baseline profile is state.userProfile (origin/main app.js:330-354, initUserProfile): an id generated once per
 * installation, plus the name and colour the person edits in Settings > Profile. tagOwner (tools.js:1978-2001) writes
 * ownerId/ownerName/ownerColor from it on every path a Draw, Pen, shape, Fill Brush or bitmap-brush commit creates, after
 * Mask mode's tags; serP keeps a tag only when it is non-empty. No profile, nothing is stamped (tagOwner returns early).
 * Pure: it reads the host state it is given and returns plain objects; it never writes to the project. */
(function (root, factory) {
  const api = factory(root);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeReviewOwner = api;
}(typeof globalThis === 'object' ? globalThis : this, function (global) {
  'use strict';

  // The native record admits review texts of at most 1024 characters (object_review_record.rs REVIEW_TEXT_MAX).
  const MAX_TEXT = 1024;
  const text = (value) => typeof value === 'string' && value.length > 0 && [...value].length <= MAX_TEXT;

  // { ownerId, ownerName?, ownerColor? } from the host's profile, or null when there is no usable profile.
  function profile(host) {
    const state = (host || global) && (host || global).state;
    const p = state && state.userProfile;
    if (!p || !text(p.id)) return null;
    const out = { ownerId: p.id };
    if (text(p.name)) out.ownerName = p.name;
    if (text(p.color)) out.ownerColor = p.color;
    return out;
  }

  // tagOwner on a committed stroke dictionary: Mask mode's tags (the shape becomes a mask of the layer with the chosen
  // combine mode), then the profile's owner tags. Returns a new dictionary; the one given is not changed.
  function tagOwner(host, dict) {
    const state = host && host.state, out = Object.assign({}, dict);
    if (state && state.maskMode) Object.assign(out, { isMask: true, maskMode: state.maskModeType || 'add' });
    return Object.assign(out, profile(host) || {});
  }

  // The vector batch members for `rule` ('stamp': tagOwner on every record the steps write; 'reclaim': forkIfForeignOwner
  // without a team folder, taking over only what another profile owns). Empty when there is no rule or no profile.
  function batchMembers(rule, host) {
    if (rule !== 'stamp' && rule !== 'reclaim') return {};
    const owner = profile(host);
    return owner ? { owner, ownerRule: rule } : {};
  }

  return Object.freeze({ MAX_TEXT, profile, tagOwner, batchMembers });
}));
