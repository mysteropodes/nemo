/* Main Rive workflow for native projects (#2357). The job, its frame reads and the Rive Editor
 * conversation stay owned by Project/Rust (the desktop host talks to the editor's local MCP server);
 * this adapter only admits the range, forwards the cancel and reports as the baseline `exportRive`
 * reports: its progress line, its "cannot reach Rive Editor" message, its result fields. It answers
 * null while no native owner blocks, so the caller's legacy exporter runs exactly as before. */
(function (root, factory) {
  var api = factory(root);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeMainRiveExport = api;
}(typeof globalThis === 'object' ? globalThis : this, function (root) {
  'use strict';
  var DESKTOP_ONLY = 'Only available in the Nemo app (not in the browser preview).';
  var MAX_FRAMES = 1200; // The engine job's own cap.
  var UNAVAILABLE = 'Rive export is not available for native projects yet.';
  var TOO_LONG = 'Native Rive export is limited to {n} frames per artboard; shorten the work area.';
  // The baseline's messages (src/js/rive-export.js exportRive).
  var CONNECTING = 'Connecting to Rive Editor…';
  var UNREACHABLE = 'Cannot reach Rive Editor (MCP on 127.0.0.1:9791). Open Rive Editor with its MCP server running, then try again. Detail: ';
  // A failure after the first editor call leaves whatever the editor already built.
  var PARTIAL = '(Rive Editor may hold a partial artboard.)';
  var FAILED = 'Rive export failed';
  // The range holds content the native Rive plan does not admit yet (#2357); the plan is refused before anything is built.
  var PLAN_REFUSED = 'Rive export failed: this range holds content the Rive export does not support yet, such as images or bitmap brush strokes.';
  var RESULT_FIELDS = ['artboardId', 'artboardName', 'animationId', 'shapeCount', 'keyframeCount', 'cameraNested'];

  // A native-only sentence is its own SM.t key (rows in adapters/i18n-native-select.js); {slots} are filled after the lookup; English without a table or row.
  function say(s, vars) { var v = s; try { var r = root && root.SM && typeof root.SM.t === 'function' ? root.SM.t(s) : null; if (typeof r === 'string' && r) v = r; } catch (_) { v = s; } Object.keys(vars || {}).forEach(function (k) { v = v.split('{' + k + '}').join(vars[k]); }); return v; }
  function refusal(error) { return { ok: false, unavailable: true, error: error }; }
  function cancelled(opts) { return !!(opts && opts.signal && opts.signal.aborted); }
  function message(error) { return error && error.message ? error.message : String(error); }
  function create(ports) {
    ['authority', 'available', 'range'].forEach(function (key) {
      if (!ports || typeof ports[key] !== 'function') throw new TypeError('Main Rive export requires ' + key);
    });
    async function run(opts) {
      var authority = ports.authority();
      if (!authority) return null;
      if (!authority.isActive() || typeof authority.exportRive !== 'function') return refusal(say(UNAVAILABLE));
      if (!ports.available()) return { ok: false, error: say(DESKTOP_ONLY) };
      var range = ports.range(opts);
      if (!Number.isSafeInteger(range.start) || !Number.isSafeInteger(range.end) ||
          range.start < 0 || range.end < range.start) throw new Error('Native Rive export frame range is invalid');
      if (range.end - range.start >= MAX_FRAMES) return refusal(say(TOO_LONG, { n: String(MAX_FRAMES) }));
      if (cancelled(opts)) return { cancelled: true };
      var frames = [];
      for (var frame = range.start; frame <= range.end; frame++) frames.push(frame);
      var progress = (opts && typeof opts.onRiveProgress === 'function') ? opts.onRiveProgress : function () {};
      progress(say(CONNECTING));
      var receipt;
      try {
        receipt = await authority.exportRive(frames, opts && opts.onProgress, opts && opts.signal);
      } catch (error) {
        // The host opens the editor session before any frame is read: nothing was built.
        if (error && error.details && error.details.reason === 'rive_editor_unavailable') {
          return { ok: false, error: say(UNREACHABLE) + message(error) };
        }
        throw error;
      }
      if (receipt.status === 'cancelled') {
        // A cancel after the first editor call leaves the same partial artboard as a failure: say so.
        return receipt.externalEffectDisposition === 'indeterminate'
          ? { cancelled: true, partial: true, note: ' ' + say(PARTIAL) } : { cancelled: true };
      }
      if (receipt.status !== 'succeeded') {
        var partial = receipt.externalEffectDisposition === 'indeterminate';
        // The stable reason decides, never the engine's wording; that wording stays as the detail.
        if (receipt.errorReason === 'rive_plan_refused' && !partial) {
          return { ok: false, error: say(PLAN_REFUSED), partial: false, detail: receipt.errorMessage || '' };
        }
        return { ok: false, error: (receipt.errorMessage || say(FAILED)) + (partial ? ' ' + say(PARTIAL) : ''), partial: partial };
      }
      var result = { ok: true };
      RESULT_FIELDS.forEach(function (key) { if (key in receipt.rive) result[key] = receipt.rive[key]; });
      return result;
    }
    return Object.freeze({ run: run });
  }
  return Object.freeze({ create: create, MAX_FRAMES: MAX_FRAMES });
}));
