/* Edit > Undo / Redo in the desktop menu bar run the app's own undo and redo (SM.undo / SM.redo: the native history on a native
 * project, the same route as Cmd+Z on the page and the History panel), except while a text field has focus, where the field keeps
 * its own text undo. The menu items are custom (src-tauri lib.rs) because the predefined ones sent the webview's text undo even after
 * the field lost focus, and the stale value then reached the document through the field's change event. */
(function(root,factory){
  var api=factory();
  if(typeof module==='object'&&module.exports)module.exports=api;
  else{root.NemoEditMenuHistory=api;if(root.document)api.install(root);}
}(typeof globalThis==='object'?globalThis:this,function(){
  'use strict';
  var UNDO_EVENT='menu-undo',REDO_EVENT='menu-redo',DEDUPE_MS=400;
  function chordKind(e){
    if(!e||!(e.metaKey||e.ctrlKey)||e.altKey)return null;
    var z=typeof e.key==='string'&&e.key.toLowerCase()==='z'||e.code==='KeyZ';
    return z?(e.shiftKey?'redo':'undo'):null;
  }
  // The same field rule as the page keydown (application/keyboard-arbiter.js), so the menu and Cmd+Z agree.
  function inField(root,target){
    var arbiter=root.NemoKeyboardArbiter;
    if(arbiter&&typeof arbiter.inField==='function')return arbiter.inField(target);
    return !!target&&(target.tagName==='INPUT'||target.tagName==='SELECT'||target.tagName==='TEXTAREA'||target.isContentEditable===true);
  }
  function install(root){
    var lastKey=null,lastKeyAt=-Infinity;
    // Seen in capture so no listener can hide it; whether the page handled it is read later, once the dispatch is over.
    if(typeof root.addEventListener==='function'){
      root.addEventListener('keydown',function(e){if(chordKind(e)){lastKey=e;lastKeyAt=Date.now();}},true);
    }
    function run(kind){
      if(kind!=='undo'&&kind!=='redo')return 'ignored';
      // A key press the page already turned into an app undo must not run a second time from the menu accelerator.
      if(lastKey&&lastKey.defaultPrevented&&chordKind(lastKey)===kind&&Date.now()-lastKeyAt<DEDUPE_MS){lastKey=null;return 'deduped';}
      var doc=root.document;
      if(doc&&inField(root,doc.activeElement)){
        try{if(typeof doc.execCommand==='function')doc.execCommand(kind);}catch(_){}
        return 'field';
      }
      var sm=root.SM;if(!sm||typeof sm[kind]!=='function')return 'unavailable';
      try{sm[kind]();}catch(_){return 'failed';}
      return 'app';
    }
    var tauri=root.__TAURI__;
    if(tauri&&tauri.event&&typeof tauri.event.listen==='function'){
      tauri.event.listen(UNDO_EVENT,function(){run('undo');});
      tauri.event.listen(REDO_EVENT,function(){run('redo');});
    }
    return Object.freeze({run:run});
  }
  return Object.freeze({install:install,chordKind:chordKind,UNDO_EVENT:UNDO_EVENT,REDO_EVENT:REDO_EVENT});
}));
