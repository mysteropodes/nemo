/* The batch steps of a native Select style edit (#2372, SEL-STYLE / SEL-STYLE2). Pure: it reads the selected presented paths (and, for Smooth,
 * a fresh read of their geometry) and names what the engine must do, it writes nothing. A `restyle` step per selected item carries only the
 * members that item takes, by the baseline rule (1065e9d8 timeline.js setters over `selectedPaths`):
 * - an image or a text block takes a colour and an opacity;
 * - a pressure ribbon is inked by its fill, so a stroke colour (or the stroke switch) is its ink, the fill switch and the plain stroke details
 *   (cap, join, miter, dash) do not reach it, and the paint order does;
 * - every other record takes the lot. A paint switch carries the colour it turns on with; an explicit colour of the same edit wins.
 * Smooth is geometry: the baseline re-simplified a plain path (Paper `simplify`) and a ribbon's centreline (`buildCenterSegmentsFromRawStroke`)
 * and the result goes out as the same `reshape` steps the sculpt sends. A brush preset is its own edit, as is a smooth. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeSelectionSteps = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var ITEMS = { raster: true, text: true };
  var COLOUR = ['fill', 'stroke', 'width', 'opacity'], DETAIL = ['cap', 'join', 'miter', 'dashOffset', 'strokeStyle'];
  var HEX = /^#(?:[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
  var CHOICES = { cap: ['butt', 'round', 'square'], join: ['miter', 'round', 'bevel'], paintOrder: ['fillFirst', 'strokeFirst'], strokeStyle: ['solid', 'dashed', 'dotted'], maskMode: ['add', 'subtract', 'intersect'] };
  // Every member a panel edit may name, and whether the edit stands alone (a preset and a smooth are not combined with other members).
  var MEMBERS = COLOUR.concat(['fillEnabled', 'strokeEnabled', 'fillWith', 'strokeWith', 'paintOrder', 'brushPreset', 'smooth', 'maskFeather', 'maskMode', 'unmask'], DETAIL);
  var ALONE = ['brushPreset', 'smooth', 'maskFeather', 'maskMode', 'unmask', 'fillGradient', 'strokeGradientAlongPath', 'strokeAlongFrom', 'strokeAlongTo'];
  // #2372 native-stroke-gradient-along: the stroke painted from one colour to another along the path (baseline data.strokeGradientAlongPath {from, to}).
  // The checkbox stores the panel's two colours or clears them (null); a swatch edit (strokeAlongFrom / strokeAlongTo) moves one end of a stored one.
  var ALONG_HEX = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
  function along(v) { return !!v && typeof v === 'object' && Object.keys(v).length === 2 && ALONG_HEX.test(v.from) && ALONG_HEX.test(v.to); }
  // #2372 native-fill-gradient: a stored two-stop gradient (the only one the engine admits), its stop colours #rrggbb[aa]; null is the flat fill.
  var finite = function (n) { return typeof n === 'number' && Number.isFinite(n); };
  var pair = function (a) { return Array.isArray(a) && a.length === 2 && a.every(finite); };
  function gradient(g) {
    return !!g && typeof g === 'object' && ['linear', 'radial'].indexOf(g.kind) >= 0 && pair(g.from) && pair(g.to) && Array.isArray(g.stops) && g.stops.length === 2 &&
      g.stops.every(function (t) { return t && finite(t.offset) && HEX.test(t.color); });
  }

  // The members of `style` that are well formed (a bad one is dropped by the caller as an invalid edit).
  function valid(style) {
    var out = {}, ok = true;
    MEMBERS.forEach(function (k) {
      var v = style && style[k];
      if (v === undefined || v === null) return;
      var good = ({ fill: HEX.test(v), stroke: HEX.test(v), fillWith: HEX.test(v), strokeWith: HEX.test(v), fillEnabled: typeof v === 'boolean', strokeEnabled: typeof v === 'boolean',
        width: typeof v === 'number' && v > 0 && v <= 10000, opacity: typeof v === 'number' && v >= 0 && v <= 1, miter: typeof v === 'number' && v >= 1 && v <= 1000,
        dashOffset: typeof v === 'number' && Math.abs(v) <= 1e6, smooth: typeof v === 'number' && v >= 0 && v <= 1000, maskFeather: typeof v === 'number' && v >= 0 && v <= 500, unmask: v === true,
        brushPreset: typeof v === 'string' && v.length > 0 && v.length <= 96 })[k];
      if (CHOICES[k]) good = CHOICES[k].indexOf(v) >= 0;
      if (good) out[k] = v; else ok = false;
    });
    if (style && style.fillGradient !== undefined) { if (style.fillGradient === null || gradient(style.fillGradient)) out.fillGradient = style.fillGradient; else ok = false; }
    if (style && style.strokeGradientAlongPath !== undefined) { if (style.strokeGradientAlongPath === null || along(style.strokeGradientAlongPath)) out.strokeGradientAlongPath = style.strokeGradientAlongPath; else ok = false; }
    ['strokeAlongFrom', 'strokeAlongTo'].forEach(function (k) { if (style && style[k] !== undefined) { if (ALONG_HEX.test(style[k])) out[k] = style[k]; else ok = false; } });
    return ok && Object.keys(out).length ? out : null;
  }
  // The member that makes the edit stand alone, or null.
  function alone(style) { return ALONE.filter(function (k) { return style[k] !== undefined; })[0] || null; }

  // The `restyle` style for one selected path, or null when the edit has nothing for it (the baseline skipped it).
  // `last` names the colour member written last in the edit ('fill' | 'stroke'): a ribbon is inked by one colour, so the later write wins.
  function styleFor(path, s, last) {
    var role = path.data.nativeRole, out = {}, copy = function (k) { if (s[k] !== undefined) out[k] = s[k]; };
    // A mask has the Mask panel's edits and nothing else, none of them paint: the layer's shared feather (SEL-MASK), its own mode and
    // "Remove as mask" (MASK-NATIVE-REST). Each is an edit of its own that reaches masks only.
    if (s.maskFeather !== undefined) return role === 'mask' ? { maskFeather: s.maskFeather } : null;
    if (s.maskMode !== undefined) return role === 'mask' ? { maskMode: s.maskMode } : null;
    if (s.unmask !== undefined) return role === 'mask' ? { unmask: true } : null;
    if (role === 'mask') return null;
    // A fill gradient is an edit of its own: a plain stroke or a dynamic shape takes it (a ribbon is inked by its fill, a brush texture, an image, a text block
    // and a mask have no gradient consumer), as the baseline's single-shape toggle did.
    if (s.fillGradient !== undefined) return (role === 'plain' || role === 'shape') && !path.data.nativeBrush && !path.data.nativeRibbon ? { fillGradient: s.fillGradient } : null;
    var alongEdit = alongFor(path, s, role);
    if (alongEdit !== undefined) return alongEdit;
    if (alone(s)) {
      // A preset restamps a plain stroke; a ribbon and an image are not eligible (the baseline filtered them out).
      return s.brushPreset !== undefined && role !== 'ribbon' && !ITEMS[role] ? { brushPreset: s.brushPreset } : null;
    }
    // An image has an opacity only; a text block a colour and its alpha.
    if (ITEMS[role]) { (role === 'text' ? ['fill', 'opacity'] : ['opacity']).forEach(copy); return Object.keys(out).length ? out : null; }
    COLOUR.forEach(copy);
    var ribbon = role === 'ribbon' || path.data.nativeRibbon === true;
    if (s.strokeEnabled !== undefined) {
      out.strokeEnabled = s.strokeEnabled;
      if (s.strokeEnabled) out.stroke = s.stroke !== undefined ? s.stroke : s.strokeWith;
    }
    if (!ribbon && s.fillEnabled !== undefined) {
      out.fillEnabled = s.fillEnabled;
      if (s.fillEnabled) out.fill = s.fill !== undefined ? s.fill : s.fillWith;
    }
    // A Stroke Style pick was the baseline's applyStrokeStyle, which ran only on a stroked path that is not a ribbon (isVectorBrush): its dash,
    // offset, miter and paint order reach nothing else. The record lists a stroke colour only while it has a real stroke.
    var pick = s.strokeStyle !== undefined && (ribbon || !(path.data.nativeStyle && path.data.nativeStyle.stroke) && s.strokeEnabled !== true);
    if (!pick) copy('paintOrder');
    if (ribbon) {
      // A ribbon's ink is its fill; of a fill and a stroke colour in one edit the later write wins (a swap writes the stroke after the fill).
      if (out.stroke !== undefined && out.fill !== undefined && last === 'fill') delete out.stroke;
      else if (out.stroke !== undefined) delete out.fill;
      delete out.fillEnabled;
    } else DETAIL.forEach(function (k) { if (!(pick && ['miter', 'dashOffset', 'strokeStyle'].indexOf(k) >= 0)) copy(k); });
    return Object.keys(out).length ? out : null;
  }
  // The stroke-gradient-along edit for one selected path: undefined when the edit is not one, else its restyle style or null (skipped). Like the fill
  // gradient, a plain stroke or a dynamic shape takes it (the engine refuses a mask, a ribbon, a bitmap brush and a dab). Turning it off, or moving one
  // end, reaches only a path that has one stored (baseline: the swatch handlers returned early on a path without one).
  function alongFor(path, s, role) {
    if (s.strokeGradientAlongPath === undefined && s.strokeAlongFrom === undefined && s.strokeAlongTo === undefined) return undefined;
    if (!((role === 'plain' || role === 'shape') && !path.data.nativeBrush && !path.data.nativeRibbon)) return null;
    var stored = path.data.nativeStyle && path.data.nativeStyle.strokeGradientAlongPath;
    if (s.strokeGradientAlongPath !== undefined) return s.strokeGradientAlongPath || stored ? { strokeGradientAlongPath: s.strokeGradientAlongPath } : null;
    if (!along(stored)) return null;
    return { strokeGradientAlongPath: { from: s.strokeAlongFrom !== undefined ? s.strokeAlongFrom : stored.from, to: s.strokeAlongTo !== undefined ? s.strokeAlongTo : stored.to } };
  }
  // Turning the gradient on over a selection whose only takers would be brush strokes (a pressure ribbon, a texture or a bitmap brush): the baseline
  // stored the tag on them and drew nothing (engine-bridge.js grades only an item with a stroke colour; a brush stroke is a filled shape). True when
  // no selected item takes the edit and at least one is such a brush stroke, so the caller can say why instead of nothing.
  function alongOnBrushOnly(paths, s) {
    if (!s || !s.strokeGradientAlongPath || !paths.length) return false;
    var brush = function (p) { return p.data.nativeRole === 'ribbon' || p.data.nativeRibbon === true || !!p.data.nativeBrush; };
    return paths.some(brush) && !paths.some(function (p) { return !!alongFor(p, s, p.data.nativeRole); });
  }
  // A colour as the panel and the engine compare it: lower case, the opaque alpha byte dropped (#rrggbbff is #rrggbb).
  function key(c) { var h = typeof c === 'string' ? c.toLowerCase() : ''; return /^#[0-9a-f]{8}$/.test(h) && h.slice(7) === 'ff' ? h.slice(0, 7) : h; }
  // A mask is a matte (its paint is never shown and the engine takes no paint edit on it) and an image has no paint colour at all (baseline: a Raster has no
  // fillColor / strokeColor): the Selected Colors panel neither lists their colours (coloursOf) nor recolours them (recolourSteps), by ONE rule.
  function paintless(path) { var role = path.data.nativeRole; return role === 'mask' || role === 'raster'; }
  // The colours one listed item shows the Selected Colors panel: its fill and (outside a ribbon, which is inked by its fill) its stroke; a mask or an image shows none.
  function coloursOf(path) {
    var st = path.data.nativeStyle || {}, role = path.data.nativeRole;
    if (paintless(path)) return [];
    return [key(st.fill)].concat(role === 'ribbon' || path.data.nativeRibbon === true ? [] : [key(st.stroke)]).filter(function (c) { return HEX.test(c); });
  }
  // Selected Colors panel recolour (baseline color-manager recolorColor): every fill or stroke of a selected item that equals `from` becomes `to`, alpha
  // byte included (the colour is the whole #rrggbb[aa]); an item with no match, a mask and an image get no step.
  function recolourSteps(paths, from, to) {
    return paths.map(function (p) {
      if (paintless(p)) return null;
      var st = p.data.nativeStyle || {}, m = {}, ribbon = p.data.nativeRole === 'ribbon' || p.data.nativeRibbon === true;
      if (key(st.fill) === from) m.fill = to;
      if (!ribbon && key(st.stroke) === from) m.stroke = to;
      var style = Object.keys(m).length ? styleFor(p, m, 'stroke') : null;
      return style && { restyle: { stableTarget: p.data.nativeStableTarget, style: style } };
    }).filter(Boolean);
  }
  function restyleSteps(paths, style, last) {
    return paths.map(function (p) {
      var st = styleFor(p, style, last);
      return st && { restyle: { stableTarget: p.data.nativeStableTarget, style: st } };
    }).filter(Boolean);
  }

  // The reshape steps that smooth `ids` by `amount` over a fresh read of their geometry (a ribbon with its centreline).
  async function smoothSteps(root, ids, layerIdx, amount) {
    var I = root.NemoSelectCanvasIntent, Point = root.Point || root.paper.Point, touched = [], wanted = new Set(ids);
    var fresh = await I.layerPaths(root, function (item) { return wanted.has(item.stableTarget.strokeId); }, true, layerIdx);
    if (!fresh) return null;
    fresh.paths.forEach(function (p) {
      var role = p.data.nativeRole, cs = p.data.centerSegments;
      if (ITEMS[role] || role === 'mask') return;
      if (p.data.isVectorBrush && cs && cs.length > 1) {
        var rebuilt = root.buildCenterSegmentsFromRawStroke(cs.map(function (s) { return new Point(s.point[0], s.point[1]); }), cs.map(function (s) { return s.width; }), amount);
        p.data.centerSegments = Array.prototype.slice.call(rebuilt).map(function (c) { return { point: c.point, handleIn: c.handleIn, handleOut: c.handleOut, width: c.width }; });
      } else if (role !== 'ribbon') p.simplify(amount);
      else return;
      touched.push(p);
    });
    return { layerUid: fresh.layerUid, frame: fresh.frame, steps: I.reshapeSteps(touched) };
  }
  return Object.freeze({ valid: valid, alone: alone, styleFor: styleFor, restyleSteps: restyleSteps, key: key, coloursOf: coloursOf, recolourSteps: recolourSteps, smoothSteps: smoothSteps,
    alongOnBrushOnly: alongOnBrushOnly });
}));
