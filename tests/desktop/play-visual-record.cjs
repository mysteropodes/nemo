'use strict';
// OFFLINE helper. Never launches, builds, captures or drives a product.
//
// Builds the `raw.visual` record that tests/desktop/cs7-scenarios/play-resume.cjs
// requires for phases frame-0/10/20 and that play-publication-oracle.cjs
// (`visualEvidence`) checks. HYPOTHESIS, not a recovered original: no writer of
// this record exists in the tree, so the shape below is derived only from what
// `visualEvidence` and the scenario read. If the original N20R shape differs
// (question D on #2348), adjust here; the oracle stays the judge.
//
// Split of responsibilities:
//  - publication linkage (instanceId, documentId, contentRevision,
//    hostCallOrdinal, workId, viewGeneration) is COPIED from the observer's own
//    `navigate-return` event for that frame, never typed by hand and never
//    guessed; no matching event means no record.
//  - what a reviewer saw in the owned window (displayedFrame, positionX, opacity,
//    viewport, reviewer) and the process identity are passed in explicitly. They
//    are testimony, not derived.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const LINK = ['instanceId', 'documentId', 'contentRevision', 'hostCallOrdinal', 'workId', 'viewGeneration'];
const FRAMES = [0, 10, 20];
// Values the oracle's visualEvidence requires per frame: [positionX, opacity].
const EXPECT = { 0: [0, 20], 10: [64, 50], 20: [128, 80] };
const fail = code => { throw Object.assign(new Error(code), { code }); };
const need = (ok, code) => { if (!ok) fail(code); };
const safe = n => Number.isSafeInteger(n) && n >= 0;

function observerEvents(stderr, runId) {
  need(Buffer.isBuffer(stderr), 'stderr-buffer');
  const events = [];
  for (const line of stderr.toString('utf8').split('\n')) {
    if (!line.startsWith('NEMO_PLAY_OBSERVER ')) continue;
    const r = JSON.parse(line.slice('NEMO_PLAY_OBSERVER '.length));
    need(runId === undefined || r.runId === runId, 'run-mismatch');
    if (r.kind === 'event' && r.event) events.push(r.event);
  }
  return events;
}

// The oracle accepts any successful navigate-return for the frame whose workId
// was presented after restore; the LAST one is the settled state the reviewer
// looked at, so that is the one linked.
// `restoredIds` (optional Set of workIds the NATIVE log shows as presented after
// restore, the oracle's own condition) narrows the candidates: the last return
// is not necessarily one the oracle will accept. Without it the caller must
// accept that the oracle may still reject the link.
function linkageFor(events, frame, restoredIds) {
  need(FRAMES.includes(frame), 'frame');
  const hits = events.filter(e => e.event === 'navigate-return' && e.result === true && e.frame === frame &&
    LINK.every(k => e[k] !== undefined && e[k] !== null) && (!restoredIds || restoredIds.has(e.workId)));
  need(hits.length > 0, restoredIds ? 'no-restored-publication-for-frame' : 'no-publication-for-frame');
  const e = hits[hits.length - 1];
  return Object.fromEntries(LINK.map(k => [k, e[k]]));
}

function buildVisualRecord({ stderr, frame, file, png, identity, review, runId, restoredIds }) {
  need(typeof file === 'string' && /[^\\/]$/.test(file) && file !== '.' && !path.isAbsolute(file) &&
    !file.split(/[\\/]/).includes('..'), 'file-relative');
  need(Buffer.isBuffer(png) && png.length > 33 && png.subarray(0, 8).equals(Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])), 'png-buffer');
  need(identity && safe(identity.pid) && safe(identity.windowId) && /^[0-9a-f]{40}$/.test(identity.sourceCommit) &&
    /^[0-9a-f]{64}$/.test(identity.executableSha256), 'identity');
  need(FRAMES.includes(frame), 'frame');
  need(review && typeof review.reviewer === 'string' && review.reviewer.trim() && review.displayedFrame === frame + 1 &&
    review.positionX === EXPECT[frame][0] && review.opacity === EXPECT[frame][1], 'review');
  const v = review.viewport;
  need(v && ['x', 'y', 'width', 'height'].every(k => safe(v[k])) && v.width > 0 && v.height > 0 &&
    v.x + v.width <= png.readUInt32BE(16) && v.y + v.height <= png.readUInt32BE(20), 'viewport');
  return { frame, file, ...linkageFor(observerEvents(stderr, runId), frame, restoredIds),
    pid: identity.pid, windowId: identity.windowId, sourceCommit: identity.sourceCommit,
    executableSha256: identity.executableSha256, windowOnly: true, reviewed: true,
    reviewer: review.reviewer, displayedFrame: review.displayedFrame, positionX: review.positionX,
    opacity: review.opacity, viewport: { x: v.x, y: v.y, width: v.width, height: v.height },
    sha256: crypto.createHash('sha256').update(png).digest('hex') };
}

if (require.main === module) {
  const a = process.argv.slice(2), get = k => { const i = a.indexOf(k); return i >= 0 ? a[i + 1] : undefined; };
  try {
    need(a.length === 10 && ['--stderr', '--png', '--review', '--frame', '--file'].every(k => get(k) !== undefined), 'usage');
    const review = JSON.parse(fs.readFileSync(get('--review'), 'utf8'));
    const record = buildVisualRecord({ stderr: fs.readFileSync(get('--stderr')), frame: Number(get('--frame')),
      file: get('--file'), png: fs.readFileSync(get('--png')), identity: review.identity, review, runId: review.runId });
    process.stdout.write(JSON.stringify(record, null, 2) + '\n');
  } catch (e) { process.stdout.write(JSON.stringify({ status: 'partial', code: e.code || 'invalid' }) + '\n'); process.exitCode = 1; }
}
module.exports = { buildVisualRecord, linkageFor, observerEvents, LINK, EXPECT };
