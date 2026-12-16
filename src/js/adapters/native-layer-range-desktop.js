/* Native bar rows, one ordered gesture and the bar menu. Rust owns range/Motion/content/Arc/history. */
(function(root,factory){
  var api=factory();if(typeof module==='object'&&module.exports)module.exports=api;else root.NemoNativeLayerRangeDesktop=api;
}(typeof globalThis==='object'?globalThis:this,function(){
  'use strict';
  var works=new WeakMap(),pins=['instanceId','documentId','lifecycleGeneration','contentRevision','documentSnapshotId'];
  function same(a,b){return !!a&&!!b&&pins.every(function(k){return a[k]===b[k];});}
  function owner(a,b){return !!a&&!!b&&pins.slice(0,3).every(function(k){return a[k]===b[k];});}
  function freeze(v){if(v&&typeof v==='object'){Object.values(v).forEach(freeze);Object.freeze(v);}return v;}
  function notice(root,message){try{if(typeof root.showToast==='function')root.showToast(message||'Native layer range editing is unavailable.');}catch(_){}}
  function active(root){try{var s=root.NemoNativeObjectProject&&root.NemoNativeObjectProject.desktop(root),c=root.NemoNativeOpacityCutover;
    return !!(s&&(s.isActive()||s.blocksLegacy&&s.blocksLegacy())||c&&c.blocksLegacy&&c.blocksLegacy());}catch(_){return true;}}
  function session(root){return root.NemoNativeObjectProject&&root.NemoNativeObjectProject.desktop(root);}
  function ready(root,s,info){try{var p=s&&s.readPresentedObjectSession();return !!s&&s===session(root)&&s.isActive()&&
    root.NemoNativeObjectProjectFile.projectionReadyForUI(root,info)===true&&same(s.info(),info)&&p&&same(p,info)&&same(p.presentation,info)&&
    p.presentation.owner==='native'&&p.presentation.status==='presented'&&p.presentation.frame===root.state.currentFrame;}catch(_){return false;}}
  function signature(root,info){
    if(!root.state||!Array.isArray(root._layerSel)||!root._sel||!Array.isArray(root._sel.frames)||!Array.isArray(info.layers))return null;
    var frame=root.state.currentFrame,active=root.state.activeLayerIdx,count=info.layers.length;
    if(!Number.isInteger(frame)||frame<0||frame>=info.totalFrames||!Number.isInteger(active)||active<0||active>=count)return null;
    if(root._layerSel.some(function(i){return !Number.isInteger(i)||i<0||i>=count;}))return null;
    return JSON.stringify([frame,active,root._layerSel,root._sel.frames,root.state.activeSymbolId,root.state.activeCompositionId]);
  }
  function bars(root,info){
    var w=works.get(root),ui=w&&w.ports.barUi;if(!ui||typeof ui.getBarSelection!=='function')return null;
    var values=ui.getBarSelection(),seen=new Set();
    if(!Array.isArray(values))return null;
    return values.map(function(v){if(!v||!Number.isInteger(v.li)||!info.layers[v.li]||!['in','out','both'].includes(v.part)||seen.has(v.li))throw Error('Invalid bar selection');
      seen.add(v.li);return {layerUid:info.layers[v.li].layerUid,part:v.part};});
  }
  function selected(root,info){
    try{
      var w=works.get(root);if(!w||typeof w.ports.readLegacyMotionSelection!=='function')return null;
      var old=w.ports.readLegacyMotionSelection();if(!Array.isArray(old)||old.length)return null;
      var v=w&&typeof w.ports.readSelectedMotionKeys==='function'&&w.ports.readSelectedMotionKeys(info);
      if(!v||!same(v.pin,info)||v.frame!==root.state.currentFrame||!Array.isArray(v.keys)||typeof v.isCurrent!=='function'||v.isCurrent()!==true)return null;
      return v;
    }catch(_){return null;}
  }
  function isGestureCurrent(root,capture,info,after,queued,lease){
    try{
      var w=works.get(root),s=session(root);
      if(!w||w.capture!==capture||!capture.valid||s!==capture.session||!s.isActive()||!owner(info,capture.info)||
         info.contentRevision!==capture.info.contentRevision+(after?1:0)||(!after&&!same(info,capture.info))||
         signature(root,info)!==capture.ui||JSON.stringify(bars(root,info))!==capture.bars||root.FC!==capture.fc||
         root.state.activeSymbolId!=null||root.state.activeCompositionId!=null)return false;
      if(!after){
        if(queued){
          var origin=lease&&typeof lease.readPresentedObjectSession==='function'&&lease.readPresentedObjectSession();
          if(!origin||origin.available!==true||origin.kind!=='native-object'||!same(origin,capture.info)||!same(origin.presentation,capture.info)||
            origin.presentation!==capture.presentation||origin.presentation.owner!=='native'||origin.presentation.status!=='presented'||
            origin.presentation.frame!==root.state.currentFrame||capture.keySelectionCurrent(lease)!==true)return false;
        }else{if(capture.keyCurrent()!==true)return false;var keys=selected(root,info);if(!keys||JSON.stringify(keys)!==capture.keySignature)return false;}
      }
      return root.NemoNativeObjectProjectFile.projectionReadyForUI(root,info)===true;
    }catch(_){return false;}
  }
  // A correlated read projection, never another key-selection or document owner.
  function keyView(root,w){
    if(root.state.appMode!=='motion'||!w||!w.ports||typeof w.ports.readMotionKeyTimeline!=='function')return null;
    var value=w.ports.readMotionKeyTimeline(w.info);
    if(value===null)return null;
    if(!value||!same(value.pin,w.info)||value.frame!==root.state.currentFrame||!value.target||
       value.target.contextId!=='scene-root'||typeof value.target.layerUid!=='string'||typeof value.property!=='string'||!value.property||
       !Array.isArray(value.items)||typeof value.isCurrent!=='function'||typeof value.selectFrames!=='function'||value.isCurrent()!==true)throw Error('Native key projection unavailable');
    var previous=-Infinity;
    value.items.forEach(function(k){if(!k||!Number.isFinite(k.frame)||k.frame<=previous||typeof k.selected!=='boolean')throw Error('Invalid native key projection');previous=k.frame;});
    return value;
  }
  // #2377: the property key read with the Time Remap lanes of the video placements added (native-time-remap-keys.js).
  function keyViews(root,w){
    var real=propertyViews(root,w),Remap=root.NemoNativeTimeRemapKeys;
    return Remap&&root.state.appMode==='motion'?Remap.merge(root,w.info,real):real;
  }
  // The key route: the selected Time Remap keys when they are the selection, else the property key editor.
  function editRoute(root,w){
    var Remap=root.NemoNativeTimeRemapKeys,real=w.ports&&w.ports.editSelectedKeys;
    return typeof real!=='function'?real:Remap?Remap.route(root,real):real;
  }
  function propertyViews(root,w){
    var plural=w&&w.ports&&w.ports.readMotionKeyTimelines;
    if(typeof plural!=='function'){
      var one=keyView(root,w);if(!one)return null;
      return {pin:one.pin,frame:one.frame,viewGeneration:one.viewGeneration,tracks:[{target:one.target,property:one.property,items:one.items}],
        isCurrent:one.isCurrent,selectKeys:function(keys){return one.selectFrames(keys.map(function(k){return k.frame;}));}};
    }
    if(root.state.appMode!=='motion')return null;
    var value=plural(w.info);if(value===null)return null;
    if(!value||!same(value.pin,w.info)||value.frame!==root.state.currentFrame||!Array.isArray(value.tracks)||
       typeof value.isCurrent!=='function'||typeof value.selectKeys!=='function'||value.isCurrent()!==true)throw Error('Native key tracks unavailable');
    var seen=new Set();
    value.tracks.forEach(function(track){
      if(!track||!track.target||track.target.contextId!=='scene-root'||typeof track.target.layerUid!=='string'||typeof track.property!=='string'||!track.property||!Array.isArray(track.items))throw Error('Invalid native key track');
      var id=trackIdentity(track),previous=-Infinity;if(seen.has(id))throw Error('Duplicate native key track');seen.add(id);
      track.items.forEach(function(k){if(!k||!Number.isFinite(k.frame)||k.frame<=previous||typeof k.selected!=='boolean')throw Error('Invalid native key frames');previous=k.frame;});
    });
    return value;
  }
  function trackIdentity(track){return JSON.stringify([track.target.contextId,track.target.layerUid,Object.prototype.hasOwnProperty.call(track.target,'strokeId'),track.target.strokeId,track.property]);}
  function keyIdentity(value){return value&&JSON.stringify([pins.map(function(k){return value.pin[k];}),value.frame,value.viewGeneration,
    value.tracks.map(function(track){return [trackIdentity(track),track.items.map(function(k){return k.frame;})];})]);}
  function keyAddress(track,frame){return {target:{kind:'property',target:track.target,property:track.property},frame:frame};}
  function selectedAddresses(value){var keys=[];value.tracks.forEach(function(track){track.items.forEach(function(key){if(key.selected)keys.push(keyAddress(track,key.frame));});});return keys;}
  function clearKeys(w){(w.keyNodes||[]).concat(w.spanNodes||[],w.easeNodes||[]).forEach(function(n){if(n.parentNode)n.parentNode.removeChild(n);});w.keyNodes=[];w.spanNodes=[];w.easeNodes=[];w.keySig=null;if(w.box)w.box.remove();}
  function keyRows(root,w,layout){
    if(layout.length&&(!w.ports||typeof w.ports.setKeyTimelineRows!=='function'||w.ports.setKeyTimelineRows(layout,w.info)!==true))throw Error('Native property label rows unavailable');
    if(!layout.length&&w.ports&&typeof w.ports.setKeyTimelineRows==='function')w.ports.setKeyTimelineRows([],w.info);
    w.rows.forEach(function(row,i){var entry=layout.find(function(v){return v.layerUid===w.info.layers[i].layerUid;}),extra=entry?entry.labels.length:0;
      row.style.height=((1+extra)*24)+'px';var bar=row.querySelector('.layer-inout-bar');if(bar){bar.style.bottom=extra?'auto':'2px';bar.style.height=extra?'20px':'';}
    });
  }
  var MARKER_HEX=/^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/; // a layer marker's colour (#2354): null when it stored none
  // #2377: the frames a drag may snap to beyond the playhead, work area and composition markers (the baseline snapMotionFrame): every key track in the
  // key read (open drawers and Time Remap lanes), the markers of each layer ('Repère calque'), the keys of each layer's effect stack, the keys of every
  // layer's own property holders (the dragged keys left out) and the BPM beats while the grid is shown.
  function snapLists(range){
    var own=function(o,k){return Object.prototype.hasOwnProperty.call(o,k);},frames=function(k){return !own(range,k)||Array.isArray(range[k])&&range[k].length<=512&&range[k].every(function(f){return Number.isSafeInteger(f)&&f>=0;});};
    return (!own(range,'markers')||Array.isArray(range.markers)&&range.markers.length<=64&&range.markers.every(function(m){return !!m&&typeof m==='object'&&Number.isSafeInteger(m.frame)&&m.frame>=0&&
      Object.keys(m).every(function(k){return k==='frame'||k==='name'||k==='color';})&&(!own(m,'name')||typeof m.name==='string'&&Array.from(m.name).length>=1&&Array.from(m.name).length<=32)&&
      (!own(m,'color')||m.color===null||typeof m.color==='string'&&MARKER_HEX.test(m.color));}))&&frames('effectKeys')&&frames('keyFrames');
  }
  // The selected property keys of the key read per layer and frame: the keys a drag is moving, which must not be a snap target of themselves.
  function draggedKeys(v){
    var out=new Map();
    ((v&&v.tracks)||[]).forEach(function(t){if(t.remap)return;t.items.forEach(function(k){if(!k.selected)return;
      var m=out.get(t.target.layerUid)||new Map();m.set(k.frame,(m.get(k.frame)||0)+1);out.set(t.target.layerUid,m);});});
    return out;
  }
  // Baseline collectMotionSnapCandidates: state.bpmShow beats ('Temps BPM'), read from the native composition projection through SMBpm.
  function beatCandidates(root){
    try{
      var bpm=root.SMBpm,ctl=root.NemoNativeCompositionController,p=ctl&&typeof ctl.read==='function'?ctl.read():null,c=p&&p.composition;
      if(!bpm||typeof bpm.beatFrames!=='function'||!c||c.effectiveBpmShow!==true||!(c.effectiveBpm>0)||!(root.state.fps>0))return [];
      return bpm.beatFrames().map(function(b){return {frame:b.frame,label:'Temps BPM'};});
    }catch(_){return [];}
  }
  function snapView(root,w){
    var v=keyViews(root,w),extra=[],dragged=draggedKeys(v);
    w.rows.forEach(function(row,i){var r=row.nativeRange&&same(row.nativeRange.pin,w.info)?row.nativeRange.range:null;if(!r)return;
      (r.markers||[]).forEach(function(m){extra.push({frame:m.frame,label:m.name||'Repère calque'});});
      (r.effectKeys||[]).forEach(function(f){extra.push({frame:f,label:'Clé'});});
      var mine=dragged.get(w.info.layers[i].layerUid),skipped=new Map();
      (r.keyFrames||[]).forEach(function(f){var out=mine&&mine.get(f)||0,seen=skipped.get(f)||0;
        if(seen<out){skipped.set(f,seen+1);return;}extra.push({frame:f,label:'Clé'});});});
    beatCandidates(root).forEach(function(b){extra.push(b);});
    return v||extra.length?{tracks:v?v.tracks:[],extra:extra}:null;
  }
  function resetKeys(root,w){clearKeys(w);keyRows(root,w,[]);if(root.NemoNativeMotionTimelineRows)root.NemoNativeMotionTimelineRows.decorate(root,null);}
  // The key buttons depend on the key frames, selection, lanes and zoom, not on which frame is shown: a playback tick whose projection prints the same
  // signature keeps its buttons (#2371) and only swaps the live value their handlers read.
  function keySignature(root,w,fc,layout,positions){
    return JSON.stringify([fc,layout,positions.map(function(p){return [p.index,w.rows[p.index].hidden,trackIdentity(p.track),p.key.frame,p.key.selected,p.key.color||null,p.key.v||null,p.left,p.top];})]);
  }
  function refreshKeys(root){
    var w=works.get(root);if(!w)return;
    // #2371: the Curve editor redraws from the same key read once the timeline has repainted its keys.
    if(root.NemoNativeMotionGraph&&typeof root.NemoNativeMotionGraph.keysChanged==='function')root.NemoNativeMotionGraph.keysChanged(root);
    try{
      var live=w.node&&root.state.appMode==='motion'&&ready(root,session(root),w.info),value=live?keyViews(root,w):null,fc=root.FC;
      if(!value||!Number.isFinite(fc)||fc<=0){resetKeys(root,w);return;}
      var groups=new Map(),layout=[],positions=[];
      var Rows=root.NemoNativeMotionTimelineRows;
      value.tracks.forEach(function(track){if(Rows&&Rows.collapsed(root,track.target.layerUid))return; // a twirl closed in the timeline hides that layer's rows
        var index=w.info.layers.findIndex(function(l){return l.layerUid===track.target.layerUid;});if(index<0)throw Error('Foreign native key layer');
        var group=groups.get(index)||[];group.push(track);groups.set(index,group);
      });
      groups.forEach(function(tracks,index){
        // Cyrill 2026-12-16: a property key never sits on the layer row itself; every open track is its own labelled row under it, even alone,
        // after the open layer's links and Transform lines (native-motion-timeline-rows.js headLines).
        // An enabled expression adds its own line after its property (Rows.lanes): every lane comes from that one list.
        var label=function(t){return (t.target.strokeId===undefined?'':t.target.strokeId+' · ')+t.property;},lay=Rows&&typeof Rows.lanes==='function'?Rows.lanes(root,tracks,label):{labels:tracks.map(label),lane:function(t){return tracks.indexOf(t);}};
        if(tracks.length)layout.push({layerUid:w.info.layers[index].layerUid,labels:lay.labels});
        tracks.forEach(function(track){var lane=lay.lane(track);track.items.forEach(function(key){
          // Preflight ALL coordinates in ALL tracks before publishing labels or nodes.
          var left=(key.frame+0.5)*fc-4.5,top=(lane+1)*24+7;
          if(!Number.isFinite(left)||!Number.isFinite(top))throw Error('Native key coordinate overflow');
          positions.push({track:track,key:key,index:index,left:left,top:top});
        });});
      });
      var signature=keySignature(root,w,fc,layout,positions);
      if(w.keySig===signature&&w.keyNodes.every(function(n){return !!n.parentNode;})){w.keyValue=value;easeBoxes(root,w,value,fc);return;}
      resetKeys(root,w);keyRows(root,w,layout);w.keyValue=value;
      // #2377: the duration blocks and connector bars behind the keys, tinted like the keys (baseline motion.js trackRowHtml).
      if(root.NemoNativeMotionKeySpans){
        var byRow=new Map();positions.forEach(function(position){var list=byRow.get(position.index)||[];if(!list.some(function(e){return e.track===position.track;}))list.push({track:position.track,top:position.top});byRow.set(position.index,list);});
        byRow.forEach(function(entries,index){if(w.rows[index].hidden)return;
          w.spanNodes=w.spanNodes.concat(root.NemoNativeMotionKeySpans.draw(root.document,w.rows[index],entries,fc,function(event,track,a,b){pickSpan(root,w,event,track,a,b);}));});
      }
      positions.forEach(function(position){
        var track=position.track,key=position.key,row=w.rows[position.index];if(row.hidden)return;
        var node=root.document.createElement('button');node.type='button';node.className='motion-key layer-inout-key native-motion-property-key';
        Object.assign(node.style,{position:'absolute',left:position.left+'px',top:position.top+'px',padding:'0',cursor:'pointer',zIndex:'7'});
        node.dataset.frame=String(key.frame);node.dataset.keyTrack=trackIdentity(track);node.dataset.selected=String(key.selected);node.classList.toggle('sel',key.selected);
        if(key.color){node.classList.add('tinted');if(typeof node.style.setProperty==='function')node.style.setProperty('--key-color',key.color);else node.style['--key-color']=key.color;}
        node.setAttribute('aria-label',track.property+' key at frame '+String(key.frame));node.setAttribute('aria-pressed',String(key.selected));
        function choose(event){
          event.preventDefault();event.stopPropagation();if(event.button!==undefined&&event.button!==0)return;
          try{
            var live=w.keyValue;
            if(root.state.appMode!=='motion'||node.parentNode!==row||w.rows[position.index]!==row||root.FC!==fc||w.down||w.marquee||!ready(root,session(root),w.info)||!live||live.frame!==root.state.currentFrame||!live.isCurrent())throw Error('Stale native key selection');
            var modified=event.ctrlKey||event.metaKey||event.shiftKey;
            // A plain press on an already selected key keeps the group, so it can be dragged as one (baseline onDragMove).
            var keys=modified||key.selected?selectedAddresses(live):[],address=keyAddress(track,key.frame),id=JSON.stringify(address);
            var at=keys.findIndex(function(k){return JSON.stringify(k)===id;});if(at>=0&&(event.ctrlKey||event.metaKey))keys.splice(at,1);else if(at<0)keys.push(address);
            if(live.selectKeys(keys)!==true)throw Error('Native key selection refused');refreshKeys(root);
            if(!modified&&event.detail!==0)dragKeys(root,w,fc,event,node);
          }catch(_){notice(root,'Native key selection is unavailable or stale.');}
        }
        node.addEventListener('mousedown',choose);node.addEventListener('click',function(event){if(event.detail===0)choose(event);});
        node.addEventListener('contextmenu',function(event){keyMenu(root,w,track,key,event);});
        row.appendChild(node);w.keyNodes.push(node);
      });
      w.keySig=signature;
      boxUpdate(root,w);easeBoxes(root,w,value,fc);
    }catch(_){clearKeys(w);try{keyRows(root,w,[]);}catch(_){}notice(root,'Native key timeline coordinates are unavailable.');}
  }
  // A press on a connector selects its two end keys (baseline: "le trait est une cible") and moves the playhead to the first of them.
  function pickSpan(root,w,event,track,a,b){
    event.preventDefault();event.stopPropagation();if(event.button!==undefined&&event.button!==0)return;
    try{
      var live=w.keyValue;
      if(root.state.appMode!=='motion'||!live||live.frame!==root.state.currentFrame||!live.isCurrent())throw Error('Stale native key selection');
      if(live.selectKeys([keyAddress(track,a.frame),keyAddress(track,b.frame)])!==true)throw Error('Native key selection refused');
      refreshKeys(root);
      if(event.detail!==0)dragSpan(root,w,event,track,a,b);
      // Baseline motion.js: the press then moves the playhead to the connector's first key (goToFrame(keyA.frame)).
      if(a.frame!==root.state.currentFrame&&typeof root.goToFrame==='function'){
        var jump=root.goToFrame(a.frame);if(jump&&typeof jump.catch==='function')jump.catch(function(){notice(root,'The playhead could not move to the key.');});
      }
    }catch(_){notice(root,'Native key selection is unavailable or stale.');}
  }
  // #2377: dragging a connector moves its two end keys by one delta; Alt retimes the second key alone (baseline motion.js connector drag).
  function dragSpan(root,w,event,track,a,b){
    var gesture=root.NemoNativeMotionKeyGesture,drag=root.NemoNativeMotionConnectorDrag;
    if(!gesture||!drag||!w.ports||typeof w.ports.editSelectedKeys!=='function'||w.keyDrag)return;
    var id=trackIdentity(track);
    w.keyDrag=drag.start({gesture:gesture,doc:root.document,event:event,fc:root.FC,total:w.info.totalFrames,track:track,a:a,b:b,address:keyAddress,
      view:function(){try{return keyViews(root,w);}catch(_){return null;}},edit:editRoute(root,w),refresh:function(){refreshKeys(root);},
      nodes:function(frames){return (w.keyNodes||[]).filter(function(n){return n.dataset.keyTrack===id&&frames.indexOf(Number(n.dataset.frame))>=0;});},
      snap:{first:event.altKey?b.frame:a.frame,on:function(){try{return root.localStorage.getItem('nemo-motion-snap')!=='0';}catch(_){return true;}},
        frames:function(){try{return gesture.snapCandidates(root,snapView(root,w),w.info.totalFrames);}catch(_){return [];}}},
      onEnd:function(){w.keyDrag=null;}});
  }
  // #2524: dragging selected keys previews a shift and commits ONE native shift on release (baseline motion.js onDragMove/onDragUp).
  function dragKeys(root,w,fc,event,node){
    var gesture=root.NemoNativeMotionKeyGesture;if(!gesture||!w.ports||typeof w.ports.editSelectedKeys!=='function'||w.keyDrag)return;
    // Alt + drag of a selected key skews like the bottom edge of the selection box (baseline), when the keys sit on 2+ rows.
    if(event.altKey&&w.box&&w.box.update()){w.box.start(event,'bottom');return;}
    var snapFirst=Number(node&&node.dataset&&node.dataset.frame);
    w.keyDrag=gesture.beginDrag({doc:root.document,startX:event.clientX,fc:fc,total:w.info.totalFrames,edit:editRoute(root,w),
      nodes:function(){return (w.keyNodes||[]).filter(function(n){return n.dataset.selected==='true';});},
      snap:Number.isFinite(snapFirst)?{first:snapFirst,on:function(){try{return root.localStorage.getItem('nemo-motion-snap')!=='0';}catch(_){return true;}},
        frames:function(){try{return gesture.snapCandidates(root,snapView(root,w),w.info.totalFrames);}catch(_){return [];}}}:null,
      tracks:function(){try{var v=keyViews(root,w);return v&&v.tracks;}catch(_){return null;}},onEnd:function(){w.keyDrag=null;}});
  }
  // #2377: the selection box over keys on 2+ property rows. It reads the key buttons; every gesture ends in one native warp or shift.
  // Ease-influence boxes beside the selected key (baseline buildKeyEaseBox): checked on every key refresh, since a curve change keeps the signature.
  function easeBoxes(root,w,value,fc){if(root.NemoNativeMotionTimelineRows)root.NemoNativeMotionTimelineRows.decorate(root,value);var E=root.NemoNativeMotionKeyEaseBox,edit=editRoute(root,w);if(!E||typeof edit!=='function'){(w.easeNodes||[]).forEach(function(n){if(n.parentNode)n.parentNode.removeChild(n);});w.easeNodes=[];return;}
    w.easeNodes=E.draw({doc:root.document,nodes:w.keyNodes||[],tracks:value.tracks,identity:trackIdentity,fc:fc,edit:function(action){var again=function(){refreshKeys(root);};return Promise.resolve(edit(action)).then(again,again);}},w.easeNodes);}
  function boxUpdate(root,w){
    if(!root.NemoNativeMotionKeyBox||!w.ports||typeof w.ports.editSelectedKeys!=='function')return;
    if(!w.box)w.box=root.NemoNativeMotionKeyBox.attach({doc:root.document,host:root,
      nodes:function(){return (w.keyNodes||[]).filter(function(n){return n.parentNode&&!n.parentNode.hidden;}).map(function(n){return {node:n,id:n.dataset.keyTrack,frame:Number(n.dataset.frame),selected:n.dataset.selected==='true',rect:typeof n.getBoundingClientRect==='function'?n.getBoundingClientRect():null};});},
      view:function(){try{return keyViews(root,w);}catch(_){return null;}},fc:function(){return root.FC;},last:function(){return w.info.totalFrames-1;},
      rank:function(track){var id=trackIdentity(track),n=(w.keyNodes||[]).find(function(k){return k.dataset.keyTrack===id;}),r=n&&typeof n.getBoundingClientRect==='function'?n.getBoundingClientRect():null;return r?r.top:0;},
      edit:editRoute(root,w),toast:function(m){notice(root,m);}});
    w.box.update();
  }
  // The key menu acts on a selection read when it opened; a click after the selection changed commits nothing.
  function keyMenu(root,w,track,key,event){
    event.preventDefault();event.stopPropagation();
    try{
      var gesture=root.NemoNativeMotionKeyGesture,live=keyViews(root,w),edit=editRoute(root,w);
      if(!gesture||typeof root.showContextMenu!=='function'||typeof edit!=='function'||!live||!ready(root,session(root),w.info))throw Error('Native key menu unavailable');
      var address=keyAddress(track,key.frame);
      if(!key.selected){if(live.selectKeys([address])!==true)throw Error('Native key selection refused');refreshKeys(root);live=keyViews(root,w);}
      var opened=JSON.stringify(selectedAddresses(live));
      function same_(){var now=keyViews(root,w);return !!now&&JSON.stringify(selectedAddresses(now))===opened&&now.isCurrent()===true;}
      var ctx={view:live,remap:track.remap===true,hold:key.hold===true,showMenu:function(items){root.showContextMenu(event.clientX+8,event.clientY+8,items);},toast:function(m){notice(root,m);},refresh:function(){refreshKeys(root);},
        prompt:function(m,d){return typeof root.prompt==='function'?root.prompt(m,d):null;},
        edit:function(action){if(!same_()){notice(root,'Native key selection changed; open the key menu again.');return false;}return edit(action);},
        selectOnly:function(){if(!same_()||live.selectKeys([address])!==true)return false;var now=keyViews(root,w);opened=JSON.stringify(selectedAddresses(now));return true;}};
      root.showContextMenu(event.clientX,event.clientY,gesture.menuItems(root,ctx));
    }catch(_){notice(root,'Native key menu is unavailable or stale.');}
  }
  function marqueeKeys(root,w,m,x0,y0,x1,y1){
    var value=keyViews(root,w);
    if(keyIdentity(value)!==m.keyIdentity||m.keyView&&m.keyView.isCurrent()!==true)throw Error('Native key view changed');
    if(!value)return;
    var keys=[];
    (w.keyNodes||[]).forEach(function(node){
      if(!node.parentNode||node.parentNode.hidden)return;
      var b=node.getBoundingClientRect(),cx=b.left+b.width/2,cy=b.top+b.height/2;
      if(cx>=x0&&cx<=x1&&cy>=y0&&cy<=y1){var track=value.tracks.find(function(t){return trackIdentity(t)===node.dataset.keyTrack;});if(!track)throw Error('Foreign key node');keys.push(keyAddress(track,Number(node.dataset.frame)));}
    });
    if(value.selectKeys(keys)!==true)throw Error('Native key marquee refused');
    m.keyView=keyViews(root,w);if(keyIdentity(m.keyView)!==m.keyIdentity)throw Error('Native key marquee changed view');refreshKeys(root);
  }
  function cancel(root){var w=works.get(root);if(w&&w.keyDrag)w.keyDrag.cancel();if(w&&w.box)w.box.cancel();if(w&&w.marquee){var m=w.marquee;w.marquee=null;if(m.rect.parentNode)m.rect.parentNode.removeChild(m.rect);}if(w&&w.capture){w.capture.valid=false;w.capture=null;}if(w)w.down=false;}
  function retire(root){var w=works.get(root);if(!w)return;cancel(root);clearKeys(w);if(w.box){w.box.dispose();w.box=null;}try{keyRows(root,w,[]);}catch(_){}w.serial++;w.rows=[];if(w.node&&w.node.parentNode)w.node.parentNode.removeChild(w.node);w.node=null;w.grid=null;}
  function selection(root,w,li,part,event){
    var info=w.info,uid=info.layers[li].layerUid,values=bars(root,info)||[];
    if(event.metaKey||event.ctrlKey){var i=values.findIndex(function(v){return v.layerUid===uid;});if(i>=0)values.splice(i,1);else values.push({layerUid:uid,part:'both'});w.anchor=uid;}
    else if(event.shiftKey){var anchor=info.layers.findIndex(function(v){return v.layerUid===w.anchor;});if(anchor<0)anchor=li;values=[];
      for(var j=Math.min(anchor,li);j<=Math.max(anchor,li);j++)values.push({layerUid:info.layers[j].layerUid,part:'both'});}
    else values=[{layerUid:uid,part:part}];
    w.ports.barUi.setBarSelection(values.map(function(v){return {li:info.layers.findIndex(function(l){return l.layerUid===v.layerUid;}),part:v.part};}),li);
    return values;
  }
  // Animation 2D: the baseline row is frame cells, not a layer bar (origin/main timeline.js, #frame-grid mousedown: stopPlay, setActiveLayer, goToFrame(fi)).
  // A plain press on the row or the bar body there activates the layer and moves the playhead to the pressed frame through the native navigator;
  // it starts no range drag (dragging the body moved the layer's keys, which the baseline cells never do) and writes no document.
  function cellMode(root,part,event){return part==='both'&&root.state.appMode!=='motion'&&!(event.metaKey||event.ctrlKey||event.shiftKey);}
  function cellPress(root,li,row,event){
    var w=works.get(root),info=w&&w.info,box=row&&typeof row.getBoundingClientRect==='function'?row.getBoundingClientRect():null,fail='The playhead could not move to this frame.';
    if(!w||w.rows[li]!==row||!info||!info.layers[li]||!box||!Number.isFinite(box.left)||!Number.isFinite(event.clientX)||!Number.isFinite(root.FC)||root.FC<=0||
       w.down||w.marquee||w.capture||typeof root.goToFrame!=='function'){notice(root,fail);return true;}
    var frame=Math.max(0,Math.min(info.totalFrames-1,Math.floor((event.clientX-box.left)/root.FC)));
    try{
      if(root.state.playing&&typeof root.stopPlay==='function')root.stopPlay();
      if(li!==root.state.activeLayerIdx&&w.ports&&typeof w.ports.selectLayer==='function')w.ports.selectLayer(li,false,info.layers[li].layerUid,info);
      var jump=root.goToFrame(frame);if(jump&&typeof jump.catch==='function')jump.catch(function(){notice(root,fail);});
    }catch(_){notice(root,fail);}
    return true;
  }
  function down(root,li,row,part,event){
    if(event.button!==undefined&&event.button!==0)return true; // a right-click opens the bar menu; it starts no drag
    event.preventDefault();event.stopPropagation();
    if(root.state.appMode!=='motion')part='both'; // the baseline Animation 2D row has no trim handles: a handle press there is a cell press
    if(cellMode(root,part,event))return cellPress(root,li,row,event);
    var w=works.get(root),s=session(root),info=s&&s.info(),controller;
    try{controller=root.NemoNativeFrameEditDesktop.install(root);}catch(_){notice(root);return true;}
    if(!w||!w.barUiReady||w.rows[li]!==row||!ready(root,s,info)||!same(w.info,info)||controller.isPending()||w.down||w.marquee||
       !Number.isFinite(event.clientX)||!Number.isFinite(root.FC)||root.FC<=0||root.state.activeSymbolId!=null||root.state.activeCompositionId!=null){notice(root);return true;}
    if(event.metaKey||event.ctrlKey||event.shiftKey){
      selection(root,w,li,part,event);
      if(w.ports.selectLayer)w.ports.selectLayer(li,{mode:event.metaKey||event.ctrlKey?'toggle':'range'},info.layers[li].layerUid,info);
      return true;
    }
    var keys=selected(root,info),barSelection;
    try{barSelection=bars(root,info);}catch(_){}
    if(!keys||typeof keys.isSelectionCurrent!=='function'||!barSelection||!row.nativeRange||!same(row.nativeRange.pin,info)||!signature(root,info)){notice(root);return true;}
    if(barSelection.some(function(v){var index=info.layers.findIndex(function(l){return l.layerUid===v.layerUid;});return !w.rows[index]||!w.rows[index].nativeRange||!same(w.rows[index].nativeRange.pin,info);})){notice(root);return true;}
    var origin=s.readPresentedObjectSession();
    if(!origin||!same(origin,info)||!same(origin.presentation,info)||origin.presentation.frame!==root.state.currentFrame){notice(root);return true;}
    var capture={valid:true,session:s,info:info,presentation:origin.presentation,ui:signature(root,info),bars:JSON.stringify(barSelection),keySignature:JSON.stringify(keys),keyCurrent:keys.isCurrent,keySelectionCurrent:keys.isSelectionCurrent,
      fc:root.FC,startX:event.clientX,row:row,li:li,part:part,samples:[],alt:!!event.altKey};
    Object.defineProperty(capture,'isCurrent',{value:function(info,after,queued,lease){return isGestureCurrent(root,capture,info,after,queued,lease);}});
    capture.gesture=freeze({command:'object.layer.range.drag',contextId:'scene-root',layerUid:info.layers[li].layerUid,
      activeLayerUid:info.layers[root.state.activeLayerIdx].layerUid,part:part,barSelection:barSelection,frame:root.state.currentFrame,selectedKeys:keys.keys});
    w.capture=capture;w.down=true;return true;
  }
  function startMarquee(root,event){
    var w=works.get(root),s=session(root),info=s&&s.info();
    if(!w||!w.barUiReady||w.capture||w.marquee||root.state.activeSymbolId!=null||root.state.activeCompositionId!=null||!Number.isFinite(root.FC)||root.FC<=0||!ready(root,s,info)||!same(w.info,info)||!signature(root,info)||
      !Number.isFinite(event.clientX)||!Number.isFinite(event.clientY)||root.NemoNativeFrameEditDesktop.install(root).isPending()){notice(root);return true;}
    var keys;try{keys=keyViews(root,w);}catch(_){notice(root);return true;}
    var rect=root.document.createElement('div');rect.className='layer-inout-marquee-rect';root.document.body.appendChild(rect);
    w.marquee={rect:rect,x:event.clientX,y:event.clientY,info:info,ui:signature(root,info),fc:root.FC,moved:false,keyView:keys,keyIdentity:keyIdentity(keys)};return true;
  }
  function marquee(root,event,end){
    var w=works.get(root),m=w&&w.marquee;if(!m)return false;
    if(root.FC!==m.fc||!ready(root,session(root),m.info)||signature(root,m.info)!==m.ui||!Number.isFinite(event.clientX)||!Number.isFinite(event.clientY)){cancel(root);notice(root);return true;}
    if(!end){
      m.moved=m.moved||Math.abs(event.clientX-m.x)>3||Math.abs(event.clientY-m.y)>3;
      var x0=Math.min(m.x,event.clientX),x1=Math.max(m.x,event.clientX),y0=Math.min(m.y,event.clientY),y1=Math.max(m.y,event.clientY);
      Object.assign(m.rect.style,{left:x0+'px',top:y0+'px',width:(x1-x0)+'px',height:(y1-y0)+'px'});
      if(m.moved){try{marqueeKeys(root,w,m,x0,y0,x1,y1);}catch(_){cancel(root);notice(root,'Native key marquee is unavailable or stale.');return true;}w.ports.barUi.marqueeSelect(x0,y0,x1,y1);}
    }else{
      try{
        var keys=keyViews(root,w);
        if(keyIdentity(keys)!==m.keyIdentity||m.keyView&&m.keyView.isCurrent()!==true)throw Error('Stale native key view');
        if(!m.moved){if(keys&&keys.selectKeys([])!==true)throw Error('Native key selection refused');w.ports.barUi.setBarSelection([]);}
      }catch(_){cancel(root);notice(root);return true;}
      w.marquee=null;if(m.rect.parentNode)m.rect.parentNode.removeChild(m.rect);
    }
    return true;
  }
  function move(root,event){if(marquee(root,event,false))return;var w=works.get(root),c=w&&w.capture;if(!w||!w.down||!c)return;
    if(!isGestureCurrent(root,c,c.info,false)||!Number.isFinite(event.clientX)){cancel(root);notice(root);return;}
    var dx=Math.round((event.clientX-c.startX)/c.fc);
    if(!Number.isSafeInteger(dx)||c.samples.length>=4096){cancel(root);notice(root,'Native layer gesture exceeds its bound.');return;}
    c.samples.push(dx); // Ordered samples, including zero/repeats, are never coalesced or replaced by the last sample.
  }
  function up(root,event){if(marquee(root,event,true))return;var w=works.get(root),c=w&&w.capture;if(!w||!w.down||!c)return;
    w.down=false;
    if(!isGestureCurrent(root,c,c.info,false)||!event||!Number.isFinite(event.clientX)){cancel(root);notice(root);return;}
    var gesture=Object.assign({},c.gesture,{samples:c.samples.slice(),alt:c.alt||!!event.altKey,
      plainClick:root.state.appMode==='motion'&&Math.abs(event.clientX-c.startX)<3});
    var controller;try{controller=root.NemoNativeFrameEditDesktop.install(root);}catch(_){cancel(root);notice(root);return;}
    Promise.resolve(controller.run({kind:'rangeDrag',gesture:gesture,capture:c})).then(function(result){
      if(w.capture!==c)return;
      if(result.status==='applied-presented'&&isGestureCurrent(root,c,c.session.info(),true)){
        var after=c.session.info();if(gesture.plainClick&&w.ports.selectLayer){selection(root,w,c.li,c.part,{});w.ports.selectLayer(c.li,false,after.layers[c.li].layerUid,after);}
        mount(root,w.grid,after,w.ports);
      }
    }).catch(function(){notice(root);}).finally(function(){if(w.capture===c){c.valid=false;w.capture=null;}});
  }
  function paint(root,row,li){var w=works.get(root),v=row&&row.nativeRange,bar=row&&row.querySelector('.layer-inout-bar');
    if(!w||w.rows[li]!==row||!bar||!v||!same(v.pin,w.info))return false;
    var r=v.range;bar.style.left=(r.rawInPoint*root.FC)+'px';bar.style.width=Math.max(root.FC,(r.rawOutPoint-r.rawInPoint+1)*root.FC)+'px';
    bar.classList.toggle('full-range',!r.hasCustomRange);bar.classList.toggle('has-timelink',r.hasTimeLink);
    bar.setAttribute('aria-disabled','false');return true;
  }
  // #2371/#2372: the baseline bar menu over the pinned native rows (native-layer-range-menu.js); the revision it was built from guards every write.
  function barMenu(root,event,li,row){
    var menu=root.NemoNativeLayerRangeMenu,w=works.get(root),s=session(root),info=s&&s.info(),selection;
    if(!menu||!w||!w.barUiReady||w.rows[li]!==row||!ready(root,s,info)||!same(w.info,info)||w.down||w.marquee||w.capture||
       root.state.activeSymbolId!=null||root.state.activeCompositionId!=null){notice(root,'Native range menus are unavailable.');return;}
    try{selection=bars(root,info);}catch(_){notice(root,'Native range menus are unavailable.');return;}
    var rows=w.rows.map(function(r,i){var v=r.nativeRange;
      return {layerUid:info.layers[i].layerUid,hidden:!!r.hidden,rawIn:v&&same(v.pin,info)?v.range.rawInPoint:0};});
    menu.open(root,event,{info:info,li:li,uid:info.layers[li].layerUid,selection:selection,rows:rows,setSelection:function(values){
      w.ports.barUi.setBarSelection(values.map(function(v){return {li:info.layers.findIndex(function(l){return l.layerUid===v.layerUid;}),part:v.part};}));}});
  }
  // Animation 2D: a right-click on the row (bar or not) is the baseline frame-cell menu (origin/main timeline.js #frame-grid contextmenu): the
  // pressed cell is selected unless it already is, the layer activated, the playhead moved, then native-layer-range-menu.js cellItems opens.
  function cellMenu(root,event,li,row){
    var menu=root.NemoNativeLayerRangeMenu,w=works.get(root),info=w&&w.info,box=row&&typeof row.getBoundingClientRect==='function'?row.getBoundingClientRect():null,controller=null,sel=root._sel;
    try{controller=root.NemoNativeFrameEditDesktop.install(root);}catch(_){}
    if(!menu||typeof menu.openCells!=='function'||!controller||!w||w.rows[li]!==row||!info||!info.layers[li]||!box||!Number.isFinite(box.left)||!Number.isFinite(event.clientX)||
       !Number.isFinite(root.FC)||root.FC<=0||w.down||w.marquee||w.capture||!sel||!Array.isArray(sel.frames)){notice(root,'Native frame editing is unavailable.');return;}
    var frame=Math.max(0,Math.min(info.totalFrames-1,Math.floor((event.clientX-box.left)/root.FC)));
    if(!sel.frames.some(function(c){return !!c&&c.layer===li&&c.frame===frame;})){
      if(typeof root.selClear==='function')root.selClear();else sel.frames=[];
      if(typeof root.selAdd==='function')root.selAdd(li,frame);else root._sel.frames.push({layer:li,frame:frame});
      if(typeof root.selApplyCSS==='function')root.selApplyCSS();
    }
    if(li!==root.state.activeLayerIdx&&w.ports&&typeof w.ports.selectLayer==='function')w.ports.selectLayer(li,false,info.layers[li].layerUid,info);
    if(typeof root.goToFrame==='function'){var jump=root.goToFrame(frame);if(jump&&typeof jump.catch==='function')jump.catch(function(){notice(root,'The playhead could not move to this frame.');});}
    var keys=(row.nativeCells||[]).reduce(function(out,c,i){var k=String(c&&c.className||'').split(' ');if(k.indexOf('kf-full')>=0||k.indexOf('kf-empty')>=0)out.push(i);return out;},[]);
    menu.openCells(root,event,{li:li,frame:frame,keys:keys,controller:controller});
  }
  function buildBar(root,row,li){var w=works.get(root);if(!w||w.rows[li]!==row)return true;
    var bar=root.document.createElement('div');bar.className='layer-inout-bar';bar.setAttribute('aria-disabled','true');var named=w.info&&w.info.layers[li];if(named)bar.dataset.name=named.name===undefined?named.layerUid:String(named.name);
    ['in','out'].forEach(function(part){var handle=root.document.createElement('div');handle.className='layer-inout-handle '+(part==='in'?'left':'right');
      handle.addEventListener('mousedown',function(event){w.ports.barUi.onDown(li,row,part,event,handle);});bar.appendChild(handle);});
    bar.addEventListener('mousedown',function(event){if(event.target===bar)w.ports.barUi.onDown(li,row,'both',event);});
    bar.addEventListener('contextmenu',function(event){event.preventDefault();event.stopPropagation();if(root.state.appMode==='motion')barMenu(root,event,li,row);else cellMenu(root,event,li,row);});
    row.addEventListener('contextmenu',function(event){if(event.target!==row||root.state.appMode==='motion')return;event.preventDefault();event.stopPropagation();cellMenu(root,event,li,row);});
    row.appendChild(bar);row.addEventListener('mousedown',function(event){if(event.target===row){event.preventDefault();event.stopPropagation();if((event.button===undefined||event.button===0)&&cellMode(root,'both',event))cellPress(root,li,row,event);else startMarquee(root,event);}});paint(root,row,li);return true;
  }
  function owns(root,grid,noticeNode){var w=works.get(root);return !!w&&w.grid===grid&&w.node&&w.node.parentNode===grid&&grid.children.length===2&&grid.children[0]===noticeNode&&grid.children[1]===w.node;}
  function mount(root,grid,info,ports){
    var s=session(root),w=works.get(root),frame=root.state&&root.state.currentFrame;
    var ui=ports&&ports.barUi,barUiReady=!!ui&&['getBarSelection','setBarSelection','marqueeSelect','onDown','buildBar'].every(function(k){return typeof ui[k]==='function';});
    if(!w){w={serial:0,rows:[],capture:null,down:false};works.set(root,w);
      root.document.addEventListener('mousemove',function(e){move(root,e);});root.document.addEventListener('mouseup',function(e){up(root,e);});
      // #2377: Delete / Alt+arrows / F9 over selected Time Remap keys (the property key editor owns them for property keys).
      if(root.NemoNativeTimeRemapKeys)root.NemoNativeTimeRemapKeys.install(root,function(){var x=works.get(root);return !!x&&!!x.node&&!!x.node.parentNode&&root.state.appMode==='motion'&&ready(root,session(root),x.info);});
      if(root.addEventListener){root.addEventListener('blur',function(){cancel(root);});root.addEventListener('pagehide',function(){cancel(root);});}}
    // #2371: a frame-only change (same revision pin, same rows) keeps the painted rows and bars; rebuilding them per playback tick
    // reset every bar and re-read every range, which is the timeline flicker. Only a row whose range never arrived asks again.
    if(w.node&&w.node.parentNode===grid&&same(w.info,info)&&w.rows.length===info.layers.length){
      w.ports=ports;w.barUiReady=barUiReady;
      // A row with no range is asked again at a new frame, or at the same frame once its last read was dropped (rangeAsked cleared below).
      w.frame=frame;if(s&&typeof s.readLayerRange==='function')w.rows.forEach(function(row,li){if(!row.nativeRange&&row.rangeAsked!==frame)askRange(root,s,w,row,li,info,frame,w.node);});
      refreshKeys(root);sceneCells(root,w,s);return;}
    var ownPending=w.capture&&owner(w.capture.info,info)&&info.contentRevision===w.capture.info.contentRevision+1&&!w.down;
    if(!ownPending)cancel(root);
    w.serial++;var ticket=w.serial;w.info=info;w.frame=frame;w.grid=grid;w.ports=ports;w.barUiReady=barUiReady;
    clearKeys(w);if(w.node&&w.node.parentNode)w.node.parentNode.removeChild(w.node);
    var node=root.document.createElement('div');node.className='native-layer-range-rows';w.node=node;
    w.rows=info.layers.map(function(layer,li){var row=root.document.createElement('div');row.className='frow native-layer-range-row';row.dataset.layer=String(li);row.dataset.layerUid=layer.layerUid;
      row.style.position='relative';row.style.height='24px';if(typeof layer.color==='string'&&/^#[0-9a-fA-F]{3,8}$/.test(layer.color)&&typeof row.style.setProperty==='function')row.style.setProperty('--layer-color',layer.color);row.style.width=(info.totalFrames*root.FC)+'px';row.hidden=!!(root.state.hideShy&&layer.shy)||!!(root.NemoNativeLayerListPresenter&&root.NemoNativeLayerListPresenter.hiddenByFolder(info,layer));
      return row;});
    w.rows.forEach(function(row,li){node.appendChild(row);if(w.barUiReady)w.ports.barUi.buildBar(row,li);});grid.appendChild(node);refreshKeys(root);sceneCells(root,w,s);
    if(!s||typeof s.readLayerRange!=='function')return;
    w.rows.forEach(function(row,li){askRange(root,s,w,row,li,info,frame,node);});
  }
  // The rows' frame cells (key dot, held span, tween mark), as the baseline grid shows them: native-component-grid.js paintScene, display only.
  function sceneCells(root,w,s){try{if(root.NemoNativeComponentGrid&&typeof root.NemoNativeComponentGrid.paintScene==='function')root.NemoNativeComponentGrid.paintScene(root,w,s);}catch(error){if(root.console)root.console.warn('Nemo native scene cells failed',error);}}
  function askRange(root,s,w,row,li,info,frame,node,tries){
    var ticket=w.serial;row.rangeAsked=frame;
    function live(){return ticket===w.serial&&w.rows[li]===row&&row.parentNode===node;}
    // A read that lands while the presentation is not ready (the repaint after a Motion layer selection) or that fails left the row
    // blank, its bar and markers gone until a full rebuild (a mode switch). It is asked again: by the next repaint, and after a short wait.
    function dropped(){
      if(!live()||row.nativeRange)return;row.rangeAsked=null;var next=(tries||0)+1;
      if(next<=8&&typeof root.setTimeout==='function')root.setTimeout(function(){if(live()&&!row.nativeRange&&row.rangeAsked===null)askRange(root,s,w,row,li,info,root.state.currentFrame,node,next);},250);
    }
    Promise.resolve(s.readLayerRange(info.layers[li].layerUid,frame,info)).then(function(result){
      if(live()&&!ready(root,s,info)){dropped();return;}
      if(ticket!==w.serial||w.rows[li]!==row||row.parentNode!==node||!ready(root,s,info)||!result||result.kind!=='layerRange'||
        result.instanceId!==info.instanceId||result.documentId!==info.documentId||result.atRevision!==info.contentRevision||result.documentSnapshotId!==info.documentSnapshotId||
        result.contextId!=='scene-root'||result.layerUid!==info.layers[li].layerUid||result.frame!==frame)return;
      var range=result.range,fields=['rawInPoint','rawOutPoint','inPoint','outPoint','hasCustomRange','hasTimeLink'];
      if(!range||!Object.keys(range).every(function(k){return fields.includes(k)||k==='markers'||k==='effectKeys'||k==='keyFrames';})||!fields.every(function(k){return Object.prototype.hasOwnProperty.call(range,k);})||!snapLists(range)||
        !fields.slice(0,4).every(function(k){return Number.isFinite(range[k]);})||typeof range.hasCustomRange!=='boolean'||typeof range.hasTimeLink!=='boolean')return;
      row.nativeRange=freeze({pin:Object.assign({},info),range:JSON.parse(JSON.stringify(range))});paint(root,row,li);
      if(range.markers)layerMarkers(root);
    }).catch(dropped);
  }
  // The layer markers of a row ride the range read (range.markers): the ordinary marker strip (src/js/markers.js) draws them once it arrives.
  function layerMarkers(root){try{if(root.SMMarkers&&typeof root.SMMarkers.render==='function')root.SMMarkers.render();}catch(_){/* presentation only */}}
  // #2371: the property key tracks the timeline draws (the Time Remap lanes left out), current, or null; read by the Curve editor.
  function keyTracks(root){var w=works.get(root);try{return w&&w.node&&w.node.parentNode&&root.state.appMode==='motion'&&ready(root,session(root),w.info)?propertyViews(root,w):null;}catch(_){return null;}}
  return Object.freeze({active:active,mount:mount,refreshKeys:refreshKeys,keyTracks:keyTracks,retire:retire,owns:owns,buildBar:buildBar,paint:paint,down:down,startMarquee:startMarquee,isGestureCurrent:isGestureCurrent});
}));
