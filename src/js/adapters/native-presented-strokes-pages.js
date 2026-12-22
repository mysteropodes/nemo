/* The hit-test listings of the presented layers: what a client holds of them, and how a held one follows the client's own erases. `page(cursor, limit)`
 * is the caller's own validated, revision-pinned query.
 *   cache(ports)  the listings held, one per revision, presentation, layer and frame.
 *   lanes(values, job)   a few jobs at once instead of one round trip after another.
 *   carry(page, prior, change)   the listing after a client's own erases, from the one it already holds: an erase replaces its record IN PLACE by its
 *       islands and touches nothing else, so only the pages around each erased record are read. Every step is checked against what native answers (the
 *       neighbours, the matrices, the layer pose, the total); anything else - a held cell that was keyed, a linked fill, a textured brush, a pivot that
 *       follows the layer's bounds - answers null and the caller reads the whole listing. */
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativePresentedStrokesPages = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  const PAGE = 8, LANES = 6, PAGES = 12, HELD = 24, ITEMS = 32768;
  // Runs `job(value)` over `values`, at most LANES at a time, in order; the first failure rejects the whole.
  async function lanes(values, job) {
    const out = new Array(values.length); let next = 0;
    const lane = async () => { while (next < values.length) { const at = next++; out[at] = await job(values[at]); } };
    await Promise.all(Array.from({ length: Math.min(LANES, values.length) }, lane));
    return out;
  }
  const text = (v) => JSON.stringify(v);
  const alike = (a, b) => !!a && !!b && text(a) === text(b);
  const key = (item) => text([item.stableTarget.contextId, item.stableTarget.layerUid, item.stableTarget.frameScope.kind, item.stableTarget.frameScope.frame, item.stableTarget.strokeId]);
  // change: { frame, strokeIds }. Resolves { items, pose } or null.
  async function carry(page, prior, change) {
    const old = prior.items, at = change.strokeIds.map((id) => old.findIndex((i) => i.stableTarget.strokeId === id)).sort((a, b) => a - b), out = [];
    const plain = (i) => !!i && ['plain', 'shape'].includes(i.role) && !i.brush && i.stableTarget.frameScope.kind === 'authored' && i.stableTarget.frameScope.frame === change.frame;
    if (!at.length || at.some((i, n) => i < 0 || i === at[n - 1] || !plain(old[i])) || old.some((i) => i.owner && change.strokeIds.includes(i.owner))) return null;
    const known = new Set(old.map(key)), starts = at.map((i) => Math.max(0, i - 1));
    // Where each record was is where it still is, give or take the islands before it: those pages are asked for together, and read again only on a miss.
    const guesses = await lanes(starts, (start) => page(start, PAGE));
    let from = 0, total = null;
    for (const [n, index] of at.entries()) {
      for (; from < index; from++) out.push(old[from]);
      const before = out[out.length - 1], after = old[index + 1], next = after && key(after);
      let cursor = Math.max(0, out.length - 1), seen = [], found = -1, pages = 0;
      for (;;) {
        if (++pages > PAGES) return null;
        const skip = cursor - starts[n], held = pages === 1 && skip >= 0 && skip < guesses[n].items.length;
        const r = held ? Object.assign({}, guesses[n], { items: guesses[n].items.slice(skip) }) : await page(cursor, PAGE);
        if (total !== null && r.total !== total || !alike(r.layerMatrix || null, prior.pose || null) && (r.layerMatrix || prior.pose)) return null;
        total = r.total; seen = seen.concat(r.items);
        found = next ? seen.findIndex((i) => key(i) === next) : -1;
        if (found >= 0 || r.nextCursor === null) break;
        cursor = r.nextCursor;
      }
      if (before && !(seen.length && key(seen[0]) === key(before) && (change.strokeIds.includes(before.stableTarget.strokeId) || alike(seen[0], before)))) return null;
      if (next && (found < 0 || !change.strokeIds.includes(after.stableTarget.strokeId) && !alike(seen[found], after))) return null;
      const islands = seen.slice(before ? 1 : 0, next ? found : undefined), was = old[index];
      // The first island keeps the id (nothing left: the record is gone and only its neighbours prove the listing); every other one is new.
      if (!islands.length && !before && !next || islands.some((i, n) => !alike(i.matrix, was.matrix) || (n ? known.has(key(i)) : key(i) !== key(was)))) return null;
      islands.forEach((i) => out.push(i)); from = index + 1;
    }
    for (; from < old.length; from++) out.push(old[from]);
    return out.length === total ? { items: out, pose: prior.pose || null } : null;
  }
  // ports: { same(pinA, pinB), stable(target), list(page) } - the whole listing read from native is `list`.
  // The listing of one layer (and the geometry paged for its records) is a pure function of the pinned revision, the presentation (work id, view
  // generation), the layer and the frame, so a hover that walks every visible layer on each move reads each unchanged layer once; any commit or
  // re-presentation changes the key and reads afresh. An outline's own query names no view: a mere repaint keeps it.
  // At most HELD listings, and ITEMS items besides the one being read: oldest out.
  function cache(ports) {
    const held = new Map();
    function entry(o, selector) {
      const id = [o.info.instanceId, o.info.documentId, o.info.lifecycleGeneration, o.info.contentRevision, o.info.documentSnapshotId,
        o.workId, o.viewGeneration, selector.layerUid, selector.frame].join('|');
      let others = 0;
      for (const [old, e] of Array.from(held).reverse()) {
        if (old === id) continue;
        others += e.items ? e.items.length : 0;
        if (others > ITEMS) held.delete(old);
      }
      if (!held.has(id)) {
        const same = Array.from(held.values()).find((e) => ports.same(e.info, o.info) && e.layerUid === selector.layerUid && e.frame === selector.frame);
        if (held.size >= HELD) held.delete(held.keys().next().value);
        held.set(id, { items: null, pose: null, geometry: same ? same.geometry : new Map(), reading: null, info: o.info, layerUid: selector.layerUid, frame: selector.frame });
      }
      return held.get(id);
    }
    // The listing held for the revision a client's own erases started from (`change.revision`), or undefined.
    function before(now, change) {
      return Array.from(held.values()).reverse().find((e) => e.items && e.layerUid === now.layerUid && e.frame === now.frame && e.info.contentRevision === change.revision &&
        ['instanceId', 'documentId', 'lifecycleGeneration'].every((k) => e.info[k] === now.info[k]));
    }
    // `change` ({ revision, strokeIds }) is the caller's proof that nothing but its own erases of these strokes happened since that revision: the other
    // records keep their listing and their paged geometry (`carry` checks it page by page, and declines when it cannot).
    async function list(now, page, change) {
      const prior = change && before(now, change), moved = prior && await carry(page, prior, { frame: now.frame, strokeIds: change.strokeIds });
      if (!moved) return ports.list(page);
      moved.items.filter((i) => !change.strokeIds.includes(i.stableTarget.strokeId)).forEach((i) => ['', '|c', '|c-motion'].forEach((end) => {
        const k = ports.stable(i.stableTarget) + end;
        if (prior.geometry.has(k)) now.geometry.set(k, prior.geometry.get(k));
      }));
      return moved;
    }
    return Object.freeze({ entry: entry, list: list });
  }
  return Object.freeze({ cache: cache, carry: carry, lanes: lanes });
}));
