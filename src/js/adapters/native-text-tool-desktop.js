/* Composition of the ordinary Text canvas/editor controls with injected current
 * native sessions. No provider lookup, Paper hit inference or persistent mirror. */
(function(root,factory){
  var Tool=typeof module==='object'&&module.exports?require('./native-text-tool.js'):root.NemoNativeTextTool;
  var Item=typeof module==='object'&&module.exports?require('./native-object-item-contract.js'):root.NemoNativeObjectItemContract;
  var Reader=typeof module==='object'&&module.exports?require('./native-text-read.js'):root.NemoNativeTextRead;
  var Writer=typeof module==='object'&&module.exports?require('./native-object-text-layout.js'):root.NemoNativeObjectTextLayout;
  var Mapping=(typeof module==='object'&&module.exports?require('./native-viewport-underlay.js'):root.NemoNativeViewportUnderlay);
  var Label=typeof module==='object'&&module.exports?require('./native-font-panel.js'):root.NemoNativeFontPanel;
  var api=factory(Tool,Item,Reader,Writer,Mapping&&Mapping.canvasMapping,Label);if(typeof module==='object'&&module.exports)module.exports=api;else root.NemoNativeTextToolDesktop=api;
}(typeof globalThis==='object'?globalThis:this,function(Tool,Item,Reader,Writer,Mapping,Label){
  'use strict';var bindings=new WeakMap(),traceBudget=64;
  // Temporary local-candidate diagnostic: eager scalars, no Event retention or content.
  function trace(root,decision,method,sampled){
    try{
      if(traceBudget<=0||!root.console||typeof root.console.info!=='function')return;
      traceBudget--;
      var row={decision:decision,method:method,observedAt:Date.now()};
      if(sampled)Object.keys(sampled).forEach(function(k){var v=sampled[k];if(v===null||['string','number','boolean'].includes(typeof v))row[k]=v;});
      root.console.info('[nemo-native-text-input] '+JSON.stringify(row));
    }catch(_){} // No input reads, formatting or sink failure may escape diagnostics.
  }
  function consume(e){if(e.stopImmediatePropagation)e.stopImmediatePropagation();if(e.preventDefault)e.preventDefault();}
  var bounds=Mapping&&Mapping.bounds,point=Mapping&&Mapping.point,screen=Mapping&&Mapping.screen;
  function mount(root,container,ports){
    var old=bindings.get(root);if(old&&old.container===container&&!old.retired){old.ports=ports;old.refresh();return old;}
    if(old)old.retire();
    var doc=root.document,session=ports.currentSession();if(!session||!Tool||!Item||!Reader||typeof Reader.create!=='function'||!Writer||typeof Writer.create!=='function'||!Mapping||typeof bounds!=='function'||typeof point!=='function'||typeof screen!=='function')return null;
    var b={container:container,ports:ports,retired:false},drag=null,discovery=null,lastTool=root.state&&root.state.tool,area=null,fontChoices=[],fontTicket=0,readyPin=null,shown=null,dirty=new Set(),modelState={busy:false,unknown:false},page=null,refreshing=false;
    var perspectiveRefreshNeeded=false,perspectiveRefreshScheduled=false,removePerspectiveRead=null;
    function flushPerspectiveRefresh(){
      if(!ownsUI()||!perspectiveRefreshNeeded||perspectiveRefreshScheduled||modelState.busy||modelState.unknown||refreshing)return;
      perspectiveRefreshScheduled=true;
      Promise.resolve().then(function(){
        perspectiveRefreshScheduled=false;
        if(!ownsUI()||!perspectiveRefreshNeeded||modelState.busy||modelState.unknown||refreshing)return;
        perspectiveRefreshNeeded=false;b.refresh();
      });
    }
    function perspectiveReadChanged(){perspectiveRefreshNeeded=true;flushPerspectiveRefresh();}
    function node(tag,text){var n=doc.createElement(tag);if(text!==undefined)n.textContent=text;return n;}
    // A native-only sentence is its own SM.t key (rows in adapters/i18n-native-text.js); without a table or a row it stays English.
    function say(s,vars){var v=s;try{var r=root.SM&&typeof root.SM.t==='function'?root.SM.t(s):null;if(typeof r==='string'&&r)v=r;}catch(_){v=s;}
      Object.keys(vars||{}).forEach(function(k){v=v.split('{'+k+'}').join(vars[k]);});return v;}
    // The baseline Text panel header (i18n.js hdrText); without a table it stays English.
    function heading(){var v=null;try{v=root.SM&&typeof root.SM.t==='function'?root.SM.t('hdrText'):null;}catch(_){}return typeof v==='string'&&v&&v!=='hdrText'?v:'Text';}
    var section=node('section'),title=node('div',heading()),status=node('div',say('Refresh to select native text in the current authored frame.')),select=node('select'),refresh=node('button',say('Refresh text')),prev=node('button',say('Previous')),next=node('button',say('Next')),resolve=node('button',say('Resolve pending text'));
    section.id='native-text-controls';title.className='phdr';select.setAttribute('aria-label',say('Native text block'));status.setAttribute('role','status');
    [title,status,select,refresh,prev,next,resolve].forEach(function(n){section.appendChild(n);});container.appendChild(section);
    [refresh,prev,next,resolve].forEach(function(n){n.type='button';});resolve.hidden=true;
    var pop=doc.getElementById('text-popover'),input=doc.getElementById('text-input'),font=doc.getElementById('text-font'),apply=doc.getElementById('text-apply'),cancel=doc.getElementById('text-cancel');
    var fields={text:input,size:doc.getElementById('text-size'),font:font,color:doc.getElementById('text-color'),align:doc.getElementById('text-align')};
    var colorHex=node('input'),colorHexLabel=node('label',say('Hex')),invalidHex=false,colorParent=fields.color&&fields.color.parentNode,colorParentWrap=colorParent&&colorParent.style.flexWrap;
    colorHex.id='native-text-color-hex';colorHex.type='text';colorHex.className='pi';colorHex.maxLength=7;colorHex.placeholder='#rrggbb';colorHex.autocomplete='off';colorHex.spellcheck=false;
    colorHex.setAttribute('aria-label',say('Text color hex'));colorHex.setAttribute('pattern','#[0-9a-fA-F]{6}');colorHex.setAttribute('aria-invalid','false');
    Object.assign(colorHex.style,{width:'74px',minWidth:'0',fontFamily:'monospace'});Object.assign(colorHexLabel.style,{display:'inline-flex',alignItems:'center',gap:'4px',flexBasis:'100%'});
    colorHexLabel.appendChild(colorHex);if(pop&&colorParent){colorParent.style.flexWrap='wrap';colorParent.appendChild(colorHexLabel);}
    var savedFonts=font?Array.from(font.children):[],savedFontValue=font&&font.value,events=[];
    function on(n,name,fn,capture){if(!n)return;n.addEventListener(name,fn,!!capture);events.push([n,name,fn,!!capture]);}
    // Non-focusable popover chrome (padding, labels) gives blur relatedTarget=null: track where the last pointerdown landed instead.
    var popDown=false;on(doc,'pointerdown',function(e){popDown=!!(pop&&e.target&&pop.contains(e.target));},true);
    function ownsUI(){return !b.retired&&bindings.get(root)===b;}
    function notify(message){if(ownsUI())status.textContent=say(message);}
    // Baseline look (1065e9d8 text drag rect): dashed orange outline, faint fill; pure presentation, never a document item.
    var guide=null,dragBox=null;
    function removeGuide(){if(guide&&guide.parentNode)guide.parentNode.removeChild(guide);guide=null;}
    function updateGuide(x,y){
      if(!drag||drag.clickOnly||Math.abs(x-drag.x)<=4){removeGuide();return;}
      if(!guide){guide=node('div');guide.id='native-text-drag-guide';guide.setAttribute('aria-hidden','true');
        Object.assign(guide.style,{position:'fixed',pointerEvents:'none',zIndex:'200',boxSizing:'border-box',border:'1px dashed rgba(255,184,108,.9)',background:'rgba(255,184,108,.06)'});}
      if(!guide.parentNode)doc.body.appendChild(guide);
      Object.assign(guide.style,{left:Math.min(drag.x,x)+'px',top:Math.min(drag.y,y)+'px',width:Math.abs(x-drag.x)+'px',height:Math.max(24,Math.abs(y-drag.y))+'px'});
    }
    var perspectiveProof=null,presentedView=null;
    function context(presented,lease){
      var current=b.ports.currentSession(),s=root.state,info=current&&current.info();
      var port=root.NemoNativePerspectiveController,perspective=port&&(presented?port.read():typeof port.readForCommand==='function'&&port.readForCommand(perspectiveProof));
      if(b.retired||current!==session||!current.isActive()||!info||!s||!(s.appMode==='anim2d'||s.appMode==='motion')||s.playing||s.spaceDown||s.isPanning||s.shadowMode||s.maskMode||s.symmetryEnabled||!perspective||!Tool.samePin(perspective.info,info))return null;
      if(presented)perspectiveProof=perspective;
      // #2267: inside an entered component the context, its layer rows and its frame count are the component's (the ones the workspace controller holds); the Perspective guide does not gate Text.
      var comp=root.NemoNativeComponentContext,held=comp?comp.contextId(root):'scene-root',rows=comp&&comp.layerRows(root)||info.layers;
      var layer=rows[s.activeLayerIdx],frame=s.currentFrame,rect=bounds(root,info);
      if(s.activeSymbolId&&s.activeSymbolId!==held||!rect||!layer||layer.locked||!Number.isInteger(frame)||frame<0||frame>=(comp?comp.frameBound(root,info):info.totalFrames))return null;
      if(!presented&&(!lease||typeof lease.readPresentedObjectSession!=='function'))return null;
      var p=presented?current.readPresentedObjectSession():lease.readPresentedObjectSession();
      if(!p||!Tool.samePin(p,info)||!p.presentation||p.presentation.frame!==frame||(p.presentation.contextId||'scene-root')!==held)return null;
      if(presented){if(!Mapping.matchesView(root,p.presentation))return null;presentedView=p.presentation;}
      else if(p.presentation!==presentedView||(p.presentation.view?p.presentation.view.mode:'canvas')!==(s.cameraView===true?'stored-camera':'canvas'))return null;
      return {pin:{instanceId:info.instanceId,documentId:info.documentId,lifecycleGeneration:info.lifecycleGeneration,contentRevision:info.contentRevision,documentSnapshotId:info.documentSnapshotId},layerUid:layer.layerUid,frame:frame,
        contextId:held,selectionKey:JSON.stringify([held,s.activeLayerIdx,root._layerSel||[],s.tool]),viewKey:JSON.stringify([rect,presentedView.view||null]),presentation:presentedView,bounds:rect,canvasW:info.canvasW,canvasH:info.canvasH};
    }
    function controls(){if(!ownsUI())return;var c=context(true),blocked=modelState.busy||modelState.unknown;
      if(apply)apply.disabled=blocked||!shown||!c||invalidHex;colorHex.disabled=blocked||!shown||!c;select.disabled=blocked||!page;refresh.disabled=b.retired||refreshing||modelState.busy;
      prev.disabled=blocked||!page||page.page.offset===0;next.disabled=blocked||!page||page.page.nextOffset===null;resolve.hidden=!modelState.unknown;resolve.disabled=modelState.busy;}
    function validHex(value){return /^#[0-9a-fA-F]{6}$/.test(value);}
    function hexValidity(){invalidHex=!validHex(colorHex.value);colorHex.setAttribute('aria-invalid',String(invalidHex));return !invalidHex;}
    function syncHex(){colorHex.value=fields.color.value;hexValidity();}
    function hide(){removeGuide();dragBox=null;fontTicket++;shown=null;dirty.clear();invalidHex=false;colorHex.setAttribute('aria-invalid','false');if(!ownsUI())return;
      if(area&&area.parentNode)area.parentNode.removeChild(area);area=null;if(pop)pop.style.display='none';controls();}
    function chosenFont(value){var i=Number(value);return Number.isInteger(i)&&fontChoices[i]?fontChoices[i].font:null;}
    function fillFonts(rows,d,ticket){
      if(!ownsUI()||shown!==d||ticket!==fontTicket)return;
      var wanted=dirty.has('font')?chosenFont(font.value):d.block.font;wanted=wanted||d.block.font;
      // #2267: the human family/style name is the label; the opaque asset id stays the tooltip and the committed value, never the text.
      var label=Label&&Label.label||function(n){return String(n);};
      var choices=Item.FONTS.map(function(key){return {name:label(key),title:key,font:{kind:'bundled',fontKey:key}};});
      rows.filter(function(r){return r&&r.available===true&&typeof r.assetId==='string';}).forEach(function(r){choices.push({name:label(r.name),title:r.assetId,font:{kind:'asset',assetId:r.assetId}});});
      var selected=choices.findIndex(function(c){return c.font.kind===wanted.kind&&(c.font.kind==='asset'?c.font.assetId===wanted.assetId:c.font.fontKey===wanted.fontKey);});
      if(selected<0){choices.push({name:wanted.fontKey?say('Unavailable font: {name}',{name:label(wanted.fontKey)}):say('Unavailable font'),title:wanted.assetId||wanted.fontKey,font:wanted,unavailable:true});selected=choices.length-1;}
      fontChoices=choices;font.replaceChildren();choices.forEach(function(c,i){var o=node('option',c.name);o.value=String(i);o.title=c.title||'';o.disabled=!!c.unavailable;font.appendChild(o);});font.value=String(selected);controls();
    }
    function turnedBox(b){ // Doc-unit frame of a turned block: stored width, else a monospace-ish estimate of the longest line.
      var lines=String(b.text).split('\n'),longest=Math.max.apply(null,lines.map(function(l){return l.length;}));
      return {w:typeof b.fixedWidth==='number'&&b.fixedWidth>0?b.fixedWidth:Math.max(b.size*2,longest*b.size*0.6),h:lines.length*b.size*1.25};}
    function show(d){
      if(!ownsUI()){trace(root,'show.reject.owner',null,null);return;}
      if(!pop||Object.values(fields).some(function(n){return !n;})){trace(root,'show.reject.controls',null,null);notify('Text editor controls are unavailable.');return;}
      shown=d;dirty.clear();fields.text.value=d.block.text;fields.size.value=String(d.block.size);fields.color.value=d.block.color.slice(0,7);syncHex();fields.align.value=d.block.align;
      var c=context(true);if(!c){trace(root,'show.reject.context',null,null);return;}var at=screen(d.block.anchorTopLeft,c);
      var isArea=!d.target&&!!d.placement&&d.placement.fixedWidth!==null,sx=c.bounds.width/c.canvasW,sy=c.bounds.height/c.canvasH,box=dragBox;dragBox=null;
      // #2267: a stored turn (degrees about the anchor) edits in place: the overlay carries it as a screen-space transform about the anchor's screen point.
      var rot=Number.isFinite(d.block.rotation)?d.block.rotation:0,turned=!!d.target&&rot!==0,tb=turned?turnedBox(d.block):null;
      var m=c.presentation.view?Mapping.transform(c,false):null,wDoc=isArea?d.placement.fixedWidth:turned?tb.w:0,wPx=box?box.w:wDoc*sx,hPx=box?box.h:Math.max(24,(turned?tb.h:d.block.size*1.25)*sy);
      var th=rot*Math.PI/180,cs=Math.cos(th),sn=Math.sin(th),M=m||[1,0,0,1,0,0];
      var L=[sx*(M[0]*cs+M[2]*sn),sy*(M[1]*cs+M[3]*sn),sx*(M[2]*cs-M[0]*sn),sy*(M[3]*cs-M[1]*sn)]; // doc units -> screen px, turn included
      var left=at.x+10,top=at.y+10,vh=root.innerHeight||doc.documentElement.clientHeight,popH=pop.offsetHeight||220;
      if(turned){ // Dock outside the turned frame: its screen corners bound the overlay.
        var xs=[],ys=[];[[0,0],[tb.w,0],[0,tb.h],[tb.w,tb.h]].forEach(function(q){xs.push(at.x+L[0]*q[0]+L[2]*q[1]);ys.push(at.y+L[1]*q[0]+L[3]*q[1]);});
        var x0=Math.min.apply(null,xs),x1=Math.max.apply(null,xs),y0=Math.min.apply(null,ys),y1=Math.max.apply(null,ys);
        left=x0;top=y1+8;
        if(top>vh-220){var over=y0-popH-8;if(over>=4)top=over;else if(x1+8<=doc.documentElement.clientWidth-240){left=x1+8;top=y0;}}
      }
      if(isArea){ // Dock outside the draft rect so the dragged box stays visible (baseline had no popover for area drafts).
        left=at.x;top=at.y+hPx+8;
        if(top>vh-220){var above=at.y-popH-8;if(above>=4)top=above;else if(at.x+wPx+8<=doc.documentElement.clientWidth-240){left=at.x+wPx+8;top=at.y;}}
      }
      pop.style.display='block';pop.style.left=Math.max(4,Math.min(doc.documentElement.clientWidth-240,left))+'px';pop.style.top=Math.max(4,Math.min(vh-220,top))+'px';
      if(area&&area.parentNode)area.parentNode.removeChild(area);area=null;
      if(isArea||turned){
        area=node('textarea');area.id='native-text-area-draft';area.setAttribute('aria-label',heading());area.value=d.block.text;
        Object.assign(area.style,{position:'fixed',zIndex:'201',left:at.x+'px',top:at.y+'px',width:(wDoc*sx)+'px',height:hPx+'px',boxSizing:'border-box',resize:'none',border:'1px dashed rgba(255,184,108,.9)',background:'rgba(255,184,108,.06)',fontSize:(d.block.size*sy)+'px',color:d.block.color});
        if(m){
          var ky=Math.hypot(sy*m[1],sy*m[3])||1;
          Object.assign(area.style,{width:wDoc+'px',height:(turned?tb.h:hPx/ky)+'px',fontSize:d.block.size+'px',transformOrigin:'0 0',transform:'matrix('+L.concat([0,0]).join(',')+')'});
        }else if(rot)Object.assign(area.style,{transformOrigin:'0 0',transform:'rotate('+rot+'deg)'});
        area.addEventListener('input',function(){dirty.add('text');input.value=area.value;});area.addEventListener('keydown',key);
        area.addEventListener('blur',function(e){var inPop=popDown||(e.relatedTarget&&pop.contains(e.relatedTarget));popDown=false;if(!inPop)commit();});doc.body.appendChild(area);area.focus();
      }else input.focus();
      var ticket=++fontTicket;fillFonts([],d,ticket);
      var resources=b.ports.fontResources&&b.ports.fontResources();
      if(resources&&typeof resources.list==='function')Promise.resolve(resources.list()).then(function(rows){var now=context(true);if(now&&Tool.samePin(now.pin,d.context.pin))fillFonts(rows,d,ticket);}).catch(function(){if(shown===d)notify('Document font resources are unavailable.');});
      controls();trace(root,'show.visible',null,{area:!!area});
    }
    var core=Tool.create({session:session,reader:Reader,writer:Writer,context:context,defaultColor:function(){var color=root.state.strokeColor||'#000000';return /^#[0-9a-fA-F]{3}$/.test(color)?'#'+color.slice(1).split('').map(function(x){return x+x;}).join(''):color;},
      inherit:function(){return root.state.appMode==='motion';},draft:show,state:function(s){modelState=s;controls();flushPerspectiveRefresh();},cancelled:hide,committed:function(){hide();notify('Text updated.');b.refresh();}});
    async function commit(){if(!ownsUI()||!shown||modelState.busy||modelState.unknown)return;
      if(!hexValidity()){notify('Enter a color as #rrggbb.');controls();return;}var changes={};
      dirty.forEach(function(k){changes[k]=k==='font'?chosenFont(font.value):k==='size'?Number(fields.size.value):k==='text'&&area?area.value:fields[k].value;
        if(k==='color'&&shown.block.color.length===9)changes[k]+=shown.block.color.slice(7);});
      if(!shown.target)changes.text=area?area.value:input.value;
      try{await core.commit(changes);}catch(error){notify(error.message||'Text command failed.');}controls();}
    function key(e){if(e.key==='Escape'){consume(e);core.cancel();}else if(e.key==='Enter'&&(e.metaKey||e.ctrlKey)){consume(e);commit();}}
    Object.keys(fields).forEach(function(k){on(fields[k],'input',function(){if(shown){dirty.add(k);if(k==='color'){syncHex();controls();}if(k==='text'&&area)area.value=input.value;}},true);on(fields[k],'change',function(){if(shown){dirty.add(k);if(k==='color'){syncHex();controls();}}},true);});
    function hexInput(){if(!ownsUI()||!shown||modelState.busy||modelState.unknown)return;
      dirty.add('color');if(hexValidity())fields.color.value=colorHex.value.toLowerCase();controls();}
    on(colorHex,'input',hexInput,true);on(colorHex,'change',hexInput,true);on(colorHex,'keydown',key,true);
    on(input,'keydown',key,true);on(apply,'click',function(e){consume(e);if(shown)commit();},true);on(cancel,'click',function(e){consume(e);core.cancel();},true);
    function cancelIntent(){trace(root,'cancel.intent',null);removeGuide();drag=null;discovery=null;core.cancel();}
    function syncTool(){var tool=root.state&&root.state.tool;if(tool!==lastTool){lastTool=tool;cancelIntent();}}
    on(root,'blur',cancelIntent,false);
    on(doc,'keydown',function(e){if(e.key==='Escape'&&(drag||shown||core.snapshot().discovering)){consume(e);cancelIntent();}},true);
    on(select,'change',function(){if(select.value==='')return;var index=Number(select.value),row=page&&page.page.items[index];if(row)core.openExisting(row.target).catch(function(e){notify(e.message);});});
    on(refresh,'click',function(){b.refresh(undefined,true);});on(prev,'click',function(){b.refresh(Math.max(0,page.page.offset-8));});on(next,'click',function(){b.refresh(page.page.nextOffset);});
    on(resolve,'click',function(){core.resolve().catch(function(e){notify(e.message);});});
    b.refresh=async function(offset,force){if(!ownsUI())return;
      if(root.NemoNativeTextAnimatorDesktop){if(!b.animators)b.animators=root.NemoNativeTextAnimatorDesktop.mount(root,container);else b.animators.refresh();}syncTool();if(refreshing||modelState.busy)return;var state=core.snapshot();modelState={busy:state.busy,unknown:state.unknown};if(!state.draft&&shown)hide();var c=context(true);if(!c){readyPin=null;controls();return;}
      if(!force&&offset===undefined&&readyPin&&Tool.samePin(readyPin,c.pin)&&page&&page.context.layerUid===c.layerUid&&page.context.frame===c.frame&&page.context.selectionKey===c.selectionKey){controls();return;}
      if(shown&&!Tool.samePin(shown.context.pin,c.pin)&&!modelState.unknown)core.cancel();
      refreshing=true;controls();try{var result=await core.page(offset||0,8);if(!ownsUI())return;page=result;readyPin=result.context.pin;select.replaceChildren();
        var placeholder=node('option',say('Select text in this authored frame'));placeholder.value='';select.appendChild(placeholder);
        result.page.items.forEach(function(row,i){var option=node('option',row.target.strokeId);option.value=String(i);select.appendChild(option);});select.value='';
        notify(result.page.items.length?'Select a text block to edit.':'No authored text at this frame. Use the Text tool to place text.');
      }catch(error){readyPin=null;page=null;notify(error.message||'Native text is unavailable.');}finally{refreshing=false;controls();flushPerspectiveRefresh();}};
    // The text block under the click, as the exact native read target; null when there is none (or no pick port: place new text).
    // Select's own rule (baseline hit-test): the active layer first, then every other visible unlocked layer from the topmost down (#2267 D3).
    // A hit on another layer activates it through the native layer-selection route first (the edit reads the active layer's authored frame);
    // a refused activation is a notice, never a stray new block.
    function pickExisting(x,y){
      var I=root.NemoSelectCanvasIntent;
      if(!I||typeof I.pick!=='function')return Promise.resolve(null);
      return Promise.resolve(I.pick(root,x,y)).then(function(hit){
        if(hit===undefined)throw new Error('The canvas is still busy - try again.');
        var d=hit&&hit.data,t=d&&d.nativeRole==='text'&&d.nativeStableTarget;
        if(!t)return null;
        if(Number.isInteger(d.nativeLayerIndex)&&d.nativeLayerIndex!==root.state.activeLayerIdx){
          var project=root.NemoNativeObjectProject,comp=root.NemoNativeComponentContext,inComp=comp&&comp.contextId(root)!=='scene-root';
          if(inComp?!comp.selectLayer(root,d.nativeLayerIndex):(!project||typeof project.selectLayerUI!=='function'||project.selectLayerUI(root,d.nativeLayerIndex,false,d.nativeLayerUid)!==true)||root.state.activeLayerIdx!==d.nativeLayerIndex)throw new Error('That text layer could not be selected.');
        }
        return {contextId:t.contextId,layerUid:t.layerUid,frameScope:t.frameScope,strokeId:t.strokeId};});
    }
    b.handle=function(method,e){
      syncTool();if(b.retired||!root.state||root.state.tool!=='text')return false;
      var sampled={};function read(k){return sampled[k]=e[k];}
      if(method!=='move')trace(root,'handle.enter',method);
      if(method==='cancelEvent'){
        if(read('type')==='lostpointercapture'&&!drag)return true;
        var pending=drag||discovery;if(pending&&read('pointerId')!==undefined&&read('pointerId')!==pending.id)return true;
        consume(e);cancelIntent();return true;
      }
      var stage=e.target===doc.getElementById('drawing-canvas')||e.target===doc.getElementById('canvas-area');if(method==='down'&&!stage){trace(root,'reject.stage',method,{stage:false});cancelIntent();return true;}
      consume(e);if(!Number.isSafeInteger(read('pointerId'))||read('isPrimary')!==true){trace(root,'reject.primary',method,sampled);return true;}
      if(drag&&read('pointerId')!==drag.id){trace(root,'reject.pointer',method,sampled);return true;}
      if(read('altKey')||read('ctrlKey')||read('metaKey')||read('shiftKey')||read('button')!==0&&(method==='down'||method==='up')){trace(root,'reject.modifierOrButton',method,sampled);cancelIntent();return true;}
      if(modelState.busy||modelState.unknown){trace(root,'reject.pending',method,sampled);return true;}if(!Number.isFinite(read('clientX'))||!Number.isFinite(read('clientY'))){trace(root,'reject.coordinates',method,sampled);cancelIntent();return true;}var c=context(true);
      if(!c){trace(root,'reject.context',method,sampled);cancelIntent();notify('Native Text is unavailable.');return true;}
      if(method==='down'){var mask=read('buttons');if(mask!==0&&mask!==1){trace(root,'reject.buttons.down',method,sampled);cancelIntent();return true;}
        // A zero-mask primary edge is only a paired point click, never evidence of a held drag.
        trace(root,mask===0?'down.clickOnly':'down.accepted',method,sampled);drag={id:read('pointerId'),context:c,point:point(e,c),x:read('clientX'),y:read('clientY'),clickOnly:mask===0};}
      else if(method==='move'&&drag&&(read('buttons')!==1||drag.clickOnly)){trace(root,drag.clickOnly?'reject.clickOnly.move':'reject.buttons.move',method,sampled);cancelIntent();}
      else if(method==='move'&&drag)updateGuide(sampled.clientX,sampled.clientY);
      else if(method==='up'&&drag){var held=drag;removeGuide();drag=null;if(read('buttons')!==0||!Tool.samePin(held.context.pin,c.pin)||held.context.selectionKey!==c.selectionKey||held.context.viewKey!==c.viewKey){trace(root,'reject.releaseOrPin',method,sampled);return true;}
        var end=point(e,c),wide=Math.abs(read('clientX')-held.x)>20,token={id:held.id};
        if(held.clickOnly&&(!stage||wide||Math.hypot(sampled.clientX-held.x,read('clientY')-held.y)>20||held.context.frame!==c.frame||held.context.layerUid!==c.layerUid)){trace(root,'reject.clickOnly.release',method,sampled);return true;}
        discovery=token;dragBox=wide?{w:Math.abs(sampled.clientX-held.x),h:Math.max(24,Math.abs(read('clientY')-held.y))}:null;trace(root,'openNew.start',method,sampled);
        // #2267: a plain click on an existing native text block edits it (baseline: Text tool click on text = its popover); a drag always places a new area.
        (wide?Promise.resolve(null):pickExisting(sampled.clientX,sampled.clientY)).then(function(hit){
          if(discovery!==token)return null;
          return hit?core.openExisting(hit):core.openNew({anchorTopLeft:wide?{x:Math.min(held.point.x,end.x),y:Math.min(held.point.y,end.y)}:held.point,fixedWidth:wide?Math.abs(end.x-held.point.x):null});})
          .catch(function(error){trace(root,'openNew.error',null);if(discovery===token)notify(error.message);}).finally(function(){dragBox=null;trace(root,'openNew.finished',null,{current:discovery===token,shown:!!shown});if(discovery===token)discovery=null;});
      }return true;};
    b.retire=function(){if(b.retired)return;removeGuide();perspectiveRefreshNeeded=false;if(removePerspectiveRead){removePerspectiveRead();removePerspectiveRead=null;}if(b.animators)b.animators.retire();var owned=ownsUI();hide();b.retired=true;core.retire();events.forEach(function(a){a[0].removeEventListener(a[1],a[2],a[3]);});
      if(owned&&font){font.replaceChildren.apply(font,savedFonts);font.value=savedFontValue;}if(colorHexLabel.parentNode)colorHexLabel.parentNode.removeChild(colorHexLabel);if(owned&&colorParent)colorParent.style.flexWrap=colorParentWrap;if(section.parentNode)section.parentNode.removeChild(section);};
    b.mid=function(e){return !!drag&&e.pointerId===drag.id;};b.ready=function(){var c=context(true);return !!c&&!!readyPin&&Tool.samePin(c.pin,readyPin);};b.core=core;bindings.set(root,b);
    var perspectiveController=root.NemoNativePerspectiveController;
    if(perspectiveController&&typeof perspectiveController.onRead==='function')removePerspectiveRead=perspectiveController.onRead(perspectiveReadChanged);
    b.refresh();return b;
  }
  // #2372: a press while the native queue is busy (queue-pending) waits for the presentation and replays with the events that followed it, so a click
  // right after an edit opens the text instead of "Native Text is unavailable." (native-presentation-wait.js).
  function gateOf(root,b){
    var W=root.NemoNativePresentationWait,d=root.document;
    if(!W||b.gate)return b.gate;
    var session=function(){var s=b.ports.currentSession();return s&&typeof s.readPresentedObjectSession==='function'?s:null;};
    return b.gate=W.gate(root,{ends:['cancelEvent'],notice:'The canvas is still busy - try again.',
      handle:function(kind,ev){var ok=b.handle(kind,ev);if(ok&&typeof b.cancelOther==='function')b.cancelOther();return ok;},
      begins:function(kind,ev){if(b.retired||root.state.tool!=='text'||kind==='cancelEvent')return false;if(kind!=='down')return b.mid(ev); // a move / release of a press already taken
        return (ev.target===d.getElementById('drawing-canvas')||ev.target===d.getElementById('canvas-area'))&&ev.button===0&&ev.isPrimary===true;},
      read:function(f){var s=session();return s?s.readPresentedObjectSession(f):null;},
      snapshot:function(){var s=b.ports.currentSession(),i=s&&s.info(),st=root.state;return JSON.stringify([st.tool,st.currentFrame,st.activeLayerIdx,root._layerSel||null,i&&[i.instanceId,i.documentId,i.lifecycleGeneration,i.contentRevision]]);},
      holds:function(token){return !b.retired&&root.state.tool==='text'&&this.snapshot()===token;}});
  }
  function handle(root,method,e,cancelOtherIntent){
    var b=bindings.get(root);if(method!=='move')trace(root,'route',method,{binding:!!b});
    if(b)b.cancelOther=cancelOtherIntent;
    var gate=b&&b.ports&&typeof b.ports.currentSession==='function'&&gateOf(root,b);
    if(gate&&root.state&&root.state.tool==='text')return gate.handle(method,e);
    var handled=!!b&&b.handle(method,e);
    if(handled&&typeof cancelOtherIntent==='function')cancelOtherIntent();
    return handled;
  }
  return Object.freeze({mount:mount,handle:handle,canvasMapping:Mapping});
}));
