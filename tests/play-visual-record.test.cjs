'use strict';
const test = require('node:test'), assert = require('node:assert/strict'), crypto = require('node:crypto');
const { buildVisualRecord, linkageFor, LINK, EXPECT } = require('./desktop/play-visual-record.cjs');
const RUN = 'da5f47f9-5681-4e71-a0b6-aa7578b6b5fa';
const ret = (call, frame, extra = {}) => ({ event: 'navigate-return', instanceId: RUN, documentId: 'native-document-1', contentRevision: 0,
  hostCallOrdinal: call, workId: 'native-work-' + call, viewGeneration: call, intent: call, frame, result: true, ...extra });
const log = events => Buffer.from(events.map((event, i) => 'NEMO_PLAY_OBSERVER ' + JSON.stringify({ kind: 'event', sequence: i + 1, runId: RUN, event })).join('\n') + '\nnoise\n');
const png = Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), Buffer.alloc(8), Buffer.from([0, 0, 1, 64, 0, 0, 0, 180]), Buffer.alloc(20, 1)]);
const identity = { pid: 123, windowId: 81, sourceCommit: 'a'.repeat(40), executableSha256: 'b'.repeat(64) };
const review = f => ({ reviewer: 'independent-review', displayedFrame: f + 1, positionX: EXPECT[f][0], opacity: EXPECT[f][1], viewport: { x: 0, y: 0, width: 320, height: 180 } });
const stderr = log([{ event: 'ready' }, ret(5, 0), ret(6, 10), ret(7, 20), ret(9, 20), ret(8, 10, { result: false })]);
test('copies the observer linkage of the last successful return for the frame', () => {
  assert.deepEqual(linkageFor(require('./desktop/play-visual-record.cjs').observerEvents(stderr), 20), { instanceId: RUN, documentId: 'native-document-1',
    contentRevision: 0, hostCallOrdinal: 9, workId: 'native-work-9', viewGeneration: 9 });
  const r = buildVisualRecord({ stderr, frame: 10, file: 'frames/f10.png', png, identity, review: review(10) });
  assert.equal(r.hostCallOrdinal, 6);
  assert.equal(r.sha256, crypto.createHash('sha256').update(png).digest('hex'));
  assert.equal(r.windowOnly, true);
  assert.ok(LINK.every(k => r[k] !== undefined));
});
test('refuses to guess, with the specific reason', () => {
  const base = { stderr, frame: 0, file: 'f0.png', png, identity, review: review(0) };
  assert.doesNotThrow(() => buildVisualRecord(base));
  const cases = [['no-publication-for-frame', { stderr: log([{ event: 'ready' }]) }], ['file-relative', { file: '../x.png' }],
    ['file-relative', { file: '/abs.png' }], ['file-relative', { file: '.' }], ['file-relative', { file: 'a/' }], ['frame', { frame: 3 }],
    ['review', { review: { ...base.review, displayedFrame: 5 } }], ['review', { review: { ...base.review, reviewer: ' ' } }],
    ['review', { review: { ...base.review, opacity: 21 } }], ['review', { review: { ...base.review, positionX: 1 } }],
    ['no-publication-for-frame', { stderr: log([ret(5, 0, { workId: undefined })]) }], ['no-publication-for-frame', { stderr: log([ret(5, 0, { result: false })]) }],
    ['identity', { identity: { ...identity, pid: -1 } }], ['png-buffer', { png: Buffer.alloc(60) }],
    ['viewport', { review: { ...base.review, viewport: { x: 0, y: 0, width: 321, height: 180 } } }], ['run-mismatch', { runId: 'other' }]];
  for (const [code, bad] of cases) assert.throws(() => buildVisualRecord({ ...base, ...bad }), { code }, code);
});
test('restoredIds picks the last return the native log accepts, not just the last one', () => {
  const ids = new Set(['native-work-7']);
  const r = buildVisualRecord({ stderr, frame: 20, file: 'f20.png', png, identity, review: review(20), restoredIds: ids });
  assert.equal(r.workId, 'native-work-7');
  assert.throws(() => buildVisualRecord({ stderr, frame: 20, file: 'f20.png', png, identity, review: review(20), restoredIds: new Set(['x']) }),
    { code: 'no-restored-publication-for-frame' });
  assert.equal(buildVisualRecord({ stderr, frame: 0, file: 'f0.png', png, identity, review: review(0), runId: RUN }).frame, 0);
});
