/* Selection-only native header cells. Persistent drawings, timing and history stay native.
 * The existing _sel.frames remains the sole cell-selection owner; captures and
 * unfinished arrays are transient and never feed commands before publication. */
(function(root,factory){
  var api=factory();if(typeof module==='object'&&module.exports)module.exports=api;
  else root.NemoNativeFrameCellSelection=api;
}(typeof globalThis==='object'?globalThis:this,function(){
  'use strict';
  var works=new WeakMap(),pins=['instanceId','documentId','lifecycleGeneration','contentRevision','documentSnapshotId'],CHUNK=1024;
  function same(a,b){return !!a&&!!b&&pins.every(function(k){return a[k]===b[k];});}
  // #2256: an ENTERED component carries its own {contextId, totalFrames, layers} on the session pins (native-component-cell-selection.js); the scene view has no contextId.
  function inside(info){return !!info&&typeof info.contextId==='string'&&info.contextId.length>0;}
  function held(root,info){return (root.state.activeSymbolId||null)===(inside(info)?info.contextId:null);}
  function sameView(a,b){return same(a,b)&&a.contextId===b.contextId&&a.totalFrames===b.totalFrames;}
  function rows(root,info){
    var selected=root._layerSel;
    if(!Array.isArray(selected)||!selected.length||new Set(selected).size!==selected.length||
       !selected.every(function(i){return Number.isSafeInteger(i)&&i>=0&&i<info.layers.length;}))return null;
    return selected.map(function(i){return [i,info.layers[i].layerUid];});
  }
  // `soft`: a presentation hidden ONLY by the native queue (queue-pending) is "cannot prove it right now", not "changed" (#2372). A gesture already under way
  // survives that window ({unproven:true}); a press, a dialog commit or any other caller stays strict and gets null.
  function presented(root,ports,info,soft){
    try{
      if(typeof ports.frameEditPending!=='function'||ports.frameEditPending()!==false)return null;
      // A component has no presented-scene lease (the viewport presents its own context): the proof is the owner pins plus the context controller's projection of that very component.
      if(inside(info)){var own=ports.currentSession();
        return own&&own.isActive()&&same(own.info(),info)&&held(root,info)&&ports.projectionReady(info)===true?{session:own,shown:'component:'+info.contextId}:null;}
      var session=ports.currentSession(),why,shown=session&&session.readPresentedObjectSession(function(c){why=c;});
      if(session&&!shown&&soft&&why==='queue-pending'&&session.isActive()&&same(session.info(),info)&&ports.projectionReady(info)===true)
        return {session:session,shown:null,unproven:true};
      return session&&session.isActive()&&same(session.info(),info)&&ports.projectionReady(info)===true&&
        shown&&shown.available===true&&same(shown,info)&&same(shown.presentation,info)&&
        shown.presentation.owner==='native'&&shown.presentation.status==='presented'&&
        shown.presentation.frame===root.state.currentFrame?{session:session,shown:shown.presentation}:null;
    }catch(_){return null;}
  }
  function connected(root,w){var header=root.document.getElementById('frame-hdr');return works.get(root)===w&&!!header&&
    w.node&&w.node.parentNode===w.caption&&header.contains(w.caption);}
  function cellsEqual(cells,values){return Array.isArray(cells)&&cells.length===values.length&&
    cells.every(function(cell,i){return cell&&cell.layer===values[i][0]&&cell.frame===values[i][1];});}
  function sourceCurrent(root,w,c,soft){
    var p=presented(root,w.ports,c.info,soft),selection=rows(root,c.info);
    return connected(root,w)&&p&&p.session===c.session&&(p.unproven||p.shown===c.presentation)&&
      sameView(w.info,c.info)&&root.FC===c.fc&&root.state.currentFrame===c.frame&&root.state.appMode===c.mode&&
      held(root,c.info)&&root.state.activeCompositionId==null&&root._sel===c.selection&&
      root._sel.frames===c.frames&&cellsEqual(root._sel.frames,c.cells)&&JSON.stringify(selection)===c.rows&&
      w.node.getBoundingClientRect().left===c.left;
  }
  function current(root,w,c){return w.capture===c&&sourceCurrent(root,w,c,true);}
  function status(w,text){w.status.textContent=text;w.status.hidden=!text;w.node.setAttribute('aria-busy',text?'true':'false');}
  function pending(root){var w=works.get(root);return !!(w&&(w.capture||w.dialog));}
  function cycle(root,w){
    var button=root.document.getElementById('btn-cycle');
    if(w.cycle&&(!(w.capture||w.dialog)||w.cycle.node!==button)){
      w.cycle.node.disabled=w.cycle.disabled;w.cycle.node.title=w.cycle.title;w.cycle=null;
    }
    if((w.capture||w.dialog)&&button){if(!w.cycle)w.cycle={node:button,disabled:button.disabled,title:button.title};
      button.disabled=true;button.title=word('Finish or cancel the frame selection first');}
  }
  // A sentence is its own SM.t key (i18n-native.js); `fallback` is the English of an i18n.js key (btnCancel).
  function word(s,fallback){try{var sm=typeof globalThis==='object'&&globalThis.SM,v=sm&&typeof sm.t==='function'?sm.t(s):null;return typeof v==='string'&&v&&v!==s?v:(fallback||s);}catch(_){return fallback||s;}}
  function mode(w,on){w.enabled=on;if(w.button){w.button.textContent=word(on?'Done selecting':'Select frames');w.button.setAttribute('aria-pressed',String(on));}}
  // The strip and its button are built once and reused across frame ticks (mount's frameOnly path), so a language switch would leave every
  // label in the language it was built in. SM.afterI18n is the runtime's refresh list; the same words are rewritten there.
  function relabel(root,w){
    if(works.get(root)!==w||!w.button)return;
    w.button.textContent=word(w.enabled?'Done selecting':'Select frames');
    w.button.title=word('Select frame cells for the selected layer bounds; normal ruler clicks move the playhead');
    cycle(root,w);paintSelection(root,w);
  }
  function watchLanguage(root,w){
    var list=typeof SM==='object'&&SM?SM.afterI18n:null;
    if(!Array.isArray(list))return;
    w.language=function(){relabel(root,w);};list.push(w.language);
  }
  function unwatchLanguage(w){
    var list=typeof SM==='object'&&SM?SM.afterI18n:null,at=Array.isArray(list)&&w.language?list.indexOf(w.language):-1;
    if(at>=0)list.splice(at,1);w.language=null;
  }
  function dismiss(root,w){var d=w.dialog;if(!d)return;w.dialog=null;d.done=true;
    if(d.overlay.parentNode)d.overlay.parentNode.removeChild(d.overlay);cycle(root,w);}
  function cancel(root,exit){var w=works.get(root);if(!w)return;if(w.gate)w.gate.cancel();w.capture=null;if(exit)mode(w,false);
    dismiss(root,w);
    cycle(root,w);
    if(w.timer!==null){(root.clearTimeout||clearTimeout)(w.timer);w.timer=null;}
    if(w.node){status(w,'');paint(root,w);}}
  function retire(root){var w=works.get(root);if(!w)return;cancel(root,true);
    w.listeners.forEach(function(v){v[0].removeEventListener(v[1],v[2],v[3]);});unwatchLanguage(w);works.delete(root);}
  function interval(c){return {from:Math.min(c.start,c.end),to:Math.max(c.start,c.end)};}
  function selected(root,w){
    var cells=root._sel&&root._sel.frames;
    if(!Array.isArray(cells)||!cells.length)return null;
    var from=Infinity,to=-1;
    cells.forEach(function(c){if(c&&Number.isSafeInteger(c.frame)&&c.frame>=0&&c.frame<w.info.totalFrames){from=Math.min(from,c.frame);to=Math.max(to,c.frame);}});
    return to<0?null:{from:from,to:to};
  }
  function paint(root,w){
    var fc=root.FC;
    if(!Number.isFinite(fc)||fc<=0)return;
    paintSelection(root,w);paintLabels(root,w);
  }
  function paintSelection(root,w){
    var range=w.capture?interval(w.capture):selected(root,w),fc=root.FC;
    if(!Number.isFinite(fc)||fc<=0)return;
    w.highlight.hidden=!range;
    if(range){w.highlight.style.left=(range.from*fc)+'px';w.highlight.style.width=((range.to-range.from+1)*fc)+'px';}
    var label=w.enabled?word('Frame selection mode: click starts a fresh range; drag selects; Shift-click extends; Escape cancels'):
      word('Normal ruler mode: click or drag scrubs. Use Select frames for frame selection');
    if(range)label=word('Selected frames {from} through {to} for selected layer bounds.').replace('{from}',range.from+1).replace('{to}',range.to+1)+' '+label;
    w.node.setAttribute('aria-label',label);w.node.title=label;
  }
  function paintLabels(root,w){
    var fc=root.FC;w.labels.replaceChildren();
    var wrap=root.document.getElementById('fg-wrap'),first=Math.max(0,Math.floor((wrap&&wrap.scrollLeft||0)/fc));
    var width=wrap&&wrap.clientWidth||w.node.getBoundingClientRect().width;
    var last=Math.min(w.info.totalFrames-1,first+Math.ceil(width/fc));
    // The baseline ruler cell (.fhc with its .tick/.tickMaj/.sec graduations, style.css): a number where it fits, "Ns" on each second.
    var fps=w.info.fps,step=fc>=28?1:fc>=12?2:fc>=6?5:10;
    for(var frame=first;frame<=last;frame++){
      var cell=root.document.createElement('span'),sec=frame>0&&Number.isSafeInteger(fps)&&fps>0&&frame%fps===0;
      cell.textContent=sec?(frame/fps)+'s':(frame+1)%step===0?String(frame+1):'';cell.dataset.frame=String(frame);
      cell.className='native-frame-selection-cell fhc tick'+((frame+1)%5===0?' tickMaj':'')+(sec?' sec':'');
      Object.assign(cell.style,{position:'absolute',left:(frame*fc)+'px',width:fc+'px',height:'20px',pointerEvents:'none'});
      w.labels.appendChild(cell);
    }
  }
  function point(c,event,clamp){
    if(!Number.isFinite(event.clientX))return null;
    var frame=Math.floor((event.clientX-c.left)/c.fc);
    return clamp?Math.max(0,Math.min(c.info.totalFrames-1,frame)):
      frame>=0&&frame<c.info.totalFrames?frame:null;
  }
  function down(root,w,event){
    // The ordinary #frame-hdr bubble handler remains the ruler scrub owner.
    if(works.get(root)!==w||event.button!==0||!w.enabled||w.dialog)return;
    event.preventDefault();event.stopPropagation();cancel(root);
    var p=presented(root,w.ports,w.info),chosen=rows(root,w.info),selection=root._sel;
    if(!p||!connected(root,w)||!chosen||!selection||!Array.isArray(selection.frames)||
       !selection.frames.every(function(v){return v&&Number.isSafeInteger(v.layer)&&v.layer>=0&&v.layer<w.info.layers.length&&
         Number.isSafeInteger(v.frame)&&v.frame>=0&&v.frame<w.info.totalFrames;})||
       !Number.isFinite(root.FC)||root.FC<=0||!Number.isFinite(root.FC*w.info.totalFrames)||
       !held(root,w.info)||root.state.activeCompositionId!=null)return;
    var c={info:Object.assign({},w.info),session:p.session,presentation:p.shown,fc:root.FC,
      left:w.node.getBoundingClientRect().left,frame:root.state.currentFrame,mode:root.state.appMode,
      selection:selection,frames:selection.frames,cells:selection.frames.map(function(v){return [v.layer,v.frame];}),
      rows:JSON.stringify(chosen),min:chosen[0][0],max:chosen[0][0]};
    chosen.forEach(function(v){c.min=Math.min(c.min,v[0]);c.max=Math.max(c.max,v[0]);});
    var frame=point(c,event,false);if(frame===null)return;
    var anchor=selection.frames.length?selection.frames[selection.frames.length-1].frame:frame;
    c.start=event.shiftKey&&Number.isSafeInteger(anchor)&&anchor>=0&&anchor<w.info.totalFrames?anchor:frame;
    c.end=frame;w.capture=c;cycle(root,w);if(typeof w.node.focus==='function')w.node.focus({preventScroll:true});paint(root,w);
  }
  function move(root,w,event){var c=w.capture;if(works.get(root)!==w||!c||c.build)return;
    if(!current(root,w,c)){cancel(root);return;}
    var frame=point(c,event,true);if(frame===null){cancel(root);return;}c.end=frame;paint(root,w);
  }
  function build(root,w,c){
    if(works.get(root)!==w)return;
    if(!current(root,w,c)){cancel(root);return;}
    var range=interval(c),span=range.to-range.from+1,count=(c.max-c.min+1)*span;
    // This is the intrinsic real-array bound, not a new Repeat/clipboard cap.
    if(!Number.isSafeInteger(count)||count>4294967295){cancel(root);return;}
    try{
      var stop=Math.min(count,c.build.length+CHUNK);
      for(var index=c.build.length;index<stop;index++)c.build.push({layer:c.min+Math.floor(index/span),frame:range.from+index%span});
    }catch(_){cancel(root);return;}
    if(c.build.length<count){
      status(w,'Building frame selection — Escape cancels');
      w.timer=(root.setTimeout||setTimeout)(function(){w.timer=null;build(root,w,c);},0);return;
    }
    if(!current(root,w,c)){cancel(root);return;}
    root._sel.frames=c.build;root._layerActiveExplicit=false;w.capture=null;cycle(root,w);status(w,'');paint(root,w);
    if(typeof root.updateStatusBarHelp==='function')root.updateStatusBarHelp();
  }
  function up(root,w,event){var c=w.capture;if(works.get(root)!==w||!c||c.build)return;
    if(!current(root,w,c)){cancel(root);return;}
    var frame=point(c,event,true);if(frame===null){cancel(root);return;}c.end=frame;c.build=[];build(root,w,c);
  }
  // #2372: a press that finds the presentation hidden by the native queue is held with the move / release that follow it and replayed once it is readable
  // (native-presentation-wait.js; only a press can start waiting, so move / release skip the gate unless one is held); a real change while waiting (frame, rows, selection, pin) drops it. Without the helper the events run straight through.
  function gesture(root,w){
    var Wait=root.NemoNativePresentationWait;
    function run(kind,e){if(kind==='down'){if(w.node&&w.node.parentNode===w.caption)down(root,w,e);}else if(kind==='move')move(root,w,e);else up(root,w,e);}
    function snap(){var s=w.ports.currentSession(),i=s&&s.info();return {node:w.node,fc:root.FC,frame:root.state.currentFrame,mode:root.state.appMode,rows:JSON.stringify(root._layerSel||null),
      sel:root._sel,pin:i?pins.map(function(k){return i[k];}).join('|'):''};}
    if(!Wait)return {handle:run,waiting:function(){return false;},cancel:function(){}};
    return Wait.gate(root,{handle:run,begins:function(kind,e){return kind==='down'&&works.get(root)===w&&w.enabled&&!w.dialog&&e.button===0;},
      read:function(f){var s=w.ports.currentSession();return s?s.readPresentedObjectSession(f):null;},snapshot:snap,
      holds:function(t){var n=works.get(root)===w&&snap();return !!n&&Object.keys(t).every(function(k){return n[k]===t[k];});},notice:'The canvas is still busy - try again.'});
  }
  function stripWidth(root,info){var wrap=root.document.getElementById('fg-wrap'),fc=root.FC;return Math.max(Number.isFinite(fc)&&fc>0?info.totalFrames*fc:0,wrap&&wrap.clientWidth||0);}
  function mount(root,caption,info,ports){
    var w=works.get(root);
    // #2371: a playback or scrub tick (same revision, same geometry, no gesture) keeps the strip and its ruler cells; only the frame label and highlight move.
    if(w&&ports&&ports.frameOnly===true&&w.node&&w.frameLabel&&w.caption===caption&&sameView(w.info,info)&&!w.capture&&!w.dialog&&w.fc===root.FC&&w.width===stripWidth(root,info)){
      w.ports=ports;w.frameLabel.textContent=caption.textContent;caption.style.minWidth='100%';caption.replaceChildren(w.node);paintSelection(root,w);return true;
    }
    if(w){cancel(root);if(!same(w.info,info)||w.info.contextId!==info.contextId)mode(w,false);}
    else{
      w={capture:null,timer:null,listeners:[],enabled:false};works.set(root,w);
      function listen(target,name,callback,capture){target.addEventListener(name,callback,capture);w.listeners.push([target,name,callback,capture]);}
      w.gate=gesture(root,w);
      watchLanguage(root,w);
      listen(root.document,'mousemove',function(e){if(w.gate.waiting())w.gate.handle('move',e);else move(root,w,e);});
      listen(root.document,'mouseup',function(e){if(w.gate.waiting())w.gate.handle('up',e);else up(root,w,e);});
      listen(root.document,'keydown',function(e){if(e.key==='Escape'&&(w.capture||w.enabled||w.dialog)){e.preventDefault();e.stopPropagation();cancel(root,true);}},true);
      listen(root.document,'visibilitychange',function(){if(root.document.hidden)cancel(root,true);});
      if(root.addEventListener){listen(root,'blur',function(){cancel(root,true);});listen(root,'pagehide',function(){retire(root);});}
      var wrap=root.document.getElementById('fg-wrap');if(wrap)listen(wrap,'scroll',function(){if(w.capture)cancel(root);else paint(root,w);});
    }
    w.caption=caption;w.info=info;w.ports=ports;
    var captionText=caption.textContent,fc=root.FC,node=root.document.createElement('div'),labels=root.document.createElement('div');
    var highlight=root.document.createElement('div'),pending=root.document.createElement('span');
    node.className='native-frame-selection-strip';node.setAttribute('role','group');node.tabIndex=0;
    var width=stripWidth(root,info);w.fc=fc;w.width=width;
    caption.style.minWidth='100%';
    Object.assign(node.style,{position:'relative',height:'20px',width:width+'px',
      minWidth:'100%',userSelect:'none'});
    Object.assign(highlight.style,{position:'absolute',top:'0',height:'20px',background:'rgba(63,107,245,.35)',pointerEvents:'none'});
    pending.setAttribute('role','status');Object.assign(pending.style,{position:'absolute',left:'0',top:'0',whiteSpace:'nowrap',background:'var(--panel2)',pointerEvents:'none'});
    w.node=node;w.labels=labels;w.highlight=highlight;w.status=pending;
    node.appendChild(highlight);node.appendChild(labels);node.appendChild(pending);caption.replaceChildren(node);
    var frameLabel=root.document.createElement('span');frameLabel.className='native-frame-selection-caption';frameLabel.textContent=captionText;
    node.appendChild(frameLabel);w.frameLabel=frameLabel;
    var button=root.document.createElement('button');button.type='button';button.className='native-frame-selection-mode';
    button.title=word('Select frame cells for the selected layer bounds; normal ruler clicks move the playhead');
    node.appendChild(button);w.button=button;mode(w,w.enabled);
    button.addEventListener('mousedown',function(e){if(works.get(root)===w&&w.node===node&&e.button===0){e.preventDefault();e.stopPropagation();}});
    button.addEventListener('click',function(e){if(works.get(root)!==w||w.node!==node)return;e.preventDefault();e.stopPropagation();
      if(!connected(root,w)||!presented(root,w.ports,w.info)||!rows(root,w.info))return;
      cancel(root);mode(w,!w.enabled);paint(root,w);});
    node.addEventListener('mousedown',function(e){if(w.node===node&&node.parentNode===caption)w.gate.handle('down',e);});
    node.addEventListener('blur',function(){if(works.get(root)===w&&w.node===node&&w.capture)cancel(root);});
    status(w,'');paint(root,w);return true;
  }
  function openRepeatDialog(root,accept,isCurrent){
    var w=works.get(root);try{
    var p=w&&presented(root,w.ports,w.info),chosen=w&&rows(root,w.info),s=root._sel;
    if(!w||!p||!connected(root,w)||w.capture||w.dialog||!chosen||!s||!Array.isArray(s.frames)||!s.frames.length||typeof accept!=='function'||typeof isCurrent!=='function'||isCurrent()!==true)return false;
    if(!Number.isFinite(root.FC)||root.FC<=0||!s.frames.every(function(v){return v&&Number.isSafeInteger(v.layer)&&v.layer>=0&&v.layer<w.info.layers.length&&
      Number.isSafeInteger(v.frame)&&v.frame>=0&&v.frame<w.info.totalFrames;}))return false;
    var d={info:Object.assign({},w.info),session:p.session,presentation:p.shown,fc:root.FC,left:w.node.getBoundingClientRect().left,
      frame:root.state.currentFrame,mode:root.state.appMode,selection:s,frames:s.frames,
      cells:s.frames.map(function(v){return [v.layer,v.frame];}),rows:JSON.stringify(chosen),done:false};
    var overlay=root.document.createElement('div'),form=root.document.createElement('form'),heading=root.document.createElement('h2');
    var label=root.document.createElement('label'),input=root.document.createElement('input'),repeat=root.document.createElement('button'),close=root.document.createElement('button');
    overlay.className='native-repeat-dialog-overlay';Object.assign(overlay.style,{position:'fixed',inset:'0',display:'flex',alignItems:'center',justifyContent:'center',background:'rgba(0,0,0,.4)',zIndex:'20000'});
    form.setAttribute('role','dialog');form.setAttribute('aria-modal','true');form.setAttribute('aria-label',word('Repeat selected frames'));
    Object.assign(form.style,{background:'var(--panel2)',color:'var(--text)',border:'1px solid var(--border2)',borderRadius:'8px',padding:'18px',display:'flex',gap:'12px',alignItems:'center',flexWrap:'wrap',maxWidth:'360px'});
    heading.textContent=word('Repeat selected frames');heading.style.width='100%';heading.style.fontSize='15px';
    label.textContent=word('Repetitions');label.setAttribute('for','native-repeat-count');input.id='native-repeat-count';input.type='text';input.inputMode='numeric';input.value='2';
    input.setAttribute('aria-label',word('Repetitions'));input.style.width='90px';repeat.type='submit';repeat.textContent=word('Repeat');close.type='button';close.textContent=word('btnCancel','Cancel');
    d.overlay=overlay;w.dialog=d;cycle(root,w);[heading,label,input,repeat,close].forEach(function(n){form.appendChild(n);});overlay.appendChild(form);root.document.body.appendChild(overlay);
    function commit(e){e.preventDefault();e.stopPropagation();if(d.done||works.get(root)!==w||w.dialog!==d)return;
      var valid=false;try{valid=sourceCurrent(root,w,d)&&!w.capture&&root.document.body.contains(overlay)&&isCurrent()===true;}catch(_){}
      if(!valid){dismiss(root,w);if(root.showToast)root.showToast('Repeat refused: the document or selection changed.');return;}
      var value=input.value;dismiss(root,w);try{Promise.resolve(accept(value)).catch(function(){if(root.showToast)root.showToast('Repeat was not confirmed.');});}
      catch(_){if(root.showToast)root.showToast('Repeat was not confirmed.');}
    }
    form.addEventListener('submit',commit);repeat.addEventListener('click',commit);
    close.addEventListener('click',function(e){e.preventDefault();e.stopPropagation();if(works.get(root)===w&&w.dialog===d)dismiss(root,w);});
    input.addEventListener('keydown',function(e){if(e.key==='Enter')commit(e);else if(e.key==='Escape'){e.preventDefault();e.stopPropagation();if(works.get(root)===w&&w.dialog===d)dismiss(root,w);}});
    overlay.addEventListener('click',function(e){if(e.target===overlay&&works.get(root)===w&&w.dialog===d)dismiss(root,w);});
    if(typeof input.focus==='function')input.focus();if(typeof input.select==='function')input.select();return true;
    }catch(_){if(w&&works.get(root)===w)dismiss(root,w);return false;}
  }
  return Object.freeze({mount:mount,retire:retire,isPending:pending,openRepeatDialog:openRepeatDialog});
}));
