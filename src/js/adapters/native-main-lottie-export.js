/* Main Lottie picker and file workflow for native projects (#2357). The job, the
 * artifact and its publication stay owned by Project/Rust; this adapter only pins the
 * owner across the save dialog and reports. It answers null while no native owner
 * blocks, so the caller's legacy writer runs exactly as before. */
(function (root, factory) {
  var api = factory(root);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeMainLottieExport = api;
}(typeof globalThis === 'object' ? globalThis : this, function (root) {
  'use strict';
  var PIN_FIELDS = ['instanceId', 'documentId', 'contentRevision', 'documentSnapshotId', 'lifecycleGeneration'];
  var DESKTOP_ONLY = 'Disponible uniquement dans l\'app Nemo (pas en preview navigateur).';
  var MAX_FRAMES = 1200; // The engine job's own cap; the host admits a whole range for one file.
  var UNAVAILABLE = 'Lottie export is not available for native projects yet.';
  var TOO_LONG = 'Native Lottie export is limited to {n} frames per file; shorten the work area.';
  var TOO_LARGE = 'The Lottie file would exceed {n} MB; shorten the work area or simplify the drawing.';
  var MAX_MEGABYTES = 64;
  // A native-only sentence is its own SM.t key (rows in adapters/i18n-native-labels.js); English without a table or row.
  var FRAME_FAILED = 'The Lottie export stopped on a frame it could not write. Nothing was saved; try again.';
  function localized(root, key, fallback, n) {
    var text = fallback;
    try { var t = root.SM && typeof root.SM.t === 'function' && root.SM.t(key); if (typeof t === 'string' && t && t !== key) text = t; } catch (_) { /* English */ }
    return text.replace('{n}', String(n));
  }
  function tooLong(root) { return localized(root, 'exportLottieTooLong', TOO_LONG, MAX_FRAMES); }
  function refusal(error) { return { ok: false, unavailable: true, error: error }; }
  function cancelled(opts) { return !!(opts && opts.signal && opts.signal.aborted); }
  function create(ports) {
    ['authority', 'available', 'range', 'pick', 'readText', 'includeShadowGuides'].forEach(function (key) {
      if (!ports || typeof ports[key] !== 'function') throw new TypeError('Main Lottie export requires ' + key);
    });
    // null: no native owner. A string: the typed refusal. Otherwise the admitted job.
    function admit(opts) {
      var authority = ports.authority();
      if (!authority) return null;
      if (!authority.isActive() || typeof authority.exportLottie !== 'function') return UNAVAILABLE;
      var range = ports.range(opts);
      if (!Number.isSafeInteger(range.start) || !Number.isSafeInteger(range.end) ||
          range.start < 0 || range.end < range.start) throw new Error('Native Lottie export frame range is invalid');
      if (range.end - range.start >= MAX_FRAMES) return tooLong(root);
      var frames = [];
      for (var frame = range.start; frame <= range.end; frame++) frames.push(frame);
      return { authority: authority, frames: frames };
    }
    function pin(authority) {
      var current = authority.identity();
      return PIN_FIELDS.map(function (key) { return current[key]; });
    }
    async function publish(job, outPath, opts) {
      if (cancelled(opts)) return { cancelled: true };
      var receipt;
      try {
        receipt = await job.authority.exportLottie(outPath, job.frames, opts && opts.signal,
          { includeShadowGuides: ports.includeShadowGuides() === true });
      } catch (error) {
        // The job refused an over-budget file and removed its staging: nothing was published.
        if (error && error.code === 'lottie_too_large') return refusal(localized(root, 'exportLottieTooLarge', TOO_LARGE, MAX_MEGABYTES));
        // The job stopped before writing anything: a clear refusal, with the engine's own words kept as the detail.
        if (error && error.code === 'lottie_frame_failed') {
          return Object.assign(refusal(localized(root, FRAME_FAILED, FRAME_FAILED)), { detail: error.message });
        }
        throw error;
      }
      // Reachable: the request adapter answers cancelled when the signal aborts while the job waits in the owner queue.
      if (receipt && receipt.status === 'cancelled') return { cancelled: true };
      if (!receipt || receipt.status !== 'succeeded' || receipt.published !== true || receipt.cleanupComplete !== true) {
        throw new Error('Native Lottie export publication is unconfirmed');
      }
      var result = { ok: true, path: outPath };
      // The preview reads the published artifact; a failed read-back never unpublishes it.
      try { result.json = JSON.parse(await ports.readText(outPath)); } catch (_) { /* no preview */ }
      return result;
    }
    async function toPath(outPath, opts) {
      var job = admit(opts);
      if (job === null) return null;
      if (typeof job === 'string') return refusal(job);
      if (!ports.available()) return { ok: false, error: DESKTOP_ONLY };
      return publish(job, outPath, opts);
    }
    async function run(opts) {
      var job = admit(opts);
      if (job === null) return null;
      if (typeof job === 'string') return refusal(job);
      if (!ports.available()) return { ok: false, error: DESKTOP_ONLY };
      if (cancelled(opts)) return { cancelled: true };
      var submitted = pin(job.authority);
      var outPath = await ports.pick();
      if (!outPath || cancelled(opts)) return { cancelled: true };
      var current = ports.authority();
      var latest = current && current.isActive() && pin(current);
      if (current !== job.authority || !latest || submitted.some(function (value, i) { return value !== latest[i]; })) {
        throw new Error('Native Lottie export owner changed while choosing destination');
      }
      return publish(job, outPath, opts);
    }
    return Object.freeze({ run: run, toPath: toPath });
  }
  return Object.freeze({ create: create, MAX_FRAMES: MAX_FRAMES });
}));
