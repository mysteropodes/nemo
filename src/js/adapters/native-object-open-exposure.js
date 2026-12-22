/* Native session view navigation, preview scheduling and provisional Open exposure. */
(function(root,factory){
  var api=factory();
  if(typeof module==='object'&&module.exports)module.exports=api;
  else root.NemoNativeObjectOpenExposure=api;
}(typeof globalThis==='object'?globalThis:this,function(){
  'use strict';
  // Inspect each returned receipt once; no later guard reads hostile accessors again.
  function viewMode(read){var mode=read?read():'canvas';if(!['canvas','stored-camera'].includes(mode))throw new Error('Native preview view is unavailable');return mode;}
  function matchesView(value,read){try{return !!value&&!!value.view&&value.view.mode===viewMode(read);}catch(_){return false;}}
  // `rotation` (#2371) is the baseline view-only canvas rotation in radians, about the artboard centre; optional on the wire and
  // omitted when zero, so an unrotated navigation keeps its exact {zoom, pan} shape.
  function nav(value){
    if(value===undefined)return {zoom:1,pan:[0,0]};
    var keys=value&&Object.keys(value).sort().join(','),rotated=keys==='pan,rotation,zoom';
    if(!value||keys!=='pan,zoom'&&!rotated||!Number.isFinite(value.zoom)||value.zoom<=0||!Array.isArray(value.pan)||value.pan.length!==2||!value.pan.every(Number.isFinite)||rotated&&!Number.isFinite(value.rotation))throw new Error('Native viewport navigation is unavailable');
    var out={zoom:value.zoom,pan:value.pan.map(function(n){return n===0?0:n;})};
    if(rotated&&value.rotation!==0)out.rotation=value.rotation;
    return out;
  }
  function equalNav(a,b){return a.zoom===b.zoom&&a.pan.every(function(n,i){return n===b.pan[i];})&&(a.rotation||0)===(b.rotation||0);}
  // The u-space of a navigation is the world turned by its own rotation about the artboard centre (cx, cy): there the native
  // matrix is the unrotated zoom/pan form, so pan and zoom keep their previous algebra and the rotation pivot (cx, cy) is fixed.
  function rotateAbout(m,angle,cx,cy){
    if(!angle)return m;
    var c=Math.cos(angle),s=Math.sin(angle),x=m[4]-cx,y=m[5]-cy;
    return [c*m[0]-s*m[1],s*m[0]+c*m[1],c*m[2]-s*m[3],s*m[2]+c*m[3],c*x-s*y+cx,s*x+c*y+cy];
  }
  function displayFilter(value){
    if(value===undefined)return 'none';
    if(!['none','values','contrast','dim','mirrored','values-mirrored','contrast-mirrored','dim-mirrored'].includes(value))throw new Error('Native display filter is unavailable');
    return value;
  }
  // Onion skin / Ghost All composed under the live frame (#2358): a closed selection in a fixed key order, so a presented frame is the
  // same view only when the renderer echoed exactly what was asked.
  function ghostSel(value){
    if(value===undefined||value===null)return null;
    var keys=['layerUid','onion','ghostAll','from','to','previousOpacity','nextOpacity','mode','previousTint','nextTint','shift'];
    if(typeof value!=='object'||Array.isArray(value)||!Object.keys(value).every(function(k){return keys.includes(k);}))throw new Error('Native onion selection is unavailable');
    if(typeof value.layerUid!=='string'||!value.layerUid||typeof value.onion!=='boolean'||typeof value.ghostAll!=='boolean'||!Number.isSafeInteger(value.from)||!Number.isSafeInteger(value.to)||
      ![value.previousOpacity,value.nextOpacity].every(function(n){return Number.isFinite(n)&&n>=0&&n<=100;})||!['default','tinted','outline'].includes(value.mode))throw new Error('Native onion selection is unavailable');
    var out={};keys.forEach(function(k){if(value[k]!==undefined)out[k]=k==='shift'&&value.shift?{x:value.shift.x,y:value.shift.y,next:value.shift.next}:value[k];});
    return out;
  }
  function ghostKey(value){return JSON.stringify(ghostSel(value));}
  function requestView(request,selected){
    if(selected.ghosts)request.ghosts=selected.ghosts;
    if(selected.mode!=='canvas')request.viewMode=selected.mode;
    if(!equalNav(selected.navigation,nav()))request.navigation=selected.navigation;
    if(selected.displayFilter!=='none')request.displayFilter=selected.displayFilter;
    // "Show transparency" (#2373): the renderer paints the checker behind the artwork; a view flag, never a command.
    if(selected.alphaChecker)request.alphaChecker=true;
    // "Current frame outline" (#2372): the renderer draws the presented frame's items as outlines; a view flag, never a command.
    if(selected.currentOutline)request.currentOutline=true;
    // "Shadow guides" switched off (#2373): the renderer leaves the shadow-tagged items out; a view flag, never a command.
    if(selected.hideShadowGuides)request.hideShadowGuides=true;
    // Solo (#2371): the renderer paints only these layers (and the children of a soloed folder layer); a view fact, never a command.
    if(selected.solo&&selected.solo.length)request.soloLayers=selected.solo.slice();
    // Review view (#2371): the renderer filters and outlines the presented frame for this view and profile; a view fact, never a command.
    if(selected.review)request.review=reviewSel(selected.review);
  }
  // The Review view as the closed { view, ownerId? } the request and the receipt both carry; null for none.
  function reviewSel(value){
    if(value===undefined||value===null)return null;
    var keys=Object.keys(value).sort().join(',');
    if(!['view','ownerId,view'].includes(keys)||!['all','mine','revisions'].includes(value.view)||
      (value.ownerId!==undefined&&!(typeof value.ownerId==='string'&&value.ownerId.length>0&&Array.from(value.ownerId).length<=1024)))throw new Error('Native review view is unavailable');
    var out={view:value.view};if(value.ownerId!==undefined)out.ownerId=value.ownerId;
    return out;
  }
  function reviewKey(value){return JSON.stringify(reviewSel(value));}
  // The Solo set as a closed, sorted list of plain ids (the request and the receipt both carry exactly it); [] for none.
  function soloSel(value){
    if(value===undefined||value===null)return [];
    if(!Array.isArray(value)||value.length>512||!value.every(function(id){return typeof id==='string'&&/^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(id);}))throw new Error('Native solo selection is unavailable');
    return Array.from(new Set(value)).sort();
  }
  function soloKey(value){return JSON.stringify(soloSel(value));}
  function sameView(a,b){return a.mode===b.mode&&equalNav(a.navigation,b.navigation)&&a.displayFilter===b.displayFilter&&!!a.alphaChecker===!!b.alphaChecker&&!!a.currentOutline===!!b.currentOutline&&!!a.hideShadowGuides===!!b.hideShadowGuides&&soloKey(a.solo)===soloKey(b.solo)&&reviewKey(a.review)===reviewKey(b.review)&&ghostKey(a.ghosts)===ghostKey(b.ghosts);}
  function projection(value,mode,navigation){
    if(!['canvas','stored-camera'].includes(mode))return null;
    var wanted;try{wanted=nav(navigation);}catch(_){return null;}
    if(value===undefined&&mode==='canvas'&&equalNav(wanted,nav()))return {mode:'canvas',documentToComposition:[1,0,0,1,0,0],compositionToDocument:[1,0,0,1,0,0]};
    if(!value||!['cameraAvailable,compositionToDocument,documentToComposition,mode','cameraAvailable,compositionToDocument,documentToComposition,mode,navigation'].includes(Object.keys(value).sort().join(',')))return null;
    var actualMode=value.mode,available=value.cameraAvailable,forward=value.documentToComposition,inverse=value.compositionToDocument,navigationValue=value.navigation,actual;
    try{if(Object.prototype.hasOwnProperty.call(value,'navigation')&&navigationValue===undefined)return null;actual=nav(navigationValue);}catch(_){return null;}
    if(actualMode!==mode||!equalNav(actual,wanted)||typeof available!=='boolean'||![forward,inverse].every(function(m){return Array.isArray(m)&&m.length===6;}))return null;
    forward=forward.slice();inverse=inverse.slice();
    if(![forward,inverse].every(function(m){return m.every(Number.isFinite);}))return null;
    var a=forward[0],b=forward[1],c=forward[2],d=forward[3],e=forward[4],f=forward[5],det=a*d-b*c;
    if(!Number.isFinite(det)||det===0)return null;
    var expected=[d/det,-b/det,-c/det,a/det,(c*f-d*e)/det,(b*e-a*f)/det];
    if(!inverse.every(function(n,i){return n===expected[i];})||equalNav(actual,nav())&&(mode==='canvas'||!available)&&!forward.every(function(n,i){return n===[1,0,0,1,0,0][i];}))return null;
    var result={mode:mode,cameraAvailable:available,documentToComposition:forward,compositionToDocument:inverse};if(navigationValue!==undefined)result.navigation=actual;return result;
  }
  // The existing session owns desired presentation only. No geometry/camera keys live here.
  function navigation(readMode,observe,readFilter,readGhosts,readChecker,readOutline,readHideShadow,readSolo,readReview){
    var owner=null,mode=null,desired=nav(),gesture=null;
    function observedBegin(kind,code){
      var tag=['pan','zoom','rotate'].includes(kind)?kind:'other';
      try{if(typeof observe==='function')observe('navigation-begin',tag+':'+code);}catch(_){}
    }
    function identity(info){return JSON.stringify([info.instanceId,info.documentId,info.lifecycleGeneration]);}
    function read(info){var next=viewMode(readMode),key=identity(info);
      if(owner!==key||mode!==next){owner=key;mode=next;desired=nav();gesture=null;}
      var ghosts=null;try{ghosts=readGhosts?ghostSel(readGhosts(info)):null;}catch(_){ghosts=null;}
      var checker=false;try{checker=readChecker?readChecker(info)===true:false;}catch(_){checker=false;}
      var outline=false;try{outline=readOutline?readOutline(info)===true:false;}catch(_){outline=false;}
      var hide=false;try{hide=readHideShadow?readHideShadow(info)===true:false;}catch(_){hide=false;}
      var solo=[];try{solo=readSolo?soloSel(readSolo(info)):[];}catch(_){solo=[];}
      var review=null;try{review=readReview?reviewSel(readReview(info)):null;}catch(_){review=null;}
      return {mode:mode,navigation:nav(desired),displayFilter:displayFilter(readFilter?readFilter():undefined),ghosts:ghosts,alphaChecker:checker,currentOutline:outline,hideShadowGuides:hide,solo:solo,review:review};
    }
    function matches(p,info){try{var value=read(info);return !!p&&!!p.view&&p.view.mode===value.mode&&equalNav(nav(p.view.navigation),value.navigation)&&displayFilter(p.displayFilter)===value.displayFilter&&(p.alphaChecker===true)===value.alphaChecker&&(p.currentOutline===true)===value.currentOutline&&(p.hideShadowGuides===true)===value.hideShadowGuides&&soloKey(p.soloLayers)===soloKey(value.solo)&&reviewKey(p.review)===reviewKey(value.review)&&ghostKey(p.ghosts&&p.ghosts.selected)===ghostKey(value.ghosts);}catch(_){return false;}}
    function begin(p,info,frame,mapping,shownBounds,kind,point){
      var selected=read(info),b=mapping&&mapping.cssBounds;
      if(!p||p.frame!==frame||p.view.mode!==selected.mode||!b||!shownBounds||!['x','y','width','height'].every(function(k){return Number.isFinite(b[k])&&b[k]===shownBounds[k];})||b.width<=0||b.height<=0||!['pan','zoom','rotate'].includes(kind)){
        observedBegin(kind,'view-refused');return null;
      }
      var actual=nav(p.view.navigation),inverse=p.view.compositionToDocument,forward=p.view.documentToComposition;
      if(![inverse,forward].every(function(m){return Array.isArray(m)&&m.length===6&&m.every(Number.isFinite);}))return null;
      var cx=info.canvasW/2,cy=info.canvasH/2,r=actual.zoom/desired.zoom,shift=[desired.pan[0]-actual.pan[0],desired.pan[1]-actual.pan[1]];
      inverse=rotateAbout(inverse,actual.rotation,cx,cy);
      var m=[inverse[0]*r,inverse[1]*r,inverse[2]*r,inverse[3]*r,
        inverse[4]+(inverse[0]*cx+inverse[2]*cy)*(1-r)+shift[0],inverse[5]+(inverse[1]*cx+inverse[3]*cy)*(1-r)+shift[1]];
      var scale=Math.hypot(forward[0]*b.width/info.canvasW,forward[1]*b.height/info.canvasH)/actual.zoom;
      if(!Number.isFinite(scale)||scale<=0||!m.every(Number.isFinite)){
        observedBegin(kind,'view-refused');return null;
      }
      point=point||{x:b.x+b.width/2,y:b.y+b.height/2};
      if(![point.x,point.y].every(Number.isFinite)){
        observedBegin(kind,'view-refused');return null;
      }
      // The baseline rotate pivot on screen: the artboard centre, i.e. u-space (cx, cy) under the desired view.
      var det=m[0]*m[3]-m[1]*m[2],px=cx-m[4],py=cy-m[5],pivot={x:b.x+(m[3]*px-m[2]*py)/det*b.width/info.canvasW,y:b.y+(m[0]*py-m[1]*px)/det*b.height/info.canvasH};
      if(kind==='rotate'&&![pivot.x,pivot.y].every(Number.isFinite)){
        observedBegin(kind,'view-refused');return null;
      }
      gesture={source:[info.instanceId,info.documentId,info.contentRevision,info.documentSnapshotId,info.lifecycleGeneration],frame:frame,mode:mode,
        kind:kind,bounds:{x:b.x,y:b.y,width:b.width,height:b.height},canvas:[info.canvasW,info.canvasH],inverse:m,start:{x:point.x,y:point.y},pivot:pivot,base:nav(desired),scale:scale};
      [gesture.source,gesture.bounds,gesture.canvas,gesture.inverse,gesture.start,gesture.pivot,gesture.base.pan,gesture.base,gesture].forEach(Object.freeze);
      observedBegin(kind,'admitted');return gesture;
    }
    function update(token,info,frame,mapping,point,factor,target){
      read(info);
      if(token!==gesture||token.frame!==frame||token.mode!==mode||![info.instanceId,info.documentId,info.contentRevision,info.documentSnapshotId,info.lifecycleGeneration].every(function(v,i){return v===token.source[i];}))throw new Error('Native navigation source changed');
      if(!mapping||!mapping.cssBounds||!['x','y','width','height'].every(function(k){return mapping.cssBounds[k]===token.bounds[k];}))throw new Error('Native navigation bounds changed');
      var b=token.bounds,m=token.inverse,cx=token.canvas[0]/2,cy=token.canvas[1]/2;
      function world(p){var x=(p.x-b.x)*token.canvas[0]/b.width,y=(p.y-b.y)*token.canvas[1]/b.height;return [m[0]*x+m[2]*y+m[4],m[1]*x+m[3]*y+m[5]];}
      point=point||token.start;if(![point.x,point.y].every(Number.isFinite))throw new Error('Native navigation point is unavailable');
      var z=token.base.zoom,pan=token.base.pan.slice(),rotation=token.base.rotation||0,anchor=world(token.start),destination=world(point),centre=[m[0]*cx+m[2]*cy+m[4],m[1]*cx+m[3]*cy+m[5]];
      if(token.kind==='rotate'){
        // Baseline viewtools-bridge.js rotate: start rotation + swept angle about the pivot; `factor===true` is Shift (15 degrees).
        var q=token.pivot;rotation+=Math.atan2(point.y-q.y,point.x-q.x)-Math.atan2(token.start.y-q.y,token.start.x-q.x);
        if(factor===true)rotation=Math.round(rotation/(Math.PI/12))*(Math.PI/12);
        if(!Number.isFinite(rotation))throw new Error('Native navigation rotation is unavailable');
      }
      else if(token.kind==='pan'){pan[0]+=anchor[0]-destination[0];pan[1]+=anchor[1]-destination[1];}
      else {
        var absolute=token.scale*z;
        if(target==='fit')absolute=Math.min(b.width*.85/token.canvas[0],b.height*.85/token.canvas[1],3);
        else if(target==='reset')absolute=1;
        else if(typeof target==='number')absolute=target;
        else {if(!Number.isFinite(factor)||factor<=0)throw new Error('Native navigation zoom is unavailable');absolute=Math.max(.05,Math.min(20,absolute*factor));}
        var next=absolute/token.scale;
        // Baseline fitCanvas/resetView also return the canvas rotation to 0.
        if(target==='fit'||target==='reset'){pan=[token.base.pan[0]+cx-centre[0],token.base.pan[1]+cy-centre[1]];rotation=0;}
        else {var ratio=z/next;pan[0]+=anchor[0]-(centre[0]+(destination[0]-centre[0])*ratio);pan[1]+=anchor[1]-(centre[1]+(destination[1]-centre[1])*ratio);}
        z=next;
      }
      var next={zoom:z,pan:pan};if(rotation)next.rotation=rotation;
      desired=nav(next);return nav(desired);
    }
    return Object.freeze({read:read,matches:matches,begin:begin,update:update,identity:function(value){return equalNav(value,nav());}});
  }
  // One coalesced render loop shares the owner's queue with direct navigation.
  // A successful direct presentation retires only render intents older than its
  // submission. Refused direct requests and genuinely later renders stay live.
  function previewScheduling(ports) {
    var rendering = null, wanted = null, renderSerial = 0, retiredThrough = 0;
    var host = ports.host || {}, direct = null, directs = 0;
    function submit(frame, allowSuperseded, intent) {
      if (ports.opening() || ports.synchronizing() || !ports.active()) {
        return Promise.reject(new Error('Native project Open or synchronization is in progress'));
      }
      var submitted = ports.owner();
      var renderIntent = intent === null ? null : intent.serial;
      var retire = renderIntent === null ? renderSerial : null;
      return ports.enqueue(async function () {
        // Supersession never bypasses an owner-epoch refusal.
        ports.guardEpoch(submitted);
        if (renderIntent !== null && renderIntent <= retiredThrough) {
          return ports.presented();
        }
        // A repaint of the frame on screen draws the one shown since, never the frame before it. A render of another frame keeps it.
        if (intent !== null && intent.repaint && intent.directs !== directs && ports.presented()) frame = ports.presented().frame;
        var receipt = await ports.present(frame, undefined, undefined, undefined, allowSuperseded);
        // The owner has already validated the receipt, view and matrix here.
        // A rejection above must not consume any valid pending render intent.
        if (retire !== null) {
          retiredThrough = Math.max(retiredThrough, retire);
          directs++;
        }
        return receipt;
      });
    }
    function presentPreview(frame, allowSuperseded) {
      var work = submit(frame, allowSuperseded, null);
      direct = work.catch(function () {});
      return work;
    }
    // While playing, the next frame shows a new view by itself: a render waits for the frame on its way and for the play clock's own
    // request. That request retires the render; only a clock with time to spare leaves it something to draw.
    async function playedFrameFirst() {
      await direct;
      await host.playTurn();
    }
    function renderPreview(frame) {
      if (!ports.active() || ports.opening()) return Promise.resolve(null);
      ports.readView();
      var shown = ports.presented();
      wanted = { frame: frame, serial: ++renderSerial, directs: directs, repaint: !!shown && shown.frame === frame };
      if (rendering) return rendering;
      rendering = (async function () {
        var receipt;
        while (wanted !== null) {
          if (host.playing && host.playing()) await playedFrameFirst();
          var latest = wanted;
          wanted = null;
          if (latest !== null) receipt = await submit(latest.frame, true, latest);
        }
        return receipt;
      }()).catch(function (error) {
        wanted = null;
        if (host.notice) host.notice(error.message);
        return null;
      }).finally(function () {
        rendering = null;
      });
      return rendering;
    }
    // The presented frame once more, as it is when its turn in the queue comes; nothing when `holds` refuses it by then.
    function repaint(holds) {
      return ports.enqueue(async function () {
        var now = ports.active() && !ports.opening() && !ports.synchronizing() ? ports.presented() : null;
        return now && holds(now) ? ports.present(now.frame, undefined, undefined, undefined, true) : null;
      }).catch(function (error) {
        if (host.notice) host.notice(error.message);
        return null;
      });
    }
    return Object.freeze({
      presentPreview: presentPreview,
      renderPreview: renderPreview,
      repaint: repaint,
      clearWanted: function () { wanted = null; }
    });
  }
  // The picture of a drag before its release (native-held-edit.js): the frame `of` presents, as the unsent command `edit` would leave it. It
  // goes beside the queue and is never recorded as a presentation, so everything that proves the committed picture stays current; the native
  // owner refuses it once `of` is no longer the document's revision. So the engine may draw it after a preview that was sent before it, and
  // a changed presentation does not tell which one is on the canvas: `restore` always presents again, last in the queue, the frame that is
  // the presented one by then, unless that one is of another revision, which no held picture can cover.
  function heldPreview(ports){
    var REVISION=['instanceId','documentId','contentRevision','documentSnapshotId','lifecycleGeneration'];
    function sameRevision(of,now){return !!of&&!!now&&REVISION.every(function(k){return of[k]===now[k];});}
    function stands(of){var now=ports.shown();return sameRevision(of,now)&&of.contextId===now.contextId&&of.frame===now.frame;}
    return Object.freeze({
      shown:ports.shown,
      stands:stands,
      show:async function(edit,of){
        if(!stands(of))return null;
        var request=ports.frameRequest(of.frame);requestView(request,ports.readView());
        if(ports.surface)request=ports.surface(request);
        return ports.invoke(Object.assign({},request,{heldEdit:edit}));
      },
      restore:function(of){return ports.repaint(function(now){return sameRevision(of,now);});}
    });
  }
  function inspectReceipt(receipt,ownerMatches,allowDeferred,viewMode,navigation,filter,wantedGhosts,wantedChecker,wantedOutline,wantedHideShadow,wantedSolo,wantedReview){
    if(!ownerMatches)return {failure:'owner'};
    if(!receipt)return {failure:'receipt'};
    var status=receipt.status;
    if(status!=='presented'&&!(allowDeferred&&status==='deferred-occluded'))return {failure:
      ['stale-discarded','deferred-timeout','deferred-occluded','failed-validation','failed-device-lost',
        'failed-retry-lost','failed-retry-outdated','failed-recreate','failed-reconfigure'].includes(status)?'status-'+status:'status'};
    var workId=receipt.workId;
    if(typeof workId!=='string'||!/^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(workId))return {failure:'work-id'};
    var viewGeneration=receipt.viewGeneration;
    if(!Number.isSafeInteger(viewGeneration)||viewGeneration<1)return {failure:'view-generation'};
    var view=projection(receipt.view,viewMode||'canvas',navigation);if(!view)return {failure:'view'};
    var actual;try{actual=displayFilter(receipt.displayFilter);if(actual!==displayFilter(filter))return {failure:'display-filter'};}catch(_){return {failure:'display-filter'};}
    var ghosts;try{ghosts=ghostReceipt(receipt.ghosts,wantedGhosts);}catch(_){return {failure:'ghosts'};}
    // The checker is echoed only when asked for, and then exactly: anything else is a renderer that did not do what was asked.
    if(wantedChecker===true?receipt.alphaChecker!==true:receipt.alphaChecker!==undefined)return {failure:'alpha-checker'};
    // Likewise the outline mode (#2372): echoed only when asked for, and then exactly.
    if(wantedOutline===true?receipt.currentOutline!==true:receipt.currentOutline!==undefined)return {failure:'current-outline'};
    if(wantedHideShadow===true?receipt.hideShadowGuides!==true:receipt.hideShadowGuides!==undefined)return {failure:'shadow-guides'};
    // The Solo set (#2371) is echoed only when asked for, and then exactly the sorted set that was sent.
    var solo;try{solo=soloSel(wantedSolo);if(solo.length?soloKey(receipt.soloLayers)!==JSON.stringify(solo):receipt.soloLayers!==undefined)return {failure:'solo-layers'};}catch(_){return {failure:'solo-layers'};}
    // The Review view (#2371) is echoed only when asked for, and then exactly as it was sent.
    var review;try{review=reviewSel(wantedReview);if(review?reviewKey(receipt.review)!==JSON.stringify(review):receipt.review!==undefined)return {failure:'review-view'};}catch(_){return {failure:'review-view'};}
    var done={failure:null,status:status,workId:workId,viewGeneration:viewGeneration,view:view,displayFilter:actual};
    if(ghosts)done.ghosts=ghosts;
    if(wantedChecker===true)done.alphaChecker=true;
    if(wantedOutline===true)done.currentOutline=true;
    if(wantedHideShadow===true)done.hideShadowGuides=true;
    if(solo.length)done.soloLayers=solo;
    if(review)done.review=review;
    return done;
  }
  // What the renderer did with the onion selection: exactly the selection asked for, or nothing at all when none was asked for.
  function ghostReceipt(value,wanted){
    var asked=ghostSel(wanted);
    if(!asked){if(value!==undefined)throw new Error('Native onion receipt was not requested');return null;}
    if(!value||typeof value!=='object'||!['frames,selected,status','frames,reason,selected,status'].includes(Object.keys(value).sort().join(','))||
      JSON.stringify(ghostSel(value.selected))!==JSON.stringify(asked)||!['composited','empty','unavailable'].includes(value.status)||
      !Number.isSafeInteger(value.frames)||value.frames<0||(value.status==='unavailable')!==(value.reason!==undefined)||(value.reason!==undefined&&!/^[a-z_]{1,40}$/.test(value.reason)))throw new Error('Native onion receipt is unavailable');
    var out={selected:asked,status:value.status,frames:value.frames};if(value.reason!==undefined)out.reason=value.reason;
    return out;
  }
  function presentedFrame(receipt,request,frame){
    var shown={owner:'native',status:'presented',contextId:request.contextId,frame:frame,workId:receipt.workId,
      viewGeneration:receipt.viewGeneration,view:receipt.view,displayFilter:receipt.displayFilter,instanceId:request.instanceId,documentId:request.documentId,
      contentRevision:request.contentRevision,documentSnapshotId:request.documentSnapshotId,lifecycleGeneration:request.lifecycleGeneration};
    if(receipt.ghosts)shown.ghosts=receipt.ghosts;
    if(receipt.alphaChecker===true)shown.alphaChecker=true;
    if(receipt.currentOutline===true)shown.currentOutline=true;
    if(receipt.hideShadowGuides===true)shown.hideShadowGuides=true;
    if(receipt.soloLayers&&receipt.soloLayers.length)shown.soloLayers=receipt.soloLayers.slice();
    if(receipt.review)shown.review=Object.assign({},receipt.review);
    return shown;
  }
  function create(subscribe,guard){
    var active=true,connected=false,epoch=0,visible=null,binding=null,detached=false,waiter=null,reason=null,rejectStop;
    var stopped=new Promise(function(_,reject){rejectStop=reject;});stopped.catch(function(){});
    function assertActive(){if(!active)throw reason;}
    function check(){assertActive();guard();}
    function cancel(error){
      if(!active)return;
      reason=error instanceof Error?error:new Error('Native project Open was cancelled');active=false;
      if(waiter){var pending=waiter;waiter=null;pending.reject(reason);}
      rejectStop(reason);
    }
    function hint(value){
      if(!active||detached||!value||typeof value.visible!=='boolean'||Object.keys(value).length!==1)return;
      try{check();}catch(error){cancel(error);return;}
      if(visible===value.visible)return;
      visible=value.visible;if(visible){epoch++;if(waiter){var pending=waiter;waiter=null;pending.resolve();}}
    }
    async function join(action){
      check();var work=Promise.resolve().then(function(){check();return action();});
      var result=await Promise.race([work,stopped]);check();return result;
    }
    async function connect(){
      check();if(typeof subscribe!=='function')return false;
      var registration=Promise.resolve().then(function(){check();return subscribe(hint,cancel);}).then(function(value){
        if(!value||Object.keys(value).length!==2||typeof value.detach!=='function'||typeof value.close!=='function')
          throw new Error('Native window exposure subscription is unavailable');
        if(!active){value.close();return;}
        binding=value;connected=true;
      });
      await Promise.race([registration,stopped]);check();return true;
    }
    function wait(seen){
      check();if(epoch!==seen)return Promise.resolve();
      return new Promise(function(resolve,reject){
        waiter={resolve:resolve,reject:reject};
        try{check();if(epoch!==seen){waiter=null;resolve();}}catch(error){waiter=null;reject(error);}
      });
    }
    async function run(invoke,verifyOwner,inspect){
      var retained=null;
      for(;;){
        check();var seen=epoch,receipt=inspect(await join(invoke),connected);
        if(receipt.failure)return receipt;
        if(retained&&(receipt.workId!==retained.workId||receipt.viewGeneration!==retained.viewGeneration||JSON.stringify(receipt.view)!==JSON.stringify(retained.view)))
          throw new Error('Native project deferred preview work changed');
        if(receipt.status!=='deferred-occluded'||!connected)return receipt;
        retained={workId:receipt.workId,viewGeneration:receipt.viewGeneration,view:receipt.view};
        await join(verifyOwner);
        // Only a new actual visible exposure can wake this wait. No timer retries.
        await wait(seen);check();await join(verifyOwner);
      }
    }
    function detach(){check();detached=true;if(binding)binding.detach();}
    function close(){
      cancel(new Error('Native project Open exposure scope ended'));
      var previous=binding;binding=null;if(previous)previous.close();
    }
    return Object.freeze({connect:connect,join:join,run:run,cancel:cancel,detach:detach,close:close,
      assertActive:assertActive,isStopped:function(){return !active;}});
  }
  // After Open, a preview the host defers because the window is not visible (NSWindow occlusion) is no failure: the
  // session re-presents on the next actual visible exposure. One subscription, armed lazily and kept while it lives;
  // a closed one is re-armed by the next deferral. No timer retries. The port replays no current visibility, so an
  // exposure between the deferral and a new registration would be lost: a still-armed wake presents once as soon as
  // its listener is registered (a window still occluded defers again and waits on the live listener).
  function occlusionWake(subscribe,onVisible){
    var binding=null,connecting=false,armed=false;
    function wake(){if(!armed)return;armed=false;try{onVisible();}catch(_){}}
    function hint(value){
      if(!value||value.visible!==true||Object.keys(value).length!==1)return;
      wake();
    }
    function arm(){
      armed=true;if(binding||connecting)return;connecting=true;
      Promise.resolve().then(function(){return subscribe(hint,function(){binding=null;});}).then(function(value){
        connecting=false;if(!value||typeof value.close!=='function')return;
        binding=value;wake();
      },function(){connecting=false;});
    }
    return Object.freeze({arm:arm,isArmed:function(){return armed;}});
  }
  return Object.freeze({create:create,occlusionWake:occlusionWake,inspectReceipt:inspectReceipt,presentedFrame:presentedFrame,viewMode:viewMode,matchesView:matchesView,navigation:navigation,requestView:requestView,sameView:sameView,previewScheduling:previewScheduling,heldPreview:heldPreview});
}));
