/* L09-K public v2 contract of the native SVG, Lottie, Rive and media export jobs: begin payloads, job receipt, correlation.
 * Pure validation: no state, no transport. The adapters build their payloads through it and the common SDK joins it
 * through compose(); the native owner stays the only authority and repeats every rule on the pinned snapshot. */
(function (root, factory) {
  const core = typeof module === 'object' && module.exports ? require('./native-media-export-core.js') : root.NemoNativeMediaExportCore;
  const api = factory(core);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeMediaExportContract = api;
}(typeof globalThis === 'object' ? globalThis : this, function (core) {
  'use strict';

  const SVG_BEGIN = 'job.export.svg.begin', SVG_STATUS = 'job.export.svg.status', SVG_CANCEL = 'job.export.svg.cancel';
  const MEDIA_BEGIN = 'job.export.media.begin', MEDIA_STATUS = 'job.export.media.status', MEDIA_CANCEL = 'job.export.media.cancel';
  const LOTTIE_BEGIN = 'job.export.lottie.begin', LOTTIE_STATUS = 'job.export.lottie.status', LOTTIE_CANCEL = 'job.export.lottie.cancel';
  const RIVE_BEGIN = 'job.export.rive.begin', RIVE_STATUS = 'job.export.rive.status', RIVE_CANCEL = 'job.export.rive.cancel';
  const BEGINS = [SVG_BEGIN, MEDIA_BEGIN, LOTTIE_BEGIN, RIVE_BEGIN];
  const OPS = new Set([SVG_BEGIN, SVG_STATUS, SVG_CANCEL, MEDIA_BEGIN, MEDIA_STATUS, MEDIA_CANCEL, LOTTIE_BEGIN, LOTTIE_STATUS, LOTTIE_CANCEL,
    RIVE_BEGIN, RIVE_STATUS, RIVE_CANCEL]);
  const MAX_LOTTIE_FRAMES = 1200; // MAX_OBJECT_LOTTIE_FRAMES (native_vector_export_lottie_job.rs): one file, so no receipt bound
  const MAX_RIVE_FRAMES = 1200; // MAX_OBJECT_RIVE_FRAMES (native_vector_export_rive_job.rs): no file, so no receipt bound
  // A Rive job's failure reasons (native_vector_export_rive_job.rs): the editor refused a call or its reply lacked what
  // the baseline reads, the range has no Rive plan, or the bytes for the editor passed the budget.
  const RIVE_REASONS = Object.freeze(core.REASONS.concat(['rive_editor_failed', 'rive_plan_refused', 'encoded_budget_exceeded']));
  // A Lottie job's one failure reason (native_vector_export_lottie_wire_receipt.rs): the document passed its byte budget.
  // Its receipts otherwise keep the shared staging invariant.
  const LOTTIE_REASONS = Object.freeze(core.REASONS.concat(['encoded_budget_exceeded']));
  const KINDS = ['still', 'sequence', 'video'];
  const FORMATS = ['png', 'svg'];
  // MAX_OBJECT_EXPORT_FRAMES (export_job.rs): frames of one host job. Sequences of more frames are several jobs of
  // the native plan; one receipt lists at most MAX_SEQUENCE_FRAMES names (a response is at most 4096 bytes).
  const MAX_JOB_FRAMES = 32;
  const MAX_SEQUENCE_FRAMES = core.MAX_LISTED_FILES;
  const MAX_DIMENSION = 4096; // object export OutputSpec bound (native_application_contract.rs admit_object)
  const FIXED_SPEC = Object.freeze({ kind: 'frame', format: 'rgba8', colorInterpretation: 'srgb', alphaMode: 'straight' });
  function fail(message) { throw new TypeError(message); }
  function oneOf(value, list, label) { if (!list.includes(value)) fail(`${label} is not admitted`); return value; }
  function dimension(value, label) {
    if (!Number.isSafeInteger(value) || value < 1 || value > MAX_DIMENSION) fail(`${label} must be an integer in 1..${MAX_DIMENSION}`);
    return value;
  }

  // Strictly ascending u32 frames, at most `max`; returns a frozen copy.
  function copyFrames(list, max) {
    core.rejectRaw(list);
    if (!Array.isArray(list) || list.length < 1 || list.length > max) fail(`frames must contain 1..${max} entries`);
    let previous = -1;
    return core.freeze(list.map((value, index) => {
      core.frame(value, `frames[${index}]`);
      if (value <= previous) fail('frames must be strictly ascending');
      previous = value;
      return value;
    }));
  }
  // The Solo view of the layers (#2371): at most 512 bounded ids, strictly ascending (so unique); returns a frozen copy.
  const MAX_SOLO_LAYERS = 512;
  function copySolo(list) {
    core.rejectRaw(list);
    if (!Array.isArray(list) || list.length > MAX_SOLO_LAYERS) fail(`soloLayers must be a list of at most ${MAX_SOLO_LAYERS} layer ids`);
    return core.freeze(list.map((uid, index) => {
      core.id(uid, `soloLayers[${index}]`);
      if (index > 0 && uid <= list[index - 1]) fail('soloLayers must be strictly ascending');
      return uid;
    }));
  }
  function svgBegin(payload) {
    core.exact(payload, ['documentSnapshotId', 'contextId', 'outputHandle', 'frames'], ['soloLayers'], 'SVG begin');
    if (Object.prototype.hasOwnProperty.call(payload, 'soloLayers')) copySolo(payload.soloLayers);
    core.id(payload.documentSnapshotId, 'documentSnapshotId');
    if (payload.contextId !== 'scene-root') fail('contextId must be scene-root');
    core.id(payload.outputHandle, 'outputHandle');
    copyFrames(payload.frames, MAX_JOB_FRAMES);
  }
  // #2357: one inclusive range start..end of the pinned snapshot; both bounds are named.
  function rangeBegin(payload, optional, label, max) {
    core.exact(payload, ['documentSnapshotId', 'contextId', 'outputHandle', 'range'], optional, label);
    core.id(payload.documentSnapshotId, 'documentSnapshotId');
    if (payload.contextId !== 'scene-root') fail('contextId must be scene-root');
    core.id(payload.outputHandle, 'outputHandle');
    core.exact(payload.range, ['start', 'end'], [], 'range');
    const start = core.frame(payload.range.start, 'range.start'), end = core.frame(payload.range.end, 'range.end');
    if (end < start) fail('range.end must not precede range.start');
    if (end - start + 1 > max) fail(`a ${label.split(' ')[0]} export covers at most ${max} frames`);
  }
  // One file. Size, frame rate and background are the pinned project's.
  function lottieBegin(payload) {
    rangeBegin(payload, ['includeShadowGuides'], 'Lottie begin', MAX_LOTTIE_FRAMES);
    if (Object.prototype.hasOwnProperty.call(payload, 'includeShadowGuides') && typeof payload.includeShadowGuides !== 'boolean') fail('includeShadowGuides must be a boolean');
  }
  // One animation built in the Rive Editor the host reaches; the wire names no endpoint, and outputHandle is opaque.
  function riveBegin(payload) { rangeBegin(payload, [], 'Rive begin', MAX_RIVE_FRAMES); }
  // `range` members absent mean the project work area (baseline exportFrameRange: `opts.start !== undefined ? opts.start : waIn`).
  // Both present: the SVG job's invalid_range rule (start <= end). A still names its frame (start === end).
  function range(value, kind) {
    core.exact(value, [], ['start', 'end'], 'range');
    const start = Object.prototype.hasOwnProperty.call(value, 'start') ? core.frame(value.start, 'range.start') : null;
    const end = Object.prototype.hasOwnProperty.call(value, 'end') ? core.frame(value.end, 'range.end') : null;
    if (start !== null && end !== null && end < start) fail('range.end must not precede range.start');
    if (kind === 'still' && (start === null || end === null || start !== end)) fail('a still names exactly one frame');
    if (kind === 'sequence' && start !== null && end !== null && end - start + 1 > MAX_SEQUENCE_FRAMES) {
      fail(`a sequence receipt lists at most ${MAX_SEQUENCE_FRAMES} frames`);
    }
    return { start, end };
  }
  function outputSpec(value) {
    core.exact(value, ['kind', 'format', 'width', 'height', 'colorInterpretation', 'alphaMode'], [], 'outputSpec');
    if (Object.keys(FIXED_SPEC).some((key) => value[key] !== FIXED_SPEC[key])) fail('outputSpec must be the straight-alpha sRGB rgba8 frame');
    dimension(value.width, 'outputSpec.width'); dimension(value.height, 'outputSpec.height');
  }
  // `fps || state.fps` and `MP4_QUALITY_QV[quality || 'high'] || '65'` (export.js): 0 and '' fall back, any other word is a key.
  function video(value) {
    core.exact(value, [], ['fps', 'quality'], 'video');
    if (Object.prototype.hasOwnProperty.call(value, 'fps') && (typeof value.fps !== 'number' || !Number.isFinite(value.fps) || value.fps < 0)) fail('video.fps must be a finite non-negative number');
    if (Object.prototype.hasOwnProperty.call(value, 'quality') && (typeof value.quality !== 'string' || !/^[A-Za-z0-9_-]{0,32}$/.test(value.quality))) fail('video.quality must be a short word');
  }
  function mediaBegin(payload) {
    core.exact(payload, ['documentSnapshotId', 'contextId', 'outputHandle', 'output', 'range'], ['outputSpec', 'video', 'soloLayers'], 'media begin');
    if (Object.prototype.hasOwnProperty.call(payload, 'soloLayers')) copySolo(payload.soloLayers);
    core.id(payload.documentSnapshotId, 'documentSnapshotId');
    if (payload.contextId !== 'scene-root') fail('contextId must be scene-root');
    core.id(payload.outputHandle, 'outputHandle');
    core.exact(payload.output, ['kind', 'frameFormat'], [], 'output');
    const kind = oneOf(payload.output.kind, KINDS, 'output.kind');
    const format = oneOf(payload.output.frameFormat, FORMATS, 'output.frameFormat');
    if (kind === 'video' && format !== 'png') fail('a video is made of PNG frames');
    range(payload.range, kind);
    const hasSpec = Object.prototype.hasOwnProperty.call(payload, 'outputSpec');
    const wantsSpec = format === 'png';
    if (wantsSpec !== hasSpec) fail(wantsSpec ? 'PNG frames require outputSpec' : 'SVG frames carry no outputSpec');
    if (hasSpec) outputSpec(payload.outputSpec);
    if (Object.prototype.hasOwnProperty.call(payload, 'video')) {
      if (kind !== 'video') fail('video options belong to a video export');
      video(payload.video);
    }
  }
  function jobId(payload, label) { core.exact(payload, ['jobId'], [], label); core.id(payload.jobId, 'jobId'); }
  function payload(operation, value) {
    if (operation === SVG_BEGIN) return svgBegin(value);
    if (operation === MEDIA_BEGIN) return mediaBegin(value);
    if (operation === LOTTIE_BEGIN) return lottieBegin(value);
    if (operation === RIVE_BEGIN) return riveBegin(value);
    return jobId(value, operation);
  }
  // #2357: a Rive job stages nothing (cleanup is never required) and its one effect is the editor, which has no
  // rollback: success names the output handle with no file, and a failure or cancellation after the first editor call
  // is indeterminate. Every other job keeps the shared staging invariant.
  function riveInvariant(r) {
    const effect = r.externalEffectDisposition, error = Object.prototype.hasOwnProperty.call(r, 'error');
    if (r.cleanup.status !== 'not_required') throw new Error('a Rive job stages nothing, so its cleanup is not_required');
    if (r.status === 'running') {
      if (r.artifact !== null || effect !== 'none' || error) throw new Error('running Rive job has no artifact, error or external effect');
    } else if (r.status === 'succeeded') {
      if (r.progress !== 1 || r.artifact === null || r.artifact.files.length || effect !== 'committed' || error) throw new Error('successful Rive job names its output handle with no file');
    } else if (r.artifact !== null || !['none', 'indeterminate'].includes(effect) || (r.status === 'failed') !== error) {
      // A failure names its error; a cancellation carries none (the shared JobReceipt codes name failures only).
      throw new Error('failed or cancelled Rive job exposes no artifact, at most an indeterminate effect, and an error only when failed');
    }
  }
  function result(operation, value) {
    core.rejectRaw(value);
    if ([RIVE_BEGIN, RIVE_STATUS, RIVE_CANCEL].includes(operation)) riveInvariant(core.receipt(value, RIVE_REASONS));
    else if ([LOTTIE_BEGIN, LOTTIE_STATUS, LOTTIE_CANCEL].includes(operation)) core.terminalInvariant(core.receipt(value, LOTTIE_REASONS));
    else core.terminalInvariant(core.receipt(value));
  }
  // Responses must belong to the request owner; a job receipt pins the requested snapshot or names the requested job.
  function correlate(q, r) {
    if (r.instanceId !== q.instanceId) fail('response owner mismatch');
    if (!r.ok) return;
    if (r.documentId !== q.documentId) fail('response document mismatch');
    if (BEGINS.includes(q.operation)) {
      if (r.result.pinnedRevision !== q.expectedRevision || r.result.documentSnapshotId !== q.payload.documentSnapshotId) fail('job receipt does not retain the requested snapshot');
    } else if (r.result.jobId !== q.payload.jobId) fail('job receipt names another job');
  }
  const own = Object.freeze({
    admitted: (operation) => OPS.has(operation),
    requiresRevision: (operation) => BEGINS.includes(operation),
    payload, result, correlate,
    paths: () => new Set(),
  });
  // The common SDK consumes one contract object; this composes it in front of the existing one without a second SDK seam.
  function compose(base) {
    if (!base) return own;
    return Object.freeze({
      admitted: (op) => own.admitted(op) || base.admitted(op),
      requiresRevision: (op) => own.admitted(op) ? own.requiresRevision(op) : base.requiresRevision(op),
      payload: (op, p, e) => own.admitted(op) ? own.payload(op, p) : base.payload(op, p, e),
      result: (op, v) => own.admitted(op) ? own.result(op, v) : base.result(op, v),
      correlate: (q, r) => own.admitted(q.operation) ? own.correlate(q, r) : base.correlate(q, r),
      paths: (op) => own.admitted(op) ? own.paths(op) : base.paths(op),
    });
  }
  return Object.freeze(Object.assign({
    compose, copyFrames, copySolo, KINDS, FORMATS, MAX_JOB_FRAMES, MAX_SEQUENCE_FRAMES, MAX_DIMENSION, FIXED_SPEC,
    SVG_BEGIN, SVG_STATUS, SVG_CANCEL, MEDIA_BEGIN, MEDIA_STATUS, MEDIA_CANCEL,
    LOTTIE_BEGIN, LOTTIE_STATUS, LOTTIE_CANCEL, MAX_LOTTIE_FRAMES, LOTTIE_REASONS, RIVE_BEGIN, RIVE_STATUS, RIVE_CANCEL, MAX_RIVE_FRAMES,
    RIVE_REASONS,
  }, own));
}));
