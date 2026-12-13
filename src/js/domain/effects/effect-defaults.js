// @ts-check
// The default parameter values a layer effect is created with: one table, read by the effects panel's adder
// (effects-panel.js defaultsArrFor) and by the native script API's Layer.addEffect, so a script and the panel can never
// create the same effect type with different starting values. Pure data; holds no document copy.
var NemoEffectDefaults = (function () {
  'use strict';

  var TABLE = {
    blur: [8, 0, 0, 0], colorAdjust: [0, 0, 0, 0], vignette: [0.5, 0.4, 0, 0], glow: [16, 0, 0, 0],
    hqBloom: [0.55, 28, 1.4, 0.25],
    sepia: [0, 0, 0, 0], invert: [0, 0, 0, 0], grayscale: [0, 0, 0, 0], posterize: [6, 0, 0, 0],
    pixelate: [16, 0, 0, 0], chromaticAberration: [4, 0, 0, 0], scanlines: [240, 0.5, 0, 0],
    grain: [0.08, 0, 0, 0], sharpen: [0.5, 0, 0, 0], edgeDetect: [4, 0, 0, 0],
    threshold: [0.5, 0.08, 0, 0], halftone: [10, 0.9, 0, 0], contourBrut: [3, 0.4, 0, 0.9],
    // groundShadow default was [0, 0.75, 1, 0.5] — at ground=75%/length=1 the
    // shader's inverse-mapped source row only reaches sy≈ground-(1-ground)
    // ≈49.7% of canvas height, right at the edge of most centered shapes'
    // own bottom edge: the shadow existed but was a near-invisible sliver
    // (root cause of "l'effet ombre au sol ne marche pas j'ai l'impression").
    // Lower ground + shorter length reach much further up the source
    // regardless of exact shape position, so the effect is visible the
    // moment it's added instead of requiring manual tuning to find it.
    groundShadow: [0, 0.62, 0.6, 0.65],
  };
  var PAD = [0, 0, 0, 0, 0, 0, 0, 0];

  // 8 slots (2026-08, "possibilité de sortir plus de paramètres
  // d'effets" — params struct grew from p1..p4 to p1..p8, engine.rs). A
  // built-in effect's own TABLE entries are still only ever
  // 4 long — concat+slice pads them out the same way it already padded a
  // shorter custom-effect params list, so a p1..p8 slot index never
  // reads past the end of either kind of array.
  // `custom` is the custom effect's definition ({params:[{defaultValue, min}]}) or null for a built-in type.
  function forType(type, custom) {
    if (custom) return custom.params.map(function (p) { return p.defaultValue !== undefined ? p.defaultValue : p.min; }).concat(PAD).slice(0, 8);
    return (Object.prototype.hasOwnProperty.call(TABLE, type) ? TABLE[type] : [0, 0, 0, 0]).concat(PAD).slice(0, 8);
  }

  return Object.freeze({ forType: forType, builtIns: function () { return Object.keys(TABLE); } });
}());
if (typeof module === 'object' && module.exports) module.exports = NemoEffectDefaults;
