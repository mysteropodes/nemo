/* "Open Script…" (CS8-SDK #2354, I33 follow-up).
 * Owner: Ilya/Claude clean-slate session. Fixture: tests/script-native-open.test.cjs.
 * SMScript.openFile (nemo-script.js) delegates here: pick a .js/.nemo file, run its text through the runner it is given (SMScript.run),
 * and toast the result. Opening reads a file and writes nothing; the run decides where the script's writes go. On a native host
 * (a Tauri shell or an open native document) SMScript.run never builds the legacy API: it runs through NemoScriptNativeApi, so the
 * script's `nemo` is the native facade and its writes drain through the native entries. A native host therefore refuses here,
 * before any picker, without the native script module or without an active native document, with the same readiness the app menu
 * asks (app-menu-targets.js ctx-nemo-script). SMScript.api, the legacy builder, stays a refused legacy writer.
 * The script body runs in the page realm, as SMScript.run already did: common globals are shadowed as hygiene, which is not a
 * sandbox (script-native-api.js header, I30); the legacy writers it could still name stay wrapped by the desktop guard.
 */
(function (root, factory) {
  var cjs = typeof module === 'object' && module.exports;
  var api = factory(cjs ? require('./script-native-run.js') : root.NemoScriptNativeRun);
  if (cjs) module.exports = api; else root.NemoScriptNativeOpen = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Run) {
  'use strict';
  // A sentence is its own SM.t key (rows in adapters/i18n-native-ui.js); without the tables it stays the English given here.
  var NO_MODULE = 'Scripts require the native script module (not loaded).';
  var NO_DOCUMENT = 'Scripts run on an open native document only.';
  function translate(root, key) {
    try { return root.SM && typeof root.SM.t === 'function' ? root.SM.t(key) : key; } catch (_) { return key; }
  }
  // Whether a script may run now: an open and active native document whose ports a run can use (script-native-run.js portsOf).
  function ready(root) {
    try { return !!(Run && root.NemoScriptNativeApi && Run.portsOf(root)); } catch (_) { return false; }
  }
  // Why a native host may not open a script now, or null when it may (or when the host has no native model: the browser build).
  function refusal(root) {
    var Api = root.NemoScriptNativeApi;
    var nativeHost = !!root.__TAURI__ || !!(Api && typeof Api.owns === 'function' && Api.owns(root));
    if (!nativeHost) return null;
    if (!Api || !Run) return translate(root, NO_MODULE);
    return ready(root) ? null : translate(root, NO_DOCUMENT);
  }
  function toast(root, message) { if (typeof root.showToast === 'function') root.showToast(message); }
  // run(source, { name }) returns the runner's result, or a Promise of it.
  function openFile(root, run) {
    var refused = refusal(root);
    if (refused) { toast(root, refused); return false; }
    var doc = root.document, inp = doc.createElement('input');
    inp.type = 'file'; inp.accept = '.js,.nemo'; inp.style.display = 'none';
    doc.body.appendChild(inp);
    inp.addEventListener('change', function () {
      var f = inp.files && inp.files[0];
      if (!f) { inp.remove(); return; }
      var rd = new root.FileReader();
      rd.onload = function () {
        Promise.resolve(run(String(rd.result), { name: f.name })).then(function (r) {
          var error = r.error === NO_DOCUMENT ? translate(root, NO_DOCUMENT) : r.error;
          toast(root, r.ok ? ('Script « ' + f.name + translate(root, 'toastExecutedSuffix')) : ('« ' + f.name + ' » : ' + error));
          root.__nemoScriptLast = r; inp.remove();
        });
      };
      rd.readAsText(f);
    });
    inp.click();
    return true;
  }
  return Object.freeze({ ready: ready, refusal: refusal, openFile: openFile });
}));
