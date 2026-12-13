/* Native adapter sentences, leftovers: the project title/status "(not saved)", the props header "<tool> — Options" and its tool names,
 * and the native AE camera / Rive export refusals that the baseline wrote in French. Data only: no state, no document access.
 * Same contract as i18n-native-select.js: a sentence is its own SM.t key and English is the sentence itself, so a sentence listed
 * nowhere comes back unchanged. Loaded after i18n-native-select.js and before i18n-runtime.js; rows never replace one already there.
 * Fixture: tests/native-i18n-leftovers.test.cjs.
 */
(function (root) {
  'use strict';
  var TABLES = {
    fr: {
      "(not saved)": "(non enregistré)",
      "{tool} — Options": "{tool} — Options",
      "Rig": "Rig",
      "Draw": "Dessin",
      "Pen": "Plume",
      "Eraser": "Gomme",
      "Fill Brush": "Pinceau de remplissage",
      "Line": "Ligne",
      "Rectangle": "Rectangle",
      "Ellipse": "Ellipse",
      "Fill": "Pot de peinture",
      "No active camera layer — nothing to export.": "Aucun calque caméra actif — rien à exporter.",
      "After Effects camera export is not available for native projects yet.": "L’export de la caméra After Effects n’est pas encore disponible pour les projets natifs.",
      "Only available in the Nemo app (not in the browser preview).": "Disponible uniquement dans l’app Nemo (pas dans l’aperçu navigateur).",
      "Connecting to Rive Editor…": "Connexion à Rive Editor…",
      "Cannot reach Rive Editor (MCP on 127.0.0.1:9791). Open Rive Editor with its MCP server running, then try again. Detail: ": "Impossible de joindre Rive Editor (MCP sur 127.0.0.1:9791). Ouvrez Rive Editor avec son serveur MCP actif, puis réessayez. Détail : ",
    },
    ja: {
      "(not saved)": "（未保存）",
      "{tool} — Options": "{tool} — オプション",
      "Rig": "リグ",
      "Draw": "描画",
      "Pen": "ペン",
      "Eraser": "消しゴム",
      "Fill Brush": "塗りブラシ",
      "Line": "直線",
      "Rectangle": "長方形",
      "Ellipse": "楕円",
      "Fill": "塗りつぶし",
      "No active camera layer — nothing to export.": "有効なカメラレイヤーがありません — 書き出す内容がありません。",
      "After Effects camera export is not available for native projects yet.": "After Effectsカメラの書き出しはネイティブプロジェクトではまだ利用できません。",
      "Only available in the Nemo app (not in the browser preview).": "Nemoアプリでのみ利用できます（ブラウザプレビューでは利用できません）。",
      "Connecting to Rive Editor…": "Rive Editorに接続中…",
      "Cannot reach Rive Editor (MCP on 127.0.0.1:9791). Open Rive Editor with its MCP server running, then try again. Detail: ": "Rive Editorに接続できません（MCP 127.0.0.1:9791）。MCPサーバーを有効にしてRive Editorを開き、もう一度お試しください。詳細：",
    },
    es: {
      "(not saved)": "(sin guardar)",
      "{tool} — Options": "{tool} — Opciones",
      "Rig": "Rig",
      "Draw": "Dibujo",
      "Pen": "Pluma",
      "Eraser": "Borrador",
      "Fill Brush": "Pincel de relleno",
      "Line": "Línea",
      "Rectangle": "Rectángulo",
      "Ellipse": "Elipse",
      "Fill": "Relleno",
      "No active camera layer — nothing to export.": "No hay ninguna capa de cámara activa: nada que exportar.",
      "After Effects camera export is not available for native projects yet.": "La exportación de la cámara de After Effects aún no está disponible para los proyectos nativos.",
      "Only available in the Nemo app (not in the browser preview).": "Solo disponible en la app Nemo (no en la vista previa del navegador).",
      "Connecting to Rive Editor…": "Conectando con Rive Editor…",
      "Cannot reach Rive Editor (MCP on 127.0.0.1:9791). Open Rive Editor with its MCP server running, then try again. Detail: ": "No se puede conectar con Rive Editor (MCP en 127.0.0.1:9791). Abre Rive Editor con su servidor MCP activo y vuelve a intentarlo. Detalle: ",
    },
  };
  if (typeof module === 'object' && module.exports) { module.exports = TABLES; return; }
  var host = root.window || root, target = host.NemoI18nNative || (host.NemoI18nNative = {});
  Object.keys(TABLES).forEach(function (lang) {
    var add = TABLES[lang], table = target[lang] || (target[lang] = {});
    Object.keys(add).forEach(function (key) { if (!Object.prototype.hasOwnProperty.call(table, key)) table[key] = add[key]; });
  });
}(typeof globalThis === 'object' ? globalThis : this));
