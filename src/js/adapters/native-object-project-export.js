/* Private export request/receipt adapter. The project session lends its owned
 * queue and immutable metadata; Rust owns rendering, artifacts and publication. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeObjectProjectExport = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';

  function integer(value, minimum) {
    return Number.isSafeInteger(value) && value >= minimum;
  }

  function run(ports, destination, frames, onProgress, signal, format, options) {
    var requested = Array.isArray(frames) ? frames.slice() : null;
    return ports.enqueue(async function (pin) {
      // #2357: one Lottie file covers one contiguous range up to the engine job's 1200-frame cap.
      var lottie = format === 'lottie';
      if (!requested || requested.length === 0 || requested.length > (lottie ? 1200 : 9999) ||
          !Array.from(requested).every(function (frame, index) {
            return integer(frame, 0) && frame < pin.totalFrames &&
              (index === 0 || requested[index - 1] < frame);
          })) throw new Error('Native object export frame range is invalid');
      var sequence = requested.length > 32;
      if (lottie && !requested.every(function (frame, index) { return frame === requested[0] + index; })) {
        throw new Error('Native object export frame range is invalid');
      }
      if (sequence && (format !== 'png' && !lottie || !requested.every(function (frame, index) {
        return frame === requested[0] + index;
      }))) throw new Error('Native object export frame range is invalid');
      if (signal && signal.aborted) return { status: 'cancelled' };

      var request = ports.frameRequest(requested[0], pin);
      // Layer Solo (#2371): the baseline export paints only the soloed layers; the set rides the request like the preview's.
      var solo = typeof ports.soloLayers === 'function' ? ports.soloLayers(pin) : [];
      if (Array.isArray(solo) && solo.length) request.soloLayers = solo.slice();
      if (sequence) request.frameRange = { start: requested[0], end: requested[requested.length - 1] };
      else if (requested.length > 1) request.frames = requested;
      var manifest = lottie ? ['animation.json'] : requested.map(function (_, index) {
        return 'frame_' + String(index + 1).padStart(4, '0') + '.' + format;
      });
      if (format === 'svg' || lottie) request.format = format;
      if (lottie && options && options.includeShadowGuides === true) request.includeShadowGuides = true;
      // #2375: the export modal's scale and transparent background ride a PNG request only when they differ from
      // 1x opaque; the host admits the closed scale list and its 4096 px frame bound.
      if (format === 'png' && options && options.scale !== undefined && options.scale !== 1) request.scale = options.scale;
      if (format === 'png' && options && options.transparentBackground === true) request.transparentBackground = true;
      request.destinationDirectory = destination;
      // A Lottie file holds every drawing of its range: sixteen frame budgets, the host's own bound.
      request.maximumEncodedBytes = (lottie ? 64 : 4) * 1024 * 1024;
      var receipt = await ports.invoke(request);
      if (lottie && receipt && receipt.status === 'failed' && receipt.published !== true &&
          receipt.errorReason === 'encoded_budget_exceeded') {
        throw Object.assign(new Error('Native Lottie export exceeds its byte budget'), { code: 'lottie_too_large' });
      }
      // #2357: any other correlated, unpublished Lottie failure stopped on a frame before a byte was written; the main
      // adapter reports it in the user's language with this detail, never as an unconfirmed publication.
      if (lottie && receipt && receipt.status === 'failed' && receipt.published !== true &&
          receipt.requestId === request.requestId && receipt.errorCode === 'frame_failed' &&
          receipt.externalEffectDisposition !== 'indeterminate') {
        throw Object.assign(new Error('Native Lottie export failed: ' + (receipt.errorMessage || 'frame_failed')),
          { code: 'lottie_frame_failed' });
      }
      // #2375: a correlated, unpublished failed PNG receipt says why the host could not render a frame (a scaled
      // layered composition, the per-frame byte budget ...): that reason reaches the user, not a generic one.
      // Lottie keeps its typed reasons above; SVG otherwise stays unconfirmed.
      if (format === 'png' && receipt && receipt.status === 'failed' && receipt.published !== true &&
          receipt.requestId === request.requestId && typeof receipt.errorMessage === 'string' && receipt.errorMessage) {
        throw Object.assign(new Error('Native export failed: ' + receipt.errorMessage), { code: receipt.errorCode || 'failed' });
      }
      if (!receipt || receipt.apiVersion !== 2 || receipt.requestId !== request.requestId ||
          receipt.instanceId !== request.instanceId || receipt.documentId !== request.documentId ||
          receipt.contentRevision !== request.contentRevision ||
          receipt.documentSnapshotId !== request.documentSnapshotId ||
          receipt.published !== true || receipt.cleanupComplete !== true ||
          receipt.status !== 'succeeded' || receipt.cleanupStatus !== 'complete' ||
          receipt.externalEffectDisposition !== 'committed' || receipt.errorCode !== null ||
          !Array.isArray(receipt.artifactFiles) || receipt.artifactFiles.length !== manifest.length ||
          !manifest.every(function (name, index) { return receipt.artifactFiles[index] === name; })) {
        throw new Error('Native export publication is unconfirmed');
      }
      if (onProgress) onProgress(requested.length, requested.length);
      return receipt;
    });
  }

  // #2357: one Rive animation, built by the host in the running Rive Editor, for one contiguous range of at
  // most 1200 frames. No destination: the editor holds the result. A failed or cancelled receipt is returned
  // for the caller to report (once an editor call went out it is `indeterminate`); only a malformed or
  // uncorrelated receipt throws. An abort while the host holds the conversation asks the host to cancel.
  function rive(ports, frames, onProgress, signal) {
    var requested = Array.isArray(frames) ? frames.slice() : null;
    return ports.enqueue(async function (pin) {
      if (!requested || requested.length === 0 || requested.length > 1200 ||
          !requested.every(function (frame, index) {
            return integer(frame, 0) && frame < pin.totalFrames && frame === requested[0] + index;
          })) throw new Error('Native object export frame range is invalid');
      if (signal && signal.aborted) return { status: 'cancelled' };
      var request = ports.frameRequest(requested[0], pin);
      var solo = typeof ports.soloLayers === 'function' ? ports.soloLayers(pin) : [];
      if (Array.isArray(solo) && solo.length) request.soloLayers = solo.slice();
      request.frameRange = { start: requested[0], end: requested[requested.length - 1] };
      request.format = 'rive';
      request.destinationDirectory = '';
      // The bytes sent to the editor: the host's own bound, the Lottie file budget.
      request.maximumEncodedBytes = 64 * 1024 * 1024;
      function abort() {
        if (typeof ports.cancel !== 'function') return;
        Promise.resolve().then(function () { return ports.cancel(request.requestId); }).catch(function () {});
      }
      if (signal) signal.addEventListener('abort', abort);
      var receipt;
      try { receipt = await ports.invoke(request); } finally { if (signal) signal.removeEventListener('abort', abort); }
      var succeeded = receipt && receipt.status === 'succeeded';
      if (!receipt || receipt.apiVersion !== 2 || receipt.requestId !== request.requestId ||
          receipt.instanceId !== request.instanceId || receipt.documentId !== request.documentId ||
          receipt.contentRevision !== request.contentRevision ||
          receipt.documentSnapshotId !== request.documentSnapshotId ||
          ['succeeded', 'failed', 'cancelled'].indexOf(receipt.status) < 0 ||
          receipt.cleanupStatus !== 'not_required' || receipt.cleanupComplete !== true ||
          !Array.isArray(receipt.artifactFiles) || receipt.artifactFiles.length !== 0 ||
          receipt.published !== succeeded ||
          (succeeded && (receipt.externalEffectDisposition !== 'committed' || receipt.errorCode !== null ||
            !receipt.rive || typeof receipt.rive !== 'object'))) {
        throw new Error('Native Rive export receipt is unconfirmed');
      }
      if (succeeded && onProgress) onProgress(requested.length, requested.length);
      return receipt;
    });
  }

  // The export surface of one project session. `session` lends its owner checks (`refusal`, `epoch`),
  // its queue (`enqueue(epoch, action)`), the request builder and the host commands.
  function bind(session) {
    function frames(format, destination, requested, onProgress, signal, options) {
      var refused = session.refusal();
      if (refused) return Promise.reject(new Error(refused));
      var submitted = session.epoch();
      var ports = {
        enqueue: function (action) { return session.enqueue(submitted, action); },
        frameRequest: session.frameRequest, soloLayers: session.soloLayers,
        invoke: session.invoke, cancel: session.cancel
      };
      return format === 'rive' ? rive(ports, requested, onProgress, signal)
        : run(ports, destination, requested, onProgress, signal, format, options);
    }
    return Object.freeze({
      png: function (destination, requested, onProgress, signal, options) {
        return frames('png', destination, requested, onProgress, signal, options);
      },
      svg: function (destination, requested, onProgress, signal) {
        return frames('svg', destination, requested, onProgress, signal);
      },
      lottie: function (destination, requested, signal, options) {
        return frames('lottie', destination, requested, undefined, signal, options);
      },
      rive: function (requested, onProgress, signal) {
        return frames('rive', '', requested, onProgress, signal);
      }
    });
  }

  return Object.freeze({ run: run, rive: rive, bind: bind });
}));
