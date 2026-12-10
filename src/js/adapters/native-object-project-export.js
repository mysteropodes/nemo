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
      request.destinationDirectory = destination;
      // A Lottie file holds every drawing of its range: sixteen frame budgets, the host's own bound.
      request.maximumEncodedBytes = (lottie ? 64 : 4) * 1024 * 1024;
      var receipt = await ports.invoke(request);
      if (lottie && receipt && receipt.status === 'failed' && receipt.published !== true &&
          /byte budget exceeded/.test(String(receipt.errorMessage))) {
        throw Object.assign(new Error('Native Lottie export exceeds its byte budget'), { code: 'lottie_too_large' });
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

  return Object.freeze({ run: run });
}));
