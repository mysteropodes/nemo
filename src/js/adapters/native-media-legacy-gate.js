/* Media/audio controls that still belong to the legacy writers (#2359). On a native desktop document the audio-track
 * import (#btn-audio, its file input, the Motion menu entry that clicks it and the StoryBoard "Importer un son" file input), the linked/embedded switch and the
 * bulk "Convert media" button would write to the JavaScript state (state.audioTracks, state.mediaMode, the Paper
 * strokes) that the native document neither reads nor saves: the control looks done and the result is lost at the next
 * save or reopen. Until native owners exist for them these controls report "unavailable" and change nothing; a
 * document without native authority (blocksLegacy() not true) is not touched. Stateless: no document access. */
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else {
    root.NemoNativeMediaLegacyGate = api;
    if (root.document && typeof root.document.addEventListener === 'function') api.attach(root, root.document);
  }
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  const AUDIO = 'Audio tracks are not available right now.';
  const MEDIA = 'Linked and embedded media settings are not available right now.';
  const CLICKS = Object.freeze({
    'btn-audio': AUDIO, 'sb-sound-input': AUDIO,
    'btn-convert-media': MEDIA, 'btn-media-mode-embedded': MEDIA, 'btn-media-mode-linked': MEDIA,
  });
  const CHANGES = Object.freeze({ 'audio-file-input': AUDIO });
  function owned(root) {
    try { const c = root.NemoNativeOpacityCutover; return !!c && typeof c.blocksLegacy === 'function' && c.blocksLegacy() === true; }
    catch (_) { return false; }
  }
  function say(root, sentence) {
    if (typeof root.showToast !== 'function') return;
    const t = root.SM && typeof root.SM.t === 'function' ? root.SM.t(sentence) : sentence;
    root.showToast(typeof t === 'string' && t ? t : sentence);
  }
  function idOf(event, table) {
    for (let node = event && event.target; node && node.nodeType !== 9; node = node.parentNode || node.parentElement) {
      if (typeof node.id === 'string' && Object.prototype.hasOwnProperty.call(table, node.id)) return node.id;
    }
    return null;
  }
  function refuse(root, event, table) {
    const id = idOf(event, table);
    if (id === null || !owned(root)) return false;
    // Capture phase on the document: the legacy handler on the control never runs.
    event.preventDefault();
    event.stopImmediatePropagation();
    if (id === 'audio-file-input' && event.target) { try { event.target.value = ''; } catch (_) { /* a file input may refuse */ } }
    say(root, table[id]);
    return true;
  }
  function attach(root, doc) {
    const click = (event) => refuse(root, event, CLICKS), change = (event) => refuse(root, event, CHANGES);
    doc.addEventListener('click', click, true);
    doc.addEventListener('change', change, true);
    return () => { doc.removeEventListener('click', click, true); doc.removeEventListener('change', change, true); };
  }
  return Object.freeze({ AUDIO, MEDIA, attach, owned });
}));
