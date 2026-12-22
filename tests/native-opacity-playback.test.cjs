'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');
const { extractFunction } = require('./fixtures/lib/sandbox.cjs');
const surface = require('../src/js/adapters/native-opacity-motion-surface.js');

const timeline = fs.readFileSync(path.join(__dirname, '../src/js/timeline.js'), 'utf8');
const app = fs.readFileSync(path.join(__dirname, '../src/js/app.js'), 'utf8');
const source = 'var playInt=null,playRaf=null,nativePlayScheduler=null,_nativeFrameNavigator=null;\n' +
  ['startNativePlay', 'advancePlayFrame', 'startPlay',
    'autoBakeThenResume', 'manualBakeCache', 'stopPlay', 'togglePlay'].map(name => extractFunction(timeline, name)).join('\n') +
  extractFunction(app, 'goToFrame');

function deferred() {
  let resolve;
  const promise = new Promise(yes => { resolve = yes; });
  return { promise, resolve };
}
function receipt(frame, identity, status = 'presented') {
  return { owner: 'native', status, frame, ...identity, lifecycleGeneration: 1,
    viewGeneration: frame + 1, workId: `frame-${frame}` };
}
function harness(options = {}) {
  let now = 0, nextRaf = 0;
  const rafs = new Map(), hostFrames = [], paints = [], audio = [], legacy = [], toasts = [];
  const identity = { instanceId: 'instance-a', documentId: 'document-a', contentRevision: 0 };
  const state = { playing: false, playDir: 1, currentFrame: 0, totalFrames: 21,
    fps: 10, waIn: 0, waOut: 20, loopPlayback: false, pingPongPlayback: false };
  const playButton = { innerHTML: '', classList: { add() {}, remove() {} } };
  const frameInput = { value: 1 };
  const controller = {
    blocksLegacy: () => options.native !== false,
    isActive: () => options.active !== false,
    identity: () => ({ ...identity }),
    async presentPreview(frame) {
      const result = options.present ? await options.present(frame, identity) : receipt(frame, identity);
      hostFrames.push(frame);
      return result;
    }
  };
  const window = { NemoNativeOpacityCutover: controller,
    SMAudio: { onPlayStart: f => audio.push(['start', f]), onPlayStop: () => audio.push('stop'),
      onLoop: f => audio.push(['loop', f]) }, _curFrame: 0 };
  const sandbox = { window, state, SMAudio: window.SMAudio,
    NemoNativeOpacityMotionSurface: surface,
    document: { getElementById: id => id === 'btn-play' ? playButton : frameInput },
    performance: { now: () => now },
    requestAnimationFrame: function (fn) {
      assert.ok(this === undefined || this === window,
        'requestAnimationFrame must not receive the scheduler ports');
      rafs.set(++nextRaf, fn); return nextRaf;
    },
    cancelAnimationFrame: function (id) {
      assert.ok(this === undefined || this === window,
        'cancelAnimationFrame must not receive the scheduler ports');
      rafs.delete(id);
    }, clearInterval() {},
    showToast: message => toasts.push(message),
    updateUI: frameOnly => paints.push([state.currentFrame, frameOnly]),
    updatePlayhead: () => legacy.push('playhead'),
    saveAllLayerFrames: () => legacy.push('save'),
    loadFrame: () => legacy.push('load'),
    renderOS: () => legacy.push('onion'), renderArcs: () => legacy.push('arcs'),
    BrushMenu: null, selectedPaths: [], _nodeSel: [] };
  window.requestAnimationFrame = sandbox.requestAnimationFrame;
  window.cancelAnimationFrame = sandbox.cancelAnimationFrame;
  vm.createContext(sandbox);
  vm.runInContext(source, sandbox);
  async function tick(at) {
    now = at;
    const pending = [...rafs.values()];
    rafs.clear();
    for (const callback of pending) callback(now);
    await new Promise(resolve => setImmediate(resolve));
  }
  return { ...sandbox, controller, identity, hostFrames, paints, audio, legacy, toasts,
    tick, rafs, replace: () => { identity.documentId = 'document-b'; } };
}

test('shared playback step preserves work-area loop, ping-pong and audio boundaries', () => {
  const cases = [
    { cur: 4, dir: 1, loop: false, ping: false, next: null, afterDir: 1, audio: [] },
    { cur: 4, dir: 1, loop: true, ping: false, next: 2, afterDir: 1, audio: [['loop', 2]] },
    { cur: 4, dir: 1, loop: true, ping: true, next: 3, afterDir: -1, audio: [] },
    { cur: 2, dir: -1, loop: true, ping: true, next: 3, afterDir: 1, audio: [] },
    { cur: 2, dir: -1, loop: false, ping: false, next: null, afterDir: -1, audio: [] },
    { cur: 2, dir: 1, loop: true, ping: true, out: 2, next: 2, afterDir: -1, audio: [] },
  ];
  for (const c of cases) {
    const h = harness();
    Object.assign(h.state, { waIn: 2, waOut: c.out ?? 4, playDir: c.dir,
      loopPlayback: c.loop, pingPongPlayback: c.ping });
    assert.equal(h.advancePlayFrame(c.cur), c.next);
    assert.equal(h.state.playDir, c.afterDir);
    assert.equal(h.state.currentFrame, 0);
    assert.deepEqual(h.audio, c.audio);
    assert.deepEqual(h.hostFrames, []);
    assert.deepEqual(h.legacy, []);
  }
});

test('native Play presents wall-clock frames before publishing UI and never enters legacy cache or Paper', async () => {
  const h = harness();
  h.startPlay();
  await h.tick(1000);
  assert.equal(h.state.currentFrame, 10);
  await h.tick(2000);
  assert.equal(h.state.currentFrame, 20);
  await h.tick(2100);
  assert.equal(h.state.playing, false);
  assert.deepEqual(h.hostFrames, [10, 20, 20]); // Stop reasserts the committed native frame.
  assert.deepEqual(h.paints, [[10, true], [20, true], [20, true], [20, true]]);
  assert.deepEqual(h.legacy, []);
  assert.deepEqual(h.audio, [['start', 0], 'stop']);
  assert.equal(h.identity.contentRevision, 0);
});

test('slow native presentation coalesces elapsed frames and Stop invalidates the old receipt', async () => {
  const entered = deferred(), finish = deferred();
  const h = harness({ present: async (frame, identity) => {
    const captured = { ...identity };
    if (frame === 10) { entered.resolve(); await finish.promise; }
    return receipt(frame, captured);
  } });
  h.startPlay();
  await h.tick(1000);
  await entered.promise;
  await h.tick(1200); // No second host request while the first is outstanding.
  assert.deepEqual(h.hostFrames, []);
  h.stopPlay();
  finish.resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(h.state.currentFrame, 0);
  assert.equal(h.state.playing, false);
  assert.deepEqual(h.hostFrames, [10, 0]);
  assert.deepEqual(h.legacy, []);
});

test('a frame that outlasted its slot is followed at once by the frame the clock is at, one request at a time', async () => {
  const gates = [], asked = [];
  let inFlight = 0, most = 0;
  const h = harness({ present: async (frame, identity) => {
    asked.push(frame);
    most = Math.max(most, ++inFlight);
    const gate = deferred(); gates.push(gate);
    await gate.promise;
    inFlight--;
    return receipt(frame, identity);
  } });
  const settle = () => new Promise(resolve => setTimeout(resolve, 5));
  h.startPlay();
  await h.tick(100);
  assert.deepEqual(asked, [1]);
  await h.tick(450); // Three more slots go by while frame 1 is still being presented.
  assert.deepEqual(asked, [1], 'nothing is queued behind the frame in flight');
  gates.shift().resolve();
  await settle(); // No animation frame has run since the receipt.
  assert.equal(h.state.currentFrame, 1, 'the presented frame is committed before the next one is asked for');
  assert.deepEqual(asked, [1, 4], 'late frames are skipped: the next request is the frame due on the clock');
  gates.shift().resolve();
  await settle();
  assert.equal(h.state.currentFrame, 4);
  assert.deepEqual(asked, [1, 4], 'a frame that is not due yet waits for its animation frame');
  await h.tick(500);
  assert.deepEqual(asked, [1, 4, 5]);
  assert.equal(most, 1);
  h.stopPlay();
  gates.shift().resolve();
  await settle();
  assert.equal(h.state.currentFrame, 4, 'the frame in flight at Stop is never committed');
  assert.deepEqual(asked, [1, 4, 5, 4]);
  gates.shift().resolve();
  await settle();
  await h.tick(900);
  assert.deepEqual(asked, [1, 4, 5, 4], 'a stopped run asks for nothing more');
});

test('an animation frame that comes before the late request asks for nothing itself; Stop in between drops the request', async () => {
  const asked = [], turns = [], gates = { 1: deferred(), 3: deferred() };
  const h = harness({ present: async (frame, identity) => {
    asked.push(frame);
    if (asked.length < 3) await gates[frame].promise;
    return receipt(frame, identity);
  } });
  h.window.NemoNativePlaybackTick = { begin() {}, paint: () => true, turn: (root, fn) => turns.push(fn) };
  h.startPlay();
  await h.tick(100);
  await h.tick(250);
  gates[1].resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual([asked.length, turns.length], [1, 1]);
  await h.tick(300);
  assert.deepEqual(asked, [1], 'the work the presentation queued has not run yet');
  turns.shift()();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(asked, [1, 3]);
  await h.tick(450);
  gates[3].resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(turns.length, 1);
  h.stopPlay();
  await new Promise(resolve => setImmediate(resolve));
  const stopped = asked.length;
  turns.splice(0).forEach(fn => fn());
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(asked.length, stopped);
});

test('a gap of more than two seconds is not caught up: playback goes on with the next frame', async () => {
  const late = harness();
  late.state.totalFrames = 101; late.state.waOut = 100;
  late.startPlay();
  await late.tick(2000); // Exactly fps * 2 steps: still caught up.
  assert.equal(late.state.currentFrame, 20);
  await late.tick(4100); // 21 steps: the window slept, the clock starts again here.
  assert.equal(late.state.currentFrame, 21);
  await late.tick(4200);
  assert.equal(late.state.currentFrame, 22, 'the frames of the gap are not owed later either');
  late.stopPlay();
});

test('scrub after Stop wins over pending Play; replacement never restores the former owner', async () => {
  const entered = deferred(), finish = deferred();
  const h = harness({ present: async (frame, identity) => {
    const captured = { ...identity };
    if (frame === 10) { entered.resolve(); await finish.promise; }
    return receipt(frame, captured);
  } });
  h.startPlay();
  await h.tick(1000);
  await entered.promise;
  h.stopPlay();
  const scrub = h.goToFrame(5);
  finish.resolve();
  assert.equal(await scrub, true);
  assert.equal(h.state.currentFrame, 5);
  assert.deepEqual(h.hostFrames, [10, 5]);

  const other = harness();
  other.startPlay();
  other.replace();
  await other.tick(100);
  assert.equal(other.state.playing, false);
  assert.deepEqual(other.hostFrames, []);
  assert.deepEqual(other.legacy, []);
});

test('failed native receipt stops without publishing or falling through to legacy writers', async () => {
  const h = harness({ present: async (frame, identity) => receipt(frame, identity,
    frame === 10 ? 'deferred-occluded' : 'presented') });
  h.startPlay();
  await h.tick(1000);
  assert.equal(h.state.playing, false);
  assert.equal(h.state.currentFrame, 0);
  assert.deepEqual(h.legacy, []);
  assert.equal(h.toasts.length, 1);
});

test('Play can retry after an occluded frame when native authority remains active', async () => {
  let occluded = true;
  const attempts = [];
  const h = harness({ present: async (frame, identity) => {
    attempts.push(frame);
    if (occluded) {
      const error = new Error('native opacity frame presentation is deferred');
      error.code = 'native_preview_deferred';
      throw error;
    }
    return receipt(frame, identity);
  } });
  h.startPlay();
  await h.tick(500); // The host defers frame 5 while the window is occluded.
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(h.state.playing, false);
  assert.equal(h.state.currentFrame, 0, 'the deferred frame was never published');
  assert.equal(h.controller.isActive(), true, 'the native document is still available');
  assert.deepEqual(h.paints, [[0, true]], 'Stop redraws only the prior UI frame');
  assert.equal(attempts[0], 5);
  assert.ok(attempts.slice(1).length > 0 && attempts.slice(1).every(frame => frame === 0),
    'all deferred restoration attempts target the visible frame');

  const deferredAttempts = attempts.length;
  occluded = false;
  h.startPlay(); // Window is visible again; a fresh host request must present.
  await h.tick(1000);
  assert.equal(h.state.playing, true);
  assert.equal(h.state.currentFrame, 5);
  assert.deepEqual(h.hostFrames, [5]);
  h.stopPlay();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(h.state.playing, false);
  assert.deepEqual(h.hostFrames, [5, 5]);
  assert.deepEqual(attempts.slice(deferredAttempts), [5, 5]);
  assert.equal(h.identity.contentRevision, 0);
  assert.deepEqual(h.legacy, []);
});

test('rapid Stop and restart cannot publish a presentation from the former run', async () => {
  const entered = deferred(), finish = deferred();
  let first = true;
  const h = harness({ present: async (frame, identity) => {
    const captured = { ...identity };
    if (frame === 10 && first) { first = false; entered.resolve(); await finish.promise; }
    return receipt(frame, captured);
  } });
  h.startPlay();
  await h.tick(1000);
  await entered.promise;
  h.stopPlay();
  h.startPlay();
  finish.resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(h.state.currentFrame, 0);
  await h.tick(2000);
  assert.equal(h.state.currentFrame, 10);
  assert.deepEqual(h.hostFrames, [10, 0, 10]);
  assert.deepEqual(h.legacy, []);
  h.stopPlay();
});

test('single-frame work area stops without changing native document or presenting an out-of-range frame', async () => {
  const h = harness();
  h.state.waOut = 0;
  h.startPlay();
  await h.tick(100);
  assert.equal(h.state.playing, false);
  assert.equal(h.state.currentFrame, 0);
  assert.equal(h.identity.contentRevision, 0);
  assert.deepEqual(h.hostFrames, [0]);
  assert.deepEqual(h.legacy, []);
});

test('native disconnect and revision change end playback without restoring an obsolete frame', async () => {
  const h = harness();
  h.startPlay();
  h.controller.isActive = () => false;
  await h.tick(100);
  assert.equal(h.state.playing, false);
  assert.deepEqual(h.hostFrames, []);
  assert.deepEqual(h.legacy, []);

  const revision = harness();
  revision.startPlay();
  revision.identity.contentRevision = 1;
  await revision.tick(100);
  assert.equal(revision.state.playing, false);
  assert.deepEqual(revision.hostFrames, []);
  assert.deepEqual(revision.legacy, []);
});

test('blocked but inactive native owner cannot start Play or enter legacy playback', async () => {
  const h = harness({ active: false });
  h.startPlay();
  await h.tick(100);
  assert.equal(h.state.playing, false);
  assert.deepEqual(h.hostFrames, []);
  assert.deepEqual(h.legacy, []);
  assert.deepEqual(h.toasts, ['Native playback is unavailable']);
});

test('a rejected animation-frame registration leaves native Play retryable', () => {
  const owner = { isActive: () => true, identity: () =>
    ({ instanceId: 'instance-a', documentId: 'document-a', contentRevision: 0 }) };
  let requests = 0;
  const scheduler = surface.createPlaybackScheduler({
    frame: () => 0, fps: () => 24, playing: () => false, controller: () => owner,
    advance: frame => frame + 1, navigate: () => Promise.resolve(true), stop: () => {},
    now: () => 0, request: () => { if (++requests === 1) throw new Error('frame API unavailable'); return 1; },
    cancel: () => {}
  });
  assert.equal(scheduler.start(owner), false);
  assert.equal(scheduler.start(owner), true);
  assert.equal(requests, 2);
  assert.equal(scheduler.stop().wasNative, true);
});

test('native cache command is unavailable; legacy Play still takes its existing frame writer', async () => {
  const h = harness();
  h.manualBakeCache();
  assert.equal(h.toasts.length, 1);
  assert.deepEqual(h.legacy, []);
  const legacy = harness({ native: false });
  legacy.startPlay();
  await legacy.tick(100);
  assert.deepEqual(legacy.legacy, ['save', 'load', 'playhead']);
  legacy.stopPlay();
});
