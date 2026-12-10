'use strict';
// #2375. Mac trial 7d8d0e32 (point 11): MP4/ProRes on a native project failed with "invalid original object export
// request" because the frame directory in the system temp dir was outside the host's dynamic fs scope. The host now
// admits exactly `<temp>/sm-export-<digits>/<new dir>` (video_intermediate, Rust), and the raster exporters render
// their frames through the native PNG route there, then run the same ffmpeg invocation as the base app and clean up.
// What native PNG cannot render (scale other than 1x, transparent background) is refused up front, readable and typed.
// The whole real export.js runs here; only the Tauri boundary and the native authority are mocked.
const assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), test = require('node:test'), vm = require('node:vm');
const src = fs.readFileSync(path.join(__dirname, '../src/js/export.js'), 'utf8');
const plain = value => JSON.parse(JSON.stringify(value));

function harness(options = {}) {
  const calls = [];
  const native = options.native === false ? null : {
    blocksLegacy: () => true, isActive: () => true,
    exportPng: async (destination, frames, onProgress, signal) => {
      calls.push(['native-png', destination, Array.from(frames)]);
      if (options.nativeFails) throw new Error('native job failed');
      if (signal && signal.aborted) return { status: 'cancelled' };
      if (onProgress) onProgress(frames.length, frames.length);
      return { status: 'succeeded' };
    },
  };
  const tauri = {
    path: { tempDir: async () => options.temp === undefined ? '/var/folders/x/T/' : options.temp },
    fs: {
      mkdir: async dir => { calls.push(['mkdir', dir]); }, remove: async dir => { calls.push(['remove', dir]); },
      writeFile: async file => { calls.push(['legacy-write', file]); }, writeTextFile: async file => { calls.push(['legacy-write', file]); },
    },
    dialog: { save: async (o) => { calls.push(['pick-file']); return '/Users/me/out/animation.' + o.filters[0].extensions[0]; },
      open: async () => { calls.push(['pick-dir']); return '/Users/me/tiffs'; } },
    event: { listen: async () => () => {} },
    core: { invoke: async (command, args) => { calls.push([command, args.args]); if (options.ffmpegFails) throw new Error('ffmpeg exited with code 1'); return 0; } },
  };
  const window = { NemoNativeOpacityCutover: native };
  if (options.tauri !== false) window.__TAURI__ = tauri;
  const legacy = name => () => { throw new Error('legacy renderer reached: ' + name); };
  const ctx = { window, state: { fps: 24, waIn: 2, waOut: 4 }, console, setTimeout, atob,
    Date: Object.assign(function () {}, { now: () => 1700000000000 }), Math, Promise, JSON, Array, Object, String, Error, Uint8Array,
    document: { getElementById: () => null, createElement: legacy('document.createElement'), addEventListener() {} },
    paper: new Proxy({}, { get: (_t, key) => legacy('paper.' + String(key)) }),
    SMEngineBridge: new Proxy({}, { get: (_t, key) => legacy('SMEngineBridge.' + String(key)) }),
    saveAllLayerFrames: legacy('saveAllLayerFrames') };
  vm.createContext(ctx);
  vm.runInContext(src, ctx, { filename: 'export.js' });
  return { SM: window.SMExport, calls };
}

const WORK = '/var/folders/x/T/sm-export-1700000000000';
const FRAMES = /^\/var\/folders\/x\/T\/sm-export-1700000000000\/nemo-native-opacity-\d+-\d+$/;
// The encoder arguments of origin/main, with <in> standing for the frame directory.
const ENCODE = {
  mp4: out => [['-y', '-framerate', '24', '-i', '<in>/frame_%04d.png', '-c:v', 'h264_videotoolbox', '-pix_fmt', 'yuv420p', '-q:v', '65', '-profile:v', 'high', out]],
  prores: out => [['-y', '-framerate', '24', '-i', '<in>/frame_%04d.png', '-c:v', 'prores_ks', '-profile:v', '3', '-pix_fmt', 'yuv422p10le', out]],
  gif: out => [['-y', '-framerate', '24', '-i', '<in>/frame_%04d.png', '-vf', 'palettegen=stats_mode=diff', WORK + '/palette.png'],
    ['-y', '-framerate', '24', '-i', '<in>/frame_%04d.png', '-i', WORK + '/palette.png', '-lavfi', 'paletteuse=dither=bayer', '-loop', '0', out]],
  tiff: out => [['-y', '-start_number', '1', '-i', '<in>/frame_%04d.png', '-start_number', '1', out + '/frame_%04d.tif']],
};
function assertNativeRun(calls, expectedArgs) {
  assert.ok(!calls.some(call => call[0] === 'legacy-write'), 'no frame may be written by the legacy renderer');
  const order = calls.filter(call => call[0] !== 'pick-file' && call[0] !== 'pick-dir' && !(call[0] === 'mkdir' && call[1] !== WORK));
  assert.deepEqual(order.map(call => call[0]), ['mkdir', 'native-png', ...expectedArgs.map(() => 'run_ffmpeg'), 'remove']);
  assert.equal(order[0][1], WORK);
  const frames = order[1];
  assert.match(frames[1], FRAMES);
  assert.deepEqual(plain(frames[2]), [2, 3, 4]);
  assert.deepEqual(plain(order.slice(2, -1).map(call => call[1])), expectedArgs.map(args => args.map(arg => arg.replace('<in>', frames[1]))));
  assert.deepEqual(order.at(-1), ['remove', WORK]);
}

const VIDEO = [
  ['MP4 dialog', 'exportMP4', null, '/Users/me/out/animation.mp4', 'mp4'],
  ['MP4 silent (Kitsu, render queue)', 'exportMP4Silent', '/q/a.mp4', '/q/a.mp4', 'mp4'],
  ['ProRes dialog', 'exportProRes', null, '/Users/me/out/animation.mov', 'prores'],
  ['ProRes to path', 'exportProResToPath', '/q/a.mov', '/q/a.mov', 'prores'],
  ['GIF dialog', 'exportGIF', null, '/Users/me/out/animation.gif', 'gif'],
  ['GIF to path', 'exportGIFToPath', '/q/a.gif', '/q/a.gif', 'gif'],
];
for (const [label, entry, given, out, kind] of VIDEO) {
  test(label + ': native frames into <temp>/sm-export-<ts>, base ffmpeg arguments, work directory removed', async () => {
    const { SM, calls } = harness();
    const result = await (given ? SM[entry](given, {}) : SM[entry]({}));
    assert.deepEqual(plain(result), { ok: true, path: out });
    assert.equal(calls.some(call => call[0] === 'pick-file'), !given);
    assertNativeRun(calls, ENCODE[kind](out));
  });
}
test('TIFF sequence (dialog and to-dir) takes the same native route', async () => {
  for (const run of [SM => SM.exportTIFFSequence({}), SM => SM.exportTIFFSequenceToDir('/Users/me/tiffs', {})]) {
    const { SM, calls } = harness();
    assert.deepEqual(plain(await run(SM)), { ok: true, dir: '/Users/me/tiffs' });
    assertNativeRun(calls, ENCODE.tiff('/Users/me/tiffs'));
  }
});
test('MP4 quality reaches -q:v and a temp dir without a trailing separator still yields <temp>/sm-export-<ts>', async () => {
  const { SM, calls } = harness({ temp: '/var/folders/x/T' });
  await SM.exportMP4Silent('/q/a.mp4', { quality: 'draft', fps: 12 });
  const args = plain(calls.find(call => call[0] === 'run_ffmpeg')[1]);
  assert.equal(args[args.indexOf('-q:v') + 1], '35');
  assert.equal(args[args.indexOf('-framerate') + 1], '12');
  assertNativeRun(calls, [args.map(arg => arg.replace(FRAMES.exec(calls.find(call => call[0] === 'native-png')[1])[0], '<in>'))]);
});
test('a failing native render or encoder still removes the work directory and never falls back', async () => {
  for (const [options, message] of [[{ nativeFails: true }, /native job failed/], [{ ffmpegFails: true }, /ffmpeg exited with code 1/]]) {
    const { SM, calls } = harness(options);
    await assert.rejects(SM.exportMP4Silent('/q/a.mp4', {}), message);
    assert.deepEqual(calls.at(-1), ['remove', WORK]);
    assert.ok(!calls.some(call => call[0] === 'legacy-write'));
  }
});
test('a cancelled native render encodes nothing, cleans up and reports cancelled', async () => {
  const { SM, calls } = harness();
  assert.deepEqual(plain(await SM.exportProResToPath('/q/a.mov', { signal: { aborted: true } })), { cancelled: true });
  assert.deepEqual(calls.map(call => call[0]), ['mkdir', 'native-png', 'remove']);
});
test('what the native PNG route cannot render is refused up front: typed, readable, nothing touched', async () => {
  const refused = [
    [SM => SM.exportMP4({ scale: 2 }), 'MP4 video export of a native project supports only 1× scale.'],
    [SM => SM.exportMP4Silent('/q/a.mp4', { scale: 0.5 }), 'MP4 video export of a native project supports only 1× scale.'],
    [SM => SM.exportGIF({ scale: 2 }), 'GIF export of a native project supports only 1× scale.'],
    [SM => SM.exportGIFToPath('/q/a.gif', { scale: 2 }), 'GIF export of a native project supports only 1× scale.'],
    [SM => SM.exportProRes({ scale: 2 }), 'ProRes video export of a native project supports only 1× scale.'],
    [SM => SM.exportProRes({ alpha: true }), 'ProRes video export of a native project does not support a transparent background yet.'],
    [SM => SM.exportProResToPath('/q/a.mov', { alpha: true }), 'ProRes video export of a native project does not support a transparent background yet.'],
    [SM => SM.exportTIFFSequence({ scale: 2 }), 'TIFF sequence export of a native project supports only 1× scale.'],
    [SM => SM.exportTIFFSequenceToDir('/d', { scale: 2 }), 'TIFF sequence export of a native project supports only 1× scale.'],
    [SM => SM.exportLottie({}), 'Lottie export is not available for native projects yet.'],
  ];
  for (const [run, error] of refused) {
    const { SM, calls } = harness();
    assert.deepEqual(plain(await run(SM)), { ok: false, unavailable: true, error });
    assert.deepEqual(calls, []);
  }
});
test('a native project outside the desktop app never reaches the browser (Paper) video or GIF recorders', async () => {
  for (const [entry, label] of [['exportMP4', 'MP4 video'], ['exportGIF', 'GIF']]) {
    const { SM } = harness({ tauri: false });
    assert.deepEqual(plain(await SM[entry]({})), { ok: false, unavailable: true, error: label + ' export of a native project is only available in the Nemo desktop app.' });
  }
});
test('without a system temp dir the native export fails closed instead of rendering beside the output', async () => {
  const { SM, calls } = harness({ temp: null });
  await assert.rejects(SM.exportMP4Silent('/q/a.mp4', {}), /system temporary directory/);
  assert.deepEqual(calls, []);
});
