/* How the hit-test listing of one presented layer is paged. Pure: `page(cursor, limit)` is the caller's own validated, revision-pinned query.
 *   list(page)    the whole listing. The first page tells the total; the rest is read in a few lanes at once instead of one round trip after another.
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
  const PAGE = 8, LANES = 6, PAGES = 12;
  function fault(message) { const e = new Error(message); e.code = 'uncorrelated'; return e; }
  // Runs `job(value)` over `values`, at most LANES at a time, in order; the first failure rejects the whole.
  async function lanes(values, job) {
    const out = new Array(values.length); let next = 0;
    const lane = async () => { while (next < values.length) { const at = next++; out[at] = await job(values[at]); } };
    await Promise.all(Array.from({ length: Math.min(LANES, values.length) }, lane));
    return out;
  }
  async function list(page) {
    const first = await page(0, PAGE), total = first.total;
    let pose = first.layerMatrix || null;
    if (first.nextCursor === null) return { items: first.items, pose: pose };
    const rest = total - first.nextCursor, span = PAGE * Math.ceil(rest / PAGE / LANES), starts = [];
    for (let at = first.nextCursor; at < total; at += span) starts.push(at);
    const parts = await lanes(starts, async (start) => {
      const end = Math.min(total, start + span); let cursor = start, items = [];
      while (cursor < end) {
        const r = await page(cursor, Math.min(PAGE, end - cursor));
        if (r.total !== total) throw fault('Presented strokes changed between pages');
        if (r.layerMatrix) pose = r.layerMatrix;
        items = items.concat(r.items); cursor += r.items.length;
        if (r.nextCursor === null && cursor < end || !r.items.length) throw fault('Presented strokes page made no progress');
      }
      return items;
    });
    return { items: parts.reduce((all, items) => all.concat(items), first.items), pose: pose };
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
  return Object.freeze({ list: list, carry: carry, lanes: lanes });
}));
