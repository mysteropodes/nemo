/* Kitsu publish from a native project (#2381 I44). The baseline publish renders an MP4 to a temporary file through
 * SMExport.exportMP4Silent and uploads it with the Kitsu client in kitsu.js. On a native project that same call already
 * renders its frames through the native PNG route (never the legacy renderer), so this module only decides when the menu
 * entry is available: a native project is active, on the desktop, and the native PNG route accepts a 1x opaque export. The
 * network code, endpoints, payloads and credentials stay in kitsu.js. Fixture: tests/kitsu-native-publish.test.cjs. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoKitsuNativePublish = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var NO_DOCUMENT = 'Open or create a native project first.';
  var DESKTOP = '{format} export of a native project is only available in the Nemo desktop app.';
  var OPAQUE = '{format} export of a native project needs 1× with an opaque background for this project.';
  function authority(root) {
    try { var a = root.NemoNativeOpacityCutover; return a && a.blocksLegacy() ? a : null; } catch (_) { return null; }
  }
  // null when the publish render can run; otherwise { sentence, vars } (an SM.t key and its slots).
  function refusal(root) {
    var native = authority(root);
    var active = false;
    try { active = !!native && native.isActive(); } catch (_) { active = false; }
    if (!native || !active) return { sentence: NO_DOCUMENT, vars: {} };
    if (!(root.__TAURI__ && root.__TAURI__.core)) return { sentence: DESKTOP, vars: { format: 'MP4 video' } };
    var png = null;
    try { png = typeof native.pngRefusal === 'function' ? native.pngRefusal(1, false) : null; } catch (_) { png = { code: 'unavailable' }; }
    return png ? { sentence: OPAQUE, vars: { format: 'MP4 video' } } : null;
  }
  function say(root, sentence, vars) {
    var out = sentence;
    try { var v = root.SM && typeof root.SM.t === 'function' ? root.SM.t(sentence) : null; if (typeof v === 'string' && v) out = v; } catch (_) { out = sentence; }
    return Object.keys(vars || {}).reduce(function (o, k) {
      var val = k === 'format' && root.SM && typeof root.SM.t === 'function' ? root.SM.t(vars[k]) || vars[k] : vars[k];
      return o.split('{' + k + '}').join(val);
    }, out);
  }
  // Menu predicate: the reason text (translated) or null.
  function reason(root) { var r = refusal(root); return r ? say(root, r.sentence, r.vars) : null; }
  return Object.freeze({ refusal: refusal, reason: reason });
}));
