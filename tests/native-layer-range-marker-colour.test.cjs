'use strict';
// The project read of the range view (native-object-project-reads.js readLayerRange): a layer marker may carry a hex colour or null
// (none stored; absent means the layer's label) and a name of 1 to 32 code points, as the engine prints them; anything else drops the read.
const test = require('node:test'), assert = require('node:assert/strict');
const Reads = require('../src/js/adapters/native-object-project-reads.js');

const PIN = { instanceId: 'instance-A', documentId: 'document-A', lifecycleGeneration: 3, contentRevision: 7, documentSnapshotId: 'native-object:document-A:7',
  totalFrames: 24, layers: [{ layerUid: 'L1', color: '#336699' }] };
const RANGE = { rawInPoint: 0, rawOutPoint: 23, inPoint: 0, outPoint: 23, hasCustomRange: false, hasTimeLink: false };

function read(markers) {
  const presentation = Object.assign({ owner: 'native', status: 'presented', contextId: 'scene-root', frame: 4 }, PIN);
  const state = { info: Object.assign({}, PIN), presented: Object.assign({ available: true, presentation }, PIN), ticket: 1, active: true, opening: false, pending: 0,
    synchronizing: false, projectionReady: true };
  const reads = Reads.create({
    state: () => state, settled: async () => {}, requestId: (kind) => kind + '-1',
    async dispatch(request) {
      const p = request.payload;
      return { apiVersion: 2, requestId: request.requestId, instanceId: PIN.instanceId, documentId: PIN.documentId, contentRevision: 7, ok: true,
        result: { kind: 'layerRange', instanceId: PIN.instanceId, documentId: PIN.documentId, atRevision: p.atRevision, documentSnapshotId: p.documentSnapshotId,
          contextId: p.contextId, layerUid: p.layerUid, frame: p.frame, range: Object.assign({ markers }, RANGE) } };
    },
  });
  return reads.readLayerRange('L1', 4, state.info);
}

test('a range read keeps a marker colour that is hex or null and a name of up to 32 code points', async () => {
  const markers = [{ frame: 1, name: '\u{1D11E}'.repeat(32), color: '#fff' }, { frame: 2, color: null }, { frame: 3, color: '#4A9EFF80' }, { frame: 5 }];
  const r = await read(markers);
  assert.ok(r, 'the read is kept');
  assert.deepEqual(r.range.markers, markers);
});

test('a range read whose marker colour or name the engine never prints is dropped', async () => {
  for (const bad of [{ frame: 1, color: 'red' }, { frame: 1, color: '#ffff' }, { frame: 1, color: '' }, { frame: 1, color: 1 }, { frame: 1, tint: '#fff' },
    { frame: 1, name: 'x'.repeat(33) }, { frame: 1, name: '' }]) assert.equal(await read([bad]), null, JSON.stringify(bad));
});
