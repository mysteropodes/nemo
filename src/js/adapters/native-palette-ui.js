/* Ordinary palette management consumes native readback; it owns only DOM and gestures. */
(function (root, factory) {
  var common = typeof module === 'object' && module.exports;
  var api = factory(common ? require('./native-palette-desktop.js') : root.NemoNativePaletteDesktop);
  if (common) module.exports = api;
  else { root.NemoNativePaletteUI = api; api.install(root); }
}(typeof globalThis === 'object' ? globalThis : this, function (Desktop) {
  'use strict';
  var installed = new WeakMap();
  function install(root) {
    if (installed.has(root)) return installed.get(root);
    var retired = false, loading = null, pending = false, drag = null, highlight = null, armed = false, source = null, replacing = false;
    var projectionEpoch = 0, refreshNeeded = false, busyStamp = null, failedRead = null;
    var identityKeys = ['instanceId', 'documentId', 'lifecycleGeneration', 'contentRevision', 'documentSnapshotId'];
    var document = root.document;
    function native() { return !!(root.__TAURI__ && root.__TAURI__.core); }
    // A user-visible sentence is its own SM.t key (i18n-native-ui.js). No table: English.
    function say(s){var v=null;try{v=root&&root.SM&&typeof root.SM.t==='function'?root.SM.t(s):null;}catch(_){v=null;}return typeof v==='string'&&v&&v!==s?v:s;}
    function current() { return root.NemoNativeObjectProject && root.NemoNativeObjectProject.desktop(root); }
    function available(session, info) {
      return native() && !retired && session === current() && !!root.NemoNativeObjectProjectFile &&
        root.NemoNativeObjectProjectFile.projectionReadyForUI(root, info) === true;
    }
    var model = Desktop.create({ currentSession: current, available: available, publish: function () { return true; } });
    function notice(message) {
      if (typeof root.showToast === 'function') root.showToast(message || 'Palette changes are not confirmed. Wait for synchronization before trying again.');
    }
    function busy() { return retired || pending || !!loading; }
    function identity() {
      try {
        var session = current(), info = session && session.info(), pin = {};
        if (!session || !info || !session.isActive()) return null;
        identityKeys.forEach(function (key) { pin[key] = info[key]; });
        return { session: session, info: info, pin: pin, epoch: projectionEpoch, ticket: session.readSubscriptionGeneration() };
      } catch (_) { return null; }
    }
    function changed(stamp, next) {
      return !stamp || stamp.session !== next.session || stamp.epoch !== next.epoch || stamp.ticket !== next.ticket ||
        identityKeys.some(function (key) { return stamp.pin[key] !== next.pin[key]; });
    }
    function sameReadOwner(stamp) {
      try {
        var next = identity();
        return !retired && !pending && !!next && !changed(stamp, next) && available(next.session, next.info);
      } catch (_) { return false; }
    }
    function readStamp() {
      var stamp = identity(), shown;
      if (!stamp || !available(stamp.session, stamp.info)) return null;
      shown = stamp.session.readPresentedObjectSession();
      var p = shown && shown.presentation;
      if (!p || p.owner !== 'native' || p.status !== 'presented' ||
          !identityKeys.every(function (key) { return shown[key] === stamp.pin[key] && p[key] === stamp.pin[key]; })) return null;
      stamp.presentation = p; return stamp;
    }
    function settled() {
      busyStamp = null;
      var refresh = refreshNeeded; refreshNeeded = false; render();
      if (refresh && !retired && !model.read()) presented();
    }
    function shown(origin) { return !busy() && !!origin && model.read() === origin; }
    function element(id) { return document.getElementById(id); }
    function button(parent, className, label) {
      var node = document.createElement('button');
      node.type = 'button'; node.className = className; node.title = label; parent.appendChild(node);
      return node;
    }
    function menu(event, items) {
      event.preventDefault();
      if (typeof root.showContextMenu === 'function') root.showContextMenu(event.clientX, event.clientY, items);
    }
    // #2372: an origin that is not shown only because a pending native command hides the presentation is waited out (model.readSettled), not refused.
    async function shownSoon(origin) { return shown(origin) || (!busy() && !!origin && await model.readSettled() === origin); }
    async function edit(action, origin) {
      if (!(await shownSoon(origin))) { notice(); return { status: 'unavailable' }; }
      busyStamp = identity(); pending = true; drag = null; armed = false; source = null; render();
      try {
        var result = await model.edit(action, origin);
        if (!['applied-presented', 'unchanged'].includes(result.status)) notice();
        return result;
      } catch (error) {
        notice(); return { status: 'unconfirmed', code: error && error.code || 'unavailable' };
      } finally { pending = false; settled(); }
    }
    function id() { return 'p' + Date.now().toString(36) + Math.floor(Math.random() * 1e4); }
    // #2372: a prompt's origin that is not shown only because a pending native command hides the presentation is waited out (model.readSettled, bounded) before the
    // prompt opens; a presentation that really changed (the sealed projection dropped, another value) or a queue that never frees refuses with ONE notice.
    function withOrigin(origin, run) {
      if (origin && shown(origin)) return run(origin);
      if (busy()) { notice(); return; }
      return model.readSettled().then(function (value) {
        if (!value || busy() || (origin && value !== origin)) { notice(); return; }
        return run(value);
      });
    }
    function create() {
      return withOrigin(model.read(), function (origin) {
        var name = root.prompt('Nom de la nouvelle palette :', 'Palette ' + (origin.palette.palettes.length + 1));
        if (name === null) return;
        return edit({ kind: 'create', id: id(), name: name.trim() || 'Palette' }, origin);
      });
    }
    function rename(summary, origin) {
      return withOrigin(origin, function (shownOrigin) {
        var name = root.prompt('Renommer la palette :', summary.name);
        if (name === null || !name.trim()) return;
        return edit({ kind: 'rename', ordinal: summary.ordinal, name: name.trim() }, shownOrigin);
      });
    }
    function duplicate(summary, origin) {
      return edit({ kind: 'duplicate', ordinal: summary.ordinal, id: id(), name: summary.name + ' copie' }, origin);
    }
    function remove(summary, origin) {
      return withOrigin(origin, function (shownOrigin) {
        if (shownOrigin.palette.palettes.length <= 1) { notice('Keep at least one palette.'); return; }
        return edit({ kind: 'remove', ordinal: summary.ordinal }, shownOrigin);
      });
    }
    function append(color) {
      var origin = model.read(), active = origin && origin.palette.active;
      if (!shown(origin) || !active) { notice(); return; }
      if (active.colors.some(function (item) { return item.color === color; })) {
        notice(root.SM && root.SM.t ? root.SM.t('toastAlreadyInPalette') : 'Color is already in this palette.'); return;
      }
      return edit({ kind: 'appendColor', ordinal: active.summary.ordinal, color: color }, origin);
    }
    // #2372 PAL-APPLY: a swatch paints through the app's own colour setters, which hand a Select / Direct Select selection to NemoNativeSelectionStyle (one
    // coalesced native restyle) and otherwise only set the tool defaults. Baseline: click = Fill (enabling it when off), Shift+click / "Stroke" = Stroke.
    // Shorthand hex (#abc) is widened so it takes the native path; anything else is refused. Never a legacy setter and never Paper.
    function paintable(hex) {
      var m = typeof hex === 'string' && /^#([0-9a-fA-F]{3,4})$/.exec(hex);
      if (m) hex = '#' + m[1].replace(/./g, '$&$&');
      return typeof hex === 'string' && /^#(?:[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(hex) ? hex : null;
    }
    function applyColor(origin, hex, kind) {
      var SM = root.SM, paint = paintable(hex);
      if (!shown(origin) || !paint || !SM) { notice(); return false; }
      if (kind === 'stroke') SM.setStrokeColor(paint);
      else {
        SM.setFillColor(paint);
        if (root.state && !root.state.fillEnabled && typeof SM.setFillEnabled === 'function') SM.setFillEnabled(true);
      }
      return true;
    }
    function swap() {
      var SM = root.SM;
      if (!shown(model.read()) || !SM || typeof SM.swapStrokeFill !== 'function') { notice(); return false; }
      SM.swapStrokeFill(); return true;
    }
    // #2372 PAL-REPLACE: "Replace in layer" (baseline palette-panel.js: arm Replace, click the SOURCE swatch, click the TARGET swatch). Scope "frame" (the active layer at
    // the current frame) is ONE native restyle batch (NemoNativeSelectionStyle.recolourLayer); "layer" (the active layer) and "selection" (the selected layers, else the
    // active one: baseline scopeLayers) span every stored frame as ONE native recolour (NemoNativeSelectionStyle.recolourLayers). Nothing here touches Paper or a legacy writer.
    function t(key, fallback) { var SM = root.SM, text = SM && typeof SM.t === 'function' ? SM.t(key) : null; return text && text !== key ? text : (fallback || key); }
    function scope() {
      var node = element('palette-replace-scope'), value = node && node.value;
      if (!value) try { value = root.localStorage.getItem('nemo-palette-replace-scope'); } catch (_) {}
      return value || 'frame';
    }
    function scopeLayers() {
      var st = root.state || {}, sel = Array.isArray(root._layerSel) && root._layerSel.length ? root._layerSel : [st.activeLayerIdx];
      return (scope() === 'selection' ? sel : [st.activeLayerIdx]).filter(function (i) { return Number.isInteger(i) && i >= 0; });
    }
    function disarm() { armed = false; source = null; render(); }
    function arm(from) {
      armed = true; source = from; render(); notice(from ? t('hsClickTargetColor') : t('hsPaletteReplaceHint')); return true;
    }
    function toggleReplace() {
      var origin = model.read();
      if (armed) { disarm(); return false; }
      if (!shown(origin) || !origin.palette.active) { notice(); return false; }
      return arm(null);
    }
    async function replaceColor(origin, from, to) {
      disarm();
      var Style = root.NemoNativeSelectionStyle;
      var across = scope() !== 'frame', method = across ? 'recolourLayers' : 'recolourLayer';
      if (!shown(origin) || !Style || typeof Style[method] !== 'function' || replacing) { notice(); return { status: 'unavailable' }; }
      replacing = true;
      try {
        var res = across ? await Style.recolourLayers(root, from, to, scopeLayers()) : await Style.recolourLayer(root, from, to);
        // Baseline toast: the count, and for the selected-layers scope how many layers it covered.
        if (res.status === 'applied' && res.count) notice(res.count + t('toastColorsReplacedSuffix', ' colour(s) replaced') + (scope() === 'selection' ? ' (' + res.layers + ' ' + t('paletteScopeLayersWord', 'layers') + ')' : ''));
        else if (res.status === 'nomatch') notice(t('toastColorNoMatchInScope', 'No match in the chosen scope'));
        return res;
      } catch (_) { notice('The colours could not be replaced.'); return { status: 'unavailable' }; } finally { replacing = false; }
    }
    function tabs(parent, origin) {
      var active = origin.palette.active;
      origin.palette.palettes.forEach(function (summary) {
        var selected = !!active && active.summary.ordinal === summary.ordinal;
        var node = button(parent, 'sym-tab' + (selected ? ' act' : ''), summary.name);
        node.textContent = summary.name; node.setAttribute('aria-pressed', String(selected));
        node.addEventListener('click', function () { if (!selected) edit({ kind: 'select', ordinal: summary.ordinal }, origin); });
        node.addEventListener('dblclick', function () { rename(summary, origin); });
        node.addEventListener('contextmenu', function (event) {
          menu(event, [
            { label: 'Renommer…', action: function () { rename(summary, origin); } },
            { label: 'Dupliquer', action: function () { duplicate(summary, origin); } },
            { sep: true },
            { label: 'Supprimer', disabled: origin.palette.palettes.length <= 1, action: function () { remove(summary, origin); } }
          ]);
        });
      });
    }
    function colors(parent, origin) {
      var active = origin.palette.active;
      if (!active) { parent.textContent = say('Select a palette, or create one.'); return; }
      active.colors.forEach(function (item) {
        var selected = typeof highlight === 'string' && highlight.toLowerCase() === item.color.toLowerCase();
        var node = button(parent, 'palette-swatch' + (armed && source === item.color ? ' armed' : '') + (selected ? ' sel-match' : ''), item.color);
        node.style.setProperty('--sw-color', item.color); node.setAttribute('aria-label', item.color);
        node.addEventListener('click', function (event) {
          if (!armed) { applyColor(origin, item.color, event && event.shiftKey ? 'stroke' : 'fill'); return; }
          if (source === null) { source = item.color; render(); return; }
          replaceColor(origin, source, item.color);
        });
        node.addEventListener('contextmenu', function (event) {
          menu(event, [
            { label: 'Utiliser comme Fill', action: function () { applyColor(origin, item.color, 'fill'); } },
            { label: 'Utiliser comme Stroke', action: function () { applyColor(origin, item.color, 'stroke'); } },
            { sep: true },
            { label: 'Remplacer dans le calque\u2026', disabled: !shown(origin), action: function () { arm(item.color); } },
            { sep: true },
            { label: 'Retirer de la palette', action: function () {
              edit({ kind: 'removeColor', ordinal: active.summary.ordinal, index: item.index }, origin);
            } }
          ]);
        });
        node.draggable = true;
        node.addEventListener('dragstart', function (event) {
          if (!shown(origin)) { event.preventDefault(); return; }
          drag = { origin: origin, ordinal: active.summary.ordinal, index: item.index };
          event.dataTransfer.effectAllowed = 'move';
        });
        node.addEventListener('dragover', function (event) { event.preventDefault(); event.dataTransfer.dropEffect = 'move'; });
        node.addEventListener('drop', function (event) {
          event.preventDefault(); var gesture = drag; drag = null;
          if (!gesture || gesture.origin !== origin || !shown(origin)) { notice(); return; }
          if (gesture.index !== item.index) edit({ kind: 'moveColor', ordinal: gesture.ordinal, from: gesture.index, to: item.index }, origin);
        });
        node.addEventListener('dragend', function () { drag = null; });
      });
    }
    function render(hex) {
      if (!native()) return;
      if (arguments.length) highlight = hex;
      var grid = element('palette-grid'), wrap = element('palette-tabs'), origin = model.read();
      var ready = shown(origin), active = ready && origin.palette.active;
      ['btn-palette-new', 'btn-palette-add-fill', 'btn-palette-add-stroke'].forEach(function (key) {
        var node = element(key); if (node) node.disabled = !ready || key !== 'btn-palette-new' && !active;
      });
      // Replace needs a shown palette with colours to pick; each of the three scopes has its native command.
      var replaceNode = element('btn-palette-replace'), scopeNode = element('palette-replace-scope');
      if (!ready && armed) { armed = false; source = null; }
      if (replaceNode) {
        replaceNode.disabled = !ready || !active; if (replaceNode.classList) replaceNode.classList.toggle('active', armed);
        if (!replaceNode.dataset.baseTitle) replaceNode.dataset.baseTitle = replaceNode.title;
        replaceNode.title = armed ? (source ? 'Remplacer : clique la couleur CIBLE' : 'Remplacer : clique la couleur SOURCE') : replaceNode.dataset.baseTitle;
      }
      if (scopeNode) {
        scopeNode.disabled = !ready;
        Array.prototype.forEach.call(scopeNode.options || [], function (option) { option.disabled = false; });
      }
      var swapNode = element('btn-palette-swap'); if (swapNode) swapNode.disabled = !ready;
      if (wrap) { wrap.textContent = ''; if (ready) tabs(wrap, origin); }
      if (grid) {
        grid.textContent = ''; grid.setAttribute('role', ready ? 'group' : 'status');
        if (ready) colors(grid, origin);
        else grid.textContent = pending || loading ? 'Synchronizing palettes…' : 'Palette editing is unavailable.';
      }
    }
    function presented() {
      if (!native() || retired) return Promise.resolve(null);
      if (pending || loading) {
        var next = identity();
        if (next && changed(busyStamp, next) && available(next.session, next.info)) refreshNeeded = true;
        return loading || Promise.resolve(null);
      }
      var stamp;
      try { stamp = readStamp(); } catch (_) {}
      // A different queued resource's public fence is not a fresh read attempt.
      if (!stamp) return Promise.resolve(null);
      var value = model.read(); if (value) return Promise.resolve(value);
      if (failedRead && sameReadOwner(failedRead) && failedRead.presentation === stamp.presentation) return Promise.resolve(null);
      failedRead = null; busyStamp = stamp;
      loading = model.refresh().then(function (value) {
        if (sameReadOwner(stamp)) failedRead = null;
        return value;
      }).catch(function () {
        try { if (sameReadOwner(stamp)) failedRead = stamp; } catch (_) {}
        return null;
      }).finally(function () { loading = null; settled(); });
      render(); return loading;
    }
    var controller = Object.freeze({ read: model.read, edit: edit, create: create, append: append, swap: swap, toggleReplace: toggleReplace, replaceColor: replaceColor, render: render,
      presented: presented, isPending: function () { return pending || !!loading; },
      willProject: function () { projectionEpoch++; failedRead = null; drag = null; armed = false; source = null; if (!pending) model.invalidate(); render(); },
      dispose: function () { retired = true; failedRead = null; refreshNeeded = false; drag = null; model.dispose(); render(); }
    });
    installed.set(root, controller); root.NemoNativePaletteController = controller;
    if (typeof root.addEventListener === 'function') root.addEventListener('pagehide', controller.dispose, { once: true });
    if (document && typeof document.addEventListener === 'function') document.addEventListener('keydown', function (event) { if (armed && event && event.key === 'Escape') disarm(); });
    render(); return controller;
  }
  return Object.freeze({ install: install });
}));
