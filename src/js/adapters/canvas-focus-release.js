/* A press on the canvas takes the keyboard focus away from a panel field, as a press on any empty part of a page does. The canvas
 * tools (select-, shape-, draw-, pen-bridge and the native canvas controllers) cancel their pointerdown so the webview does not start a
 * text selection or a drag; in WebKit that also cancels the mousedown default that moves the focus, so the field typed into last stayed
 * focused while the user drew. Edit > Undo then took the field's text undo (the Frames value reverted and the new shape stayed).
 *
 * Seen in the window capture phase, before every document and canvas listener, so no tool can hide it. The blur is the browser's own:
 * a value typed but not yet committed fires the field's change event exactly once, as leaving the field by any other press would, and
 * a field already committed (Enter, an earlier blur) fires nothing. A press on a control inside the canvas area (the zoom field, a
 * floating panel's buttons or fields) or inside the focused field itself is left to the browser. */
(function(root,factory){
  var api=factory();
  if(typeof module==='object'&&module.exports)module.exports=api;
  else{root.NemoCanvasFocusRelease=api;if(root.document)api.install(root);}
}(typeof globalThis==='object'?globalThis:this,function(){
  'use strict';
  var AREA_IDS=['canvas-area','drawing-canvas'];
  var CONTROLS='input,textarea,select,button,label,a[href],[contenteditable],[tabindex]';
  function isField(el){
    return !!el&&(el.tagName==='INPUT'||el.tagName==='TEXTAREA'||el.tagName==='SELECT'||el.isContentEditable===true);
  }
  function canvasArea(doc,target){
    if(!doc||!target||typeof doc.getElementById!=='function')return null;
    for(var i=0;i<AREA_IDS.length;i++){
      var area=doc.getElementById(AREA_IDS[i]);
      if(area&&(area===target||typeof area.contains==='function'&&area.contains(target)))return area;
    }
    return null;
  }
  // The decision alone, so it can be read without a page: the field to blur for this press, or null.
  function fieldToRelease(doc,target){
    var active=doc&&doc.activeElement;
    if(!isField(active)||!canvasArea(doc,target))return null;
    if(active===target||typeof active.contains==='function'&&active.contains(target))return null;
    if(typeof target.closest==='function'&&target.closest(CONTROLS))return null;
    return active;
  }
  function install(root){
    var doc=root.document;
    function onDown(e){
      var field=fieldToRelease(doc,e&&e.target);
      if(field&&typeof field.blur==='function'){try{field.blur();}catch(_){/* a field removed mid-press has nothing to commit */}}
    }
    if(typeof root.addEventListener==='function')root.addEventListener('pointerdown',onDown,true);
    return Object.freeze({onDown:onDown});
  }
  return Object.freeze({install:install,fieldToRelease:fieldToRelease});
}));
