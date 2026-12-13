'use strict';
// CS8-D08 I44 (#2381): publishing a native project to Kitsu. The real kitsu.js client runs against a fake fetch and a fake
// export owner; the real app-menu-targets decides availability. No network is touched.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const Pub = require('../src/js/application/kitsu-native-publish.js');
const Targets = require('../src/js/application/app-menu-targets.js');
const Service = require('../src/js/adapters/kitsu-service.js');
const source = fs.readFileSync(path.join(__dirname, '../src/js/kitsu.js'), 'utf8');

function nativeRoot({ active = true, blocks = true, png = null, tauri = true } = {}) {
  return {
    SM: { t: (k) => k },
    __TAURI__: tauri ? { core: {} } : undefined,
    NemoNativeOpacityCutover: { blocksLegacy: () => blocks, isActive: () => active, pngRefusal: () => png },
    NemoKitsuNativePublish: Pub,
  };
}

test('menu: available only with an active native project, desktop, and a 1x opaque PNG route', () => {
  assert.deepEqual(Targets.target(nativeRoot(), 'ctx-kitsu-publish'), { kind: 'native' });
  assert.deepEqual(Targets.target(nativeRoot({ active: false }), 'ctx-kitsu-publish'),
    { kind: 'unavailable', reason: 'Open or create a native project first.' });
  assert.equal(Targets.target(nativeRoot({ blocks: false }), 'ctx-kitsu-publish').kind, 'unavailable');
  assert.match(Targets.target(nativeRoot({ png: { code: 'x' } }), 'ctx-kitsu-publish').reason, /^MP4 video export of a native project needs 1× with an opaque background/);
  const noDesktop = nativeRoot({ tauri: false });
  assert.match(Pub.reason(noDesktop), /only available in the Nemo desktop app/);
  const lone = nativeRoot(); delete lone.NemoKitsuNativePublish;
  assert.equal(Targets.target(lone, 'ctx-kitsu-publish').reason, 'Kitsu publishing is unavailable in native Nemo.');
});

test('menu reason goes through SM.t with the format slot translated', () => {
  const root = nativeRoot({ png: { code: 'x' } });
  root.SM.t = (k) => ({ 'MP4 video': 'vidéo MP4', '{format} export of a native project needs 1× with an opaque background for this project.': 'Export {format} : 1× opaque requis.' })[k] || k;
  assert.equal(Pub.reason(root), 'Export vidéo MP4 : 1× opaque requis.');
});

function client({ renderResult, statuses = [{ id: 's1', short_name: 'wfa' }] }) {
  const fetches = [], exported = [], removed = [];
  const root = {
    sessionStorage: { getItem: () => null, setItem() {}, removeItem() {} },
    document: { readyState: 'complete', addEventListener() {}, getElementById: () => null },
    NemoKitsuService: Service,
    SM: { t: (k) => k },
    state: {},
    SMExport: { isAvailable: () => true, exportMP4Silent: async (p, o) => { exported.push([p, o]); return renderResult; } },
    __TAURI__: {
      path: { tempDir: async () => '/tmp/' },
      fs: { readFile: async () => new Uint8Array([1, 2, 3]) },
      http: {
        fetch: async (url, o) => {
          fetches.push([url, o]);
          const json = (v) => ({ ok: true, status: 200, json: async () => v });
          if (url.endsWith('/shots/sh1/preview-files')) return json([{ id: 'p0' }]);
          if (url.endsWith('/task-status')) return json(statuses);
          if (url.endsWith('/comment')) return json({ id: 'c1' });
          if (url.endsWith('/add-preview')) return json({ id: 'pf1' });
          return { ok: true, status: 201, json: async () => ({}) };
        },
      },
    },
  };
  root.window = root;
  root.FormData = FormData; root.Blob = Blob; root.URLSearchParams = URLSearchParams;
  vm.runInNewContext(source, root, { filename: 'src/js/kitsu.js' });
  root.state.kitsuShot = { session: { serverUrl: 'https://k.example', accessToken: 'TOKEN' }, shotId: 'sh1', taskId: 't1' };
  return { root, fetches, exported };
}

test('publish: the MP4 comes from the export owner, upload payloads are the base ones, token only in the header', async () => {
  const { root, fetches, exported } = client({ renderResult: { ok: true } });
  const phases = [];
  const res = await root.SMKitsu.publish((p) => phases.push(p));
  assert.deepEqual({ ok: res.ok, version: res.version, statusChanged: res.statusChanged }, { ok: true, version: 'v002', statusChanged: true });
  assert.deepEqual(phases, ['render', 'upload', 'done']);
  assert.equal(exported.length, 1);
  assert.match(exported[0][0], /^\/tmp\/sm-kitsu-\d+\.mp4$/);
  const urls = fetches.map((f) => f[0]);
  assert.deepEqual(urls.map((u) => u.replace('https://k.example/api', '')), [
    '/shots/sh1/preview-files', '/task-status', '/actions/tasks/t1/comment', '/actions/tasks/t1/comments/c1/add-preview',
    '/pictures/preview-files/pf1']);
  assert.ok(urls.every((u) => u.startsWith('https://k.example/')), 'no other host');
  assert.equal(JSON.parse(fetches[2][1].body).task_status_id, 's1');
  assert.equal(JSON.parse(fetches[3][1].body).revision, 2);
  assert.equal(fetches[4][1].headers.Authorization, 'Bearer TOKEN');
  assert.ok(!JSON.stringify(fetches.map((f) => [f[0], f[1].body && typeof f[1].body === 'string' ? f[1].body : ''])).includes('TOKEN'));
});

test('publish: a native refusal of the render is shown as is and nothing is sent after the read', async () => {
  const error = 'MP4 video export of a native project needs 1× with an opaque background for this project.';
  const { root, fetches } = client({ renderResult: { ok: false, unavailable: true, error } });
  await assert.rejects(() => root.SMKitsu.publish(), (e) => e.message === error);
  assert.ok(fetches.every((f) => f[1].method === 'GET' || f[1].method === undefined), 'no comment or upload was posted');
});

test('publish: a failed render without a typed refusal keeps the base message', async () => {
  const { root } = client({ renderResult: { ok: false, error: 'ffmpeg' } });
  await assert.rejects(() => root.SMKitsu.publish(), (e) => e.message === 'Échec du rendu MP4');
});
