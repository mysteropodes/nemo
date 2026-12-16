'use strict';
// Real layer-inout handlers + Range/Desktop/Intent/Project/SDK. Only native I/O and DOM are modeled.
// BEGIN REUSABLE REAL RANGE FIXTURE (tests/native-layer-range-menu.test.cjs compiles this region)
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const Selection=require('../src/js/layer-inout-selection.js'),Range=require('../src/js/adapters/native-layer-range-desktop.js'),Desktop=require('../src/js/adapters/native-frame-edit-desktop.js');
const Intent=require('../src/js/adapters/native-frame-edit-intent.js'),Project=require('../src/js/adapters/native-object-project.js'),SDK=require('../src/js/adapters/native-application.js');
const turn=()=>new Promise(setImmediate),OP='command.document.object.layer.range.drag';
class Node {
 constructor(tag='div'){this.tagName=tag.toUpperCase();this.children=[];this.parentNode=null;this.style={};this.dataset={};this.attrs={};this.events=new Map();this.classes=new Set();this.className='';this.classList={toggle:(k,on)=>on?this.classes.add(k):this.classes.delete(k),add:k=>this.classes.add(k),remove:k=>this.classes.delete(k)};}
 appendChild(n){if(n.parentNode)n.parentNode.removeChild(n);this.children.push(n);n.parentNode=this;return n;}
 removeChild(n){this.children.splice(this.children.indexOf(n),1);n.parentNode=null;return n;}
 contains(n){for(;n;n=n.parentNode)if(n===this)return true;return false;}
 replaceChildren(...nodes){this.children.forEach(n=>n.parentNode=null);this.children=[];nodes.forEach(n=>this.appendChild(n));}
 setAttribute(k,v){this.attrs[k]=String(v);}
 addEventListener(k,fn){this.events.set(k,[...(this.events.get(k)||[]),fn]);}
 removeEventListener(k,fn){this.events.set(k,(this.events.get(k)||[]).filter(f=>f!==fn));}
 get parentElement(){return this.parentNode;}
 querySelectorAll(selector){return this.children.flatMap(n=>(selector[0]==='.'&&selector.slice(1).split('.').every(k=>n.className.split(' ').includes(k))?[n]:[]).concat(n.querySelectorAll(selector)));}
 querySelector(selector){for(const n of this.children){if(selector[0]==='.'&&selector.slice(1).split('.').every(k=>n.className.split(' ').includes(k)))return n;const found=n.querySelector(selector);if(found)return found;}return null;}
 fire(type,extra={}){const event={type,target:this,clientX:100,preventDefault(){},stopPropagation(){},...extra};return Promise.all((this.events.get(type)||[]).map(f=>f(event)));}
}
function deferred(){let resolve;const promise=new Promise(r=>resolve=r);return {promise,resolve};}
const source=fs.readFileSync(path.join(__dirname,'../src/js/layer-inout.js'),'utf8');
function actualHandlers(root,legacy){
 const start=source.indexOf('  function onDown('),end=source.indexOf('\n  function isTimeLinkDescendant',start);
 const a=source.indexOf('  function buildBar('),b=source.indexOf('\n  // Alt-reveal',a);assert.ok(start>0&&end>start&&a>0&&b>a);
 const context=vm.createContext({window:root,state:root.state,document:root.document,nativeRangeMode:()=>true,nativeRangeUnavailable:legacy,pushUndo:legacy,saveAllLayerFrames:legacy,_rowLayerIdx:new WeakMap(),_liToRow:{},_barSel:[],HANDLE_TOLERANCE_PX:6});
 const sel=source.indexOf('  function applySelClasses('),selEnd=source.indexOf('  var _marquee',sel);
 const part=source.indexOf('  function partForBoxHit('),partEnd=source.indexOf('  function updateMarquee(',part);
 vm.runInContext(source.slice(sel,selEnd)+'\n'+source.slice(part,partEnd)+'\n'+source.slice(start,end)+'\n'+source.slice(a,b),context);
 return {onDown:context.onDown,buildBar:context.buildBar,marqueeSelect:context.applyMarqueeSelection,readBars:()=>context._barSel,writeBars:v=>{context._barSel=v;}};
}
async function harness(options={}){
 let active=false,revision=0,gate=null,legacyKeys=[],localKeys=[],keyEpoch=0,barSel=[],legacy=0,keyEditor=null,propertyPanel=null,leftRows=null,guardDrifted=false;
 const doc=new Node('document');doc.createElement=tag=>new Node(tag);doc.body=doc.createElement('body');doc.appendChild(doc.body);const grid=doc.createElement('div');doc.body.appendChild(grid);grid.appendChild(doc.createElement('div'));
 const root={document:doc,NemoLayerInOutSelection:Selection,FC:10,state:{currentFrame:2,activeLayerIdx:0,totalFrames:12,appMode:'motion',activeSymbolId:null,activeCompositionId:null,layers:[{layerUid:'alpha'},{layerUid:'beta'}]},_layerSel:[],_sel:{frames:[]},events:new Map(),notices:[]};
 root.addEventListener=(k,f)=>root.events.set(k,f);root.showToast=m=>root.notices.push(m);
 Object.assign(root,{menus:[],showContextMenu:(x,y,items)=>root.menus.push({x,y,items}),NemoNativeObjectRigCommand:require('../src/js/adapters/native-object-rig-command.js'),NemoNativeObjectRigContract:require('../src/js/adapters/native-object-rig-contract.js'),
  NemoNativeLayerRangeMenu:require('../src/js/adapters/native-layer-range-menu.js'),NemoNativeMotionKeySpans:require('../src/js/adapters/native-motion-key-spans.js'),NemoNativeLayerParent:require('../src/js/adapters/native-layer-parent.js')});
 for(const layer of root.state.layers)for(const field of ['inPoint','outPoint','frames','timeLink'])Object.defineProperty(layer,field,{get(){legacy++;throw Error('LEGACY '+field);}});
 const queuedPublic=[],calls=[],info=()=>({apiVersion:2,instanceId:'range-instance',documentId:'range-document',lifecycleGeneration:1,contentRevision:revision,documentSnapshotId:'range-snapshot-'+revision,
  documentDigest:String(revision).repeat(64),byteCount:1200,canvasW:320,canvasH:180,fps:24,totalFrames:12,layers:[{layerUid:'alpha'},{layerUid:'beta'}],reference:null,undoDepth:revision,redoDepth:0});
 const resolved={rawInPoint:-2.5,rawOutPoint:14,inPoint:0,outPoint:11,hasCustomRange:true,hasTimeLink:false};
 async function invoke(command,args){const q=args&&(args.request||JSON.parse(args.requestJson));calls.push({command,q});
  if(command==='nemo_native_object_client_status')return {...info(),available:active};
  if(command==='nemo_native_object_bootstrap'){active=true;return {...info(),requestId:q.requestId,resourceCount:0,viewportAvailable:false};}
  if(command==='nemo_native_object_reference')return {...info(),requestId:q.requestId};
  if(command==='nemo_native_object_preview')return {status:'presented',workId:'work-'+revision,viewGeneration:1};
  assert.equal(command,'nemo_native_dispatch');
  if(q.operation==='query.document.object.layer.timing'){
   assert.equal(q.payload.view,'range');const {view,...selector}=q.payload;
   return {apiVersion:2,requestId:q.requestId,instanceId:q.instanceId,documentId:q.documentId,contentRevision:revision,ok:true,
    result:{kind:'layerRange',instanceId:q.instanceId,documentId:q.documentId,...selector,range:{...resolved,...(typeof options.rangeExtras==='function'?options.rangeExtras(selector.layerUid):options.rangeExtras||{})}}};
  }
  if(/^command\.document\.object\.layer\.(range\.arrange|timeLink\.set)$/.test(q.operation)){if(options.arrangeRefusal)return {apiVersion:2,requestId:q.requestId,instanceId:q.instanceId,documentId:q.documentId,contentRevision:revision,ok:false,error:{code:options.arrangeRefusal,message:'refused'}};
   revision++;return {apiVersion:2,requestId:q.requestId,instanceId:q.instanceId,documentId:q.documentId,contentRevision:revision,ok:true,result:{applied:true,historyEntriesAdded:1}};}
  assert.equal(q.operation,OP);if(gate)await gate.promise;revision++;
  return {apiVersion:2,requestId:q.requestId,instanceId:q.instanceId,documentId:q.documentId,contentRevision:revision,ok:true,result:{applied:true,historyEntriesAdded:1}};
 }
 const s=Project.create({invoke,frame:()=>root.state.currentFrame,projectionReady:()=>{if(root.NemoNativeFrameEditController&&root.NemoNativeFrameEditController.isPending()){queuedPublic.push(root.NemoNativeObjectProject.desktop(root).readPresentedObjectSession());if(options.beforeQueuedGuard&&!guardDrifted){guardDrifted=true;options.beforeQueuedGuard(root);}}return true;},changed:()=>{},publishRevision:()=>true,
  mapping:i=>({cssBounds:{x:0,y:0,width:320,height:180},physicalExtent:{width:320,height:180},compositionExtent:{width:i.canvasW,height:i.canvasH},reportedDpr:1}),
  subscribeRevisions:async()=>({instanceId:'range-instance',documentId:'range-document',lifecycleGeneration:1,contentRevision:revision,subscriptionId:'ranges'}),
  dispatchApplication:q=>SDK.createNativeApplicationAdapter('range-test',{dispatch:value=>invoke('nemo_native_dispatch',{request:value})}).dispatch(q)});
 Object.assign(root,{NemoNativeObjectProject:{desktop:()=>s},NemoNativeObjectProjectFile:{projectionReadyForUI:()=>true},NemoNativeLayerRangeDesktop:Range,NemoNativeFrameEditDesktop:Desktop,NemoNativeFrameEditIntent:Intent,NemoNativeApplicationAdapter:SDK,
  NemoNativeObjectUI:{readSelectedMotionKeys(r,pin){if(propertyPanel)return propertyPanel.captureSelectedKeys();if(keyEditor)return keyEditor.captureSelectedKeys();if(options.staleKeys)return null;const epoch=keyEpoch,v={pin,frame:root.state.currentFrame,viewGeneration:epoch,keys:structuredClone(localKeys)};Object.defineProperties(v,{isCurrent:{value:()=>epoch===keyEpoch},isSelectionCurrent:{value:()=>epoch===keyEpoch}});return Object.freeze(v);}},
  SMMotion:{getKeySelection:()=>legacyKeys}});
 if(options.markersRender)root.SMMarkers={render:options.markersRender};
 const legacyFn=()=>{legacy++;throw Error('LEGACY WRITER');},actual=actualHandlers(root,legacyFn);
 root.SMLayerInOut={...actual,getBarSelection:()=>Array.from(actual.readBars(),v=>({...v})),setBarSelection(v){barSel=v.slice();actual.writeBars(v.slice());}};
 const ports={setKeyTimelineRows:()=>true,readMotionKeyTimeline:()=>keyEditor?keyEditor.readKeyTimeline():null,barUi:root.SMLayerInOut,readLegacyMotionSelection:()=>root.SMMotion.getKeySelection(),readSelectedMotionKeys:pin=>root.NemoNativeObjectUI.readSelectedMotionKeys(root,pin),selectLayer(i,choice){root.state.activeLayerIdx=i;root._layerSel=choice&&choice.mode==='toggle'?(root._layerSel.includes(i)?root._layerSel.filter(v=>v!==i):root._layerSel.concat(i)):[i];return true;}};
 const controller=Desktop.install(root);await s.openPath('/range.json');await s.presentPreview(2);Range.mount(root,grid,s.info(),ports);await turn();await turn();
 if(options.propertyKeys){
  const Keys=require('../src/js/adapters/native-motion-property-keys.js'),container=doc.createElement('div');doc.body.appendChild(container);
  keyEditor=Keys.create(container,{document:doc,readContext:()=>({pin:info(),frame:root.state.currentFrame,viewGeneration:1,presented:s.readPresentedObjectSession()}),
   readProperty:async q=>({instanceId:q.instanceId,documentId:q.documentId,atRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,kind:'authoredKeys',target:q.view.target,property:q.view.property,dimension:1,trackPresent:true,
    items:options.propertyKeys.slice(q.view.offset,q.view.offset+8).map(frame=>({frame,v:[50]})),nextOffset:q.view.offset+8<options.propertyKeys.length?q.view.offset+8:null}),
   editPropertyTrack:()=>{throw Error('UNEXPECTED KEY WRITE');},keyTimelineChanged:()=>Range.refreshKeys(root)});
  await keyEditor.open({contextId:'scene-root',layerUid:options.propertyLayer||'alpha'},'opacity');Range.refreshKeys(root);
 }

 if(options.propertyTracks){
  const file=path.join(__dirname,'native-motion-key-timeline.test.cjs'),fixture=fs.readFileSync(file,'utf8');
  const a=fixture.indexOf('// BEGIN REUSABLE REAL PROPERTY PANEL FIXTURE'),b=fixture.indexOf('// END REUSABLE REAL PROPERTY PANEL FIXTURE',a);
  assert.ok(a>=0&&b>a);const makePanel=vm.compileFunction(fixture.slice(a,b)+'\nreturn createPropertyPanel;',['require'])(require);
  const uiSource=fs.readFileSync(path.join(__dirname,'../src/js/adapters/native-object-ui.js'),'utf8');
  const start=uiSource.indexOf('  function setKeyTimelineRows('),end=uiSource.indexOf('  function paintMotionInspector(',start);assert.ok(start>0&&end>start);
  const views=new WeakMap(),list=doc.createElement('div');doc.body.appendChild(list);
  leftRows=info().layers.map(layer=>{const row=doc.createElement('div');for(let i=0;i<4;i++)row.appendChild(doc.createElement('button'));list.appendChild(row);return row;});
  views.set(root,{pin:info(),list,rows:leftRows,controls:leftRows.map(row=>row.children.slice())});
  const helpers=uiSource.split('\n').filter(line=>['createNativeObjectUiText','sameTimingPin'].some(name=>line.startsWith('  function '+name+'('))).join('\n');
  const applyRows=vm.compileFunction(helpers+'\n'+uiSource.slice(start,end)+'\nreturn setKeyTimelineRows;',['views'])(views);
  ports.setKeyTimelineRows=(layout,expected)=>applyRows(root,layout,expected);
  ports.readMotionKeyTimelines=()=>propertyPanel?propertyPanel.readKeyTimelines():null;
  const container=doc.createElement('div');doc.body.appendChild(container);
  propertyPanel=makePanel({document:doc,container,readContext:()=>({pin:info(),frame:root.state.currentFrame,viewGeneration:1,presented:s.readPresentedObjectSession()}),tracks:options.propertyTracks,keyTimelineChanged:()=>Range.refreshKeys(root)});
  await propertyPanel.ready;
  for(const track of options.propertyTracks)await propertyPanel.openProperty(track.target,track.property);
  Range.refreshKeys(root);
 }

 return {root,doc,grid,s,controller,calls,info,ports,keyEditor,propertyPanel,leftRows,queuedPublic,keyNodes:()=>grid.querySelectorAll('.native-motion-property-key'),commands:()=>calls.filter(c=>c.q?.operation===OP),legacy:()=>legacy,
  rows:()=>grid.children[1].children,bar:i=>grid.children[1].children[i].querySelector('.layer-inout-bar'),
  down(i=0,part='both',event={}){actual.onDown(i,this.rows()[i],part,{clientX:100,preventDefault(){},stopPropagation(){},...event});},
  move:x=>doc.fire('mousemove',{clientX:x}),up:x=>doc.fire('mouseup',{clientX:x}),
  setLegacyKeys(v){legacyKeys=v;},setNativeKeys(v){localKeys=v;keyEpoch++;},setBars(v){root.SMLayerInOut.setBarSelection(v);},hold(){gate=deferred();return ()=>{gate.resolve();gate=null;};},
  async settle(){for(let i=0;i<30&&controller.isPending();i++)await turn();assert.equal(controller.isPending(),false);await turn();await turn();}};
}

// END REUSABLE REAL RANGE FIXTURE

test('a layer range read carrying layer markers asks the ordinary marker strip to draw them',async()=>{
 const drawn=[];
 const h=await harness({markersRender:()=>drawn.push(1),rangeExtras:uid=>uid==='alpha'?{markers:[{frame:3,name:'Cut'}]}:{}});
 assert.ok(drawn.length>=1,'the marker strip is repainted once the marked range arrives');
 assert.deepEqual(h.rows()[0].nativeRange.range.markers,[{frame:3,name:'Cut'}]);
 assert.equal(h.rows()[1].nativeRange.range.markers,undefined);
 assert.equal(h.legacy(),0);
});
test('a layer marker rides the range read with its stored colour; a colour that is not hex refuses the read',async()=>{
 const marked={markers:[{frame:3,name:'Cut',color:'#4a9eff'},{frame:5,color:'#fff'},{frame:7,name:'\u{1D11E}'.repeat(32),color:null},{frame:9}]};
 const h=await harness({rangeExtras:uid=>uid==='alpha'?marked:{}});
 assert.deepEqual(h.rows()[0].nativeRange.range.markers,marked.markers);
 const bad=await harness({rangeExtras:uid=>uid==='alpha'?{markers:[{frame:3,color:'red'}]}:{}});
 assert.equal(bad.rows()[0].nativeRange&&bad.rows()[0].nativeRange.range,undefined);
 assert.equal(h.legacy()+bad.legacy(),0);
});
test('real layer-inout native mount and handles render only qualified raw D27 points, never legacy ranges',async()=>{
 const h=await harness();assert.equal(h.rows().length,2);assert.equal(h.bar(0).style.left,'-25px');assert.equal(h.bar(0).style.width,'175px');assert.equal(h.bar(0).attrs['aria-disabled'],'false');
 assert.equal(h.legacy(),0);assert.equal(h.commands().length,0);assert.equal(h.calls.filter(c=>c.q?.payload?.view==='range').length,2);
 const keys=Object.keys(h.root.state.layers[0]);assert.ok(!keys.includes('range'));assert.ok(!h.bar(0).querySelector('.layer-inout-timelink-anchor'));
});

test('actual bar body reaches existing queue once with every ordered quantized sample and one true1 checkpoint',async()=>{
 const h=await harness();h.bar(0).fire('mousedown');h.move(100);h.move(130);h.move(110);h.move(110);h.up(110);await h.settle();
 assert.equal(h.commands().length,1);assert.deepEqual(h.commands()[0].q.payload,{command:'object.layer.range.drag',contextId:'scene-root',layerUid:'alpha',activeLayerUid:'alpha',part:'both',barSelection:[],frame:2,selectedKeys:[],samples:[0,3,1,1],alt:false,plainClick:false});
 assert.equal(h.s.info().contentRevision,1);assert.equal(h.s.readPresentedObjectSession().contentRevision,1);assert.equal(h.root.state.currentFrame,2);assert.equal(h.legacy(),0);
 const click=await harness();click.down(1,'in');click.up(100);await click.settle();assert.equal(click.commands().length,1);assert.equal(click.commands()[0].q.payload.plainClick,true);assert.deepEqual(click.commands()[0].q.payload.samples,[]);
 assert.equal(click.s.info().contentRevision,1);assert.equal(click.root.state.activeLayerIdx,1);assert.equal(click.legacy(),0);
});

test('Ctrl/Cmd precedence and Shift bar selection never checkpoint or invoke legacy selection writers',async()=>{
 const h=await harness();h.down(0,'in',{ctrlKey:true,shiftKey:true});h.down(1,'out',{shiftKey:true});
 assert.deepEqual(h.root.SMLayerInOut.getBarSelection(),[{li:0,part:'both'},{li:1,part:'both'}]);assert.equal(h.commands().length,0);assert.equal(h.legacy(),0);
 h.down(1,'both');h.move(120);h.up(120);await h.settle();assert.deepEqual(h.commands()[0].q.payload.barSelection,[{layerUid:'alpha',part:'both'},{layerUid:'beta',part:'both'}]);
});

test('actual qualified selected property keys are sent, while legacy refs or stale native selection fail closed',async()=>{
 const h=await harness();const selected={target:{kind:'property',target:{contextId:'scene-root',layerUid:'alpha',strokeId:'stroke-a'},property:'opacity'},frame:2.25};
 h.setNativeKeys([selected]);h.down();h.move(120);h.up(120);await h.settle();assert.deepEqual(h.commands()[0].q.payload.selectedKeys,[selected]);
 const old=await harness();old.setLegacyKeys([{holder:{},prop:'opacity',key:{frame:0}}]);old.down();old.up(120);await old.settle();assert.equal(old.commands().length,0);assert.ok(old.root.notices.length);assert.equal(old.legacy(),0);
 const stale=await harness({staleKeys:true});stale.down();stale.up(120);await stale.settle();assert.equal(stale.commands().length,0);
});

test('prequeue selection drift or cancelled capture refuses; delayed receipt does not overwrite newer UI selection',async()=>{
 const stale=await harness();stale.down();stale.move(120);stale.up(120);stale.root._layerSel=[1];await stale.settle();assert.equal(stale.commands().length,0);
 const cancelled=await harness();cancelled.down();cancelled.move(120);cancelled.root.events.get('blur')();cancelled.up(120);await cancelled.settle();assert.equal(cancelled.commands().length,0);
 const held=await harness();const release=held.hold();held.down();held.move(120);held.up(120);await turn();assert.equal(held.commands().length,1);assert.equal(held.s.readPresentedObjectSession(),null);
 held.root._layerSel=[1];held.root._sel.frames=[{layer:1,frame:5}];release();await held.settle();assert.deepEqual(held.root._layerSel,[1]);assert.deepEqual(held.root._sel.frames,[{layer:1,frame:5}]);assert.equal(held.s.info().contentRevision,1);assert.equal(held.legacy(),0);
});

test('long gestures refuse without dropping samples and pointer FC/context drift never falls back',async()=>{
 for(const count of [4096,4097]){const h=await harness();h.down();for(let i=0;i<count;i++)h.move(100);h.up(120);await h.settle();assert.equal(h.commands().length,0);assert.ok(h.root.notices.length);assert.equal(h.legacy(),0);}
 for(const change of [h=>h.root.FC=20,h=>h.root.state.activeSymbolId='symbol',h=>h.root.state.currentFrame=3,h=>Range.retire(h.root)]){
  const h=await harness();h.down();change(h);h.move(120);h.up(120);await h.settle();assert.equal(h.commands().length,0);assert.equal(h.legacy(),0);
 }
});


test('ordinary Drawing bar starts no range drag from a handle: the press is a frame-cell press, as on the baseline Animation 2D row',async()=>{
 const h=await harness(),frames=[];h.root.state.appMode='drawing';h.root.goToFrame=(frame)=>{frames.push(frame);};h.rows()[0].getBoundingClientRect=()=>({left:20});
 h.down(0,'out');h.move(120);h.up(120);await h.settle();
 assert.deepEqual(frames,[8]);assert.equal(h.commands().length,0);assert.equal(h.s.info().contentRevision,0);assert.equal(h.legacy(),0);assert.deepEqual(h.root.notices,[]);
});

test('actual native row marquee authors mixed in/out handle selection and group drag without legacy key writers',async()=>{
 const h=await harness();
 function geometry(i,left,right){const bar=h.bar(i),top=i*22;bar.getBoundingClientRect=()=>({left,right,top,bottom:top+20});
  bar.querySelector('.layer-inout-handle.left').getBoundingClientRect=()=>({left,right:left+4,top,bottom:top+20});
  bar.querySelector('.layer-inout-handle.right').getBoundingClientRect=()=>({left:right-4,right,top,bottom:top+20});}
 geometry(0,100,300);geometry(1,-100,110);
 h.rows()[0].fire('mousedown',{clientX:95,clientY:0});h.doc.fire('mousemove',{clientX:115,clientY:43});h.doc.fire('mouseup',{clientX:115,clientY:43});
 assert.deepEqual(h.root.SMLayerInOut.getBarSelection(),[{li:0,part:'in'},{li:1,part:'out'}]);assert.equal(h.commands().length,0);
 h.down(0,'in');h.move(120);h.up(120);await h.settle();assert.equal(h.commands().length,1);
 assert.deepEqual(h.commands()[0].q.payload.barSelection,[{layerUid:'alpha',part:'in'},{layerUid:'beta',part:'out'}]);assert.equal(h.legacy(),0);
 const drift=await harness();drift.rows()[0].fire('mousedown',{clientY:0});drift.root.FC=11;drift.doc.fire('mousemove',{clientX:200,clientY:30});
 assert.deepEqual(drift.root.SMLayerInOut.getBarSelection(),[]);assert.equal(drift.commands().length,0);assert.ok(drift.root.notices.length);
});


test('actual native property inspector projects fractional keys into the matching grid row and click selection reaches Shift unchanged',async()=>{
 const h=await harness({propertyKeys:[2.25,7,10.5]});
 assert.equal(h.keyNodes().length,3);assert.equal(h.keyNodes()[0].parentNode,h.rows()[0]);assert.equal(h.keyNodes()[0].style.left,'23px');
 assert.equal(h.keyNodes()[0].attrs['aria-label'],'opacity key at frame 2.25');
 h.keyNodes()[0].fire('mousedown',{button:0});h.keyNodes()[1].fire('mousedown',{button:0,ctrlKey:true});
 assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map(k=>k.frame),[2.25,7]);
 h.down(0,'both');h.move(120);h.up(120);await h.settle();
 assert.equal(h.commands().length,1);assert.deepEqual(h.commands()[0].q.payload.selectedKeys,[
  {target:{kind:'property',target:{contextId:'scene-root',layerUid:'alpha'},property:'opacity'},frame:2.25},
  {target:{kind:'property',target:{contextId:'scene-root',layerUid:'alpha'},property:'opacity'},frame:7}]);
 assert.equal(h.legacy(),0);
});

test('one native rectangle center-tests actual property diamonds and bar parts without document/history writes',async()=>{
 const h=await harness({propertyKeys:[2.25,7,10.5]});
 function geometry(){h.keyNodes().forEach(n=>{const x=(Number(n.dataset.frame)+0.5)*h.root.FC;n.getBoundingClientRect=()=>({left:x-4.5,top:6,width:9,height:9});});}
 geometry();const bar=h.bar(0);bar.getBoundingClientRect=()=>({left:20,right:150,top:0,bottom:20});
 bar.querySelector('.layer-inout-handle.left').getBoundingClientRect=()=>({left:20,right:24});
 bar.querySelector('.layer-inout-handle.right').getBoundingClientRect=()=>({left:146,right:150});
 h.bar(1).getBoundingClientRect=()=>({left:200,right:300,top:22,bottom:42});
 Range.startMarquee(h.root,{clientX:20,clientY:0});h.doc.fire('mousemove',{clientX:28,clientY:20});geometry();
 assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map(k=>k.frame),[2.25]);assert.deepEqual(h.root.SMLayerInOut.getBarSelection(),[{li:0,part:'in'}]);
 h.doc.fire('mousemove',{clientX:80,clientY:20});geometry();h.doc.fire('mouseup',{clientX:80,clientY:20});
 assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map(k=>k.frame),[2.25,7]);
 assert.equal(h.commands().length,0);assert.equal(h.info().contentRevision,0);assert.equal(h.legacy(),0);
 h.down(0,'both');h.move(120);h.up(120);await h.settle();assert.deepEqual(h.commands()[0].q.payload.selectedKeys.map(k=>k.frame),[2.25,7]);
});

test('native key timeline refuses stale detached/frame/FC scopes and a marquee over 33 keys selects them all (no key limit)',async()=>{
 for(const change of [h=>h.root.state.currentFrame++,h=>h.root.FC++,h=>h.keyEditor.cancel(),h=>h.keyEditor.dispose()]){
  const h=await harness({propertyKeys:[2.25,7]});const node=h.keyNodes()[0];change(h);node.fire('mousedown',{button:0});
  const captured=h.keyEditor.captureSelectedKeys();assert.ok(captured===null||captured.keys.length===0);assert.equal(h.commands().length,0);assert.equal(h.legacy(),0);
 }
 const h=await harness({propertyKeys:Array.from({length:33},(_,i)=>i)});h.keyNodes().forEach((n,i)=>{n.getBoundingClientRect=()=>({left:i*10,top:6,width:9,height:9});});
 for(let i=0;i<2;i++){const bar=h.bar(i);if(!bar)continue;bar.getBoundingClientRect=()=>({left:900,right:950,top:100,bottom:120});bar.querySelector('.layer-inout-handle.left').getBoundingClientRect=()=>({left:900,right:904,top:100,bottom:120});bar.querySelector('.layer-inout-handle.right').getBoundingClientRect=()=>({left:946,right:950,top:100,bottom:120});}
 Range.startMarquee(h.root,{clientX:0,clientY:0});h.doc.fire('mousemove',{clientX:400,clientY:20});
 assert.equal(h.keyEditor.captureSelectedKeys().keys.length,33);assert.equal(h.commands().length,0);
});


test('native property timeline keyboard activation selects through the same current UI callback',async()=>{
 const h=await harness({propertyKeys:[2.25,7]});h.keyNodes()[1].fire('click',{detail:0});
 assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map(k=>k.frame),[7]);assert.equal(h.commands().length,0);assert.equal(h.legacy(),0);
});


test('native key timeline preflights finite computed coordinates for all keys before publishing any node',async()=>{
 const h=await harness({propertyKeys:[2.25,1e308]});
 assert.equal(h.keyEditor.readKeyTimeline().items[1].frame,1e308,'finite authored frame is preserved without clamp or rewrite');
 assert.equal(h.keyNodes().length,0,'later overflow refuses the whole projection, including its finite first key');
 assert.ok(h.root.notices.some(v=>/coordinates/.test(v)));assert.equal(h.commands().length,0);assert.equal(h.legacy(),0);
 const scale=await harness({propertyKeys:[2.25,7]});assert.equal(scale.keyNodes().length,2);scale.root.FC=1e308;Range.refreshKeys(scale.root);
 assert.equal(scale.keyNodes().length,0,'finite FC multiplication overflow removes the prior projection');
 assert.equal(scale.keyEditor.readKeyTimeline().items[0].frame,2.25);assert.equal(scale.commands().length,0);assert.equal(scale.legacy(),0);
});


test('native key click provenance uses the layer row independently from key ordinal with Shift/Ctrl selection preserved',async()=>{
 for(const [layer,index,first] of [['alpha',0,1],['beta',1,0]]){
  const h=await harness({propertyKeys:[2.25,7],propertyLayer:layer});
  assert.equal(h.keyNodes()[first].parentNode,h.rows()[index]);h.keyNodes()[first].fire('mousedown',{button:0});
  assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map(k=>k.frame),[[2.25,7][first]]);
  h.keyNodes()[1-first].fire('mousedown',{button:0,shiftKey:true});assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map(k=>k.frame),[2.25,7]);
  h.keyNodes()[first].fire('mousedown',{button:0,ctrlKey:true});assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map(k=>k.frame),[[2.25,7][1-first]]);
  assert.equal(h.commands().length,0);assert.equal(h.legacy(),0);
 }
});


test('real multi-property inspectors render paired native label/grid lanes and shared rectangle selection reaches one Shift request',async()=>{
 const target={contextId:'scene-root',layerUid:'alpha'},h=await harness({propertyTracks:[
  {target,property:'opacity',dimension:1,items:[{frame:2.25,v:[50]},{frame:7,v:[75]}]},
  {target,property:'position',dimension:2,items:[{frame:4.5,v:[3,7]}]}]});
 assert.equal(h.keyNodes().length,3);assert.equal(h.rows()[0].style.height,'72px');assert.equal(h.leftRows[0].style.height,'72px');
 assert.equal(h.rows()[1].style.height,'24px');assert.equal(h.leftRows[1].style.height,'24px');
 assert.deepEqual(h.leftRows[0].children[0].children.map(n=>n.textContent),['alpha','opacity','position']);assert.equal(h.leftRows[0].children.length,4,'original four controls retain identity');
 assert.equal(h.bar(0).style.height,'20px');assert.deepEqual(h.keyNodes().map(n=>n.style.top),['31px','31px','55px']);
 function geometry(){h.keyNodes().forEach(n=>{const x=(Number(n.dataset.frame)+0.5)*h.root.FC,y=Number.parseFloat(n.style.top);n.getBoundingClientRect=()=>({left:x-4.5,top:y,width:9,height:9});});}
 geometry();h.bar(0).getBoundingClientRect=()=>({left:20,right:150,top:0,bottom:20});
 h.bar(0).querySelector('.layer-inout-handle.left').getBoundingClientRect=()=>({left:20,right:24});h.bar(0).querySelector('.layer-inout-handle.right').getBoundingClientRect=()=>({left:146,right:150});
 h.bar(1).getBoundingClientRect=()=>({left:200,right:300,top:72,bottom:92});
 Range.startMarquee(h.root,{clientX:20,clientY:0});h.doc.fire('mousemove',{clientX:60,clientY:64});h.doc.fire('mouseup',{clientX:60,clientY:64});
 assert.deepEqual(h.propertyPanel.captureSelectedKeys().keys.map(k=>[k.target.property,k.frame]),[['opacity',2.25],['position',4.5]]);
 assert.deepEqual(h.root.SMLayerInOut.getBarSelection(),[{li:0,part:'in'}]);assert.equal(h.commands().length,0);
 h.down(0,'both');h.move(120);h.up(120);await h.settle();
 assert.equal(h.commands().length,1);assert.deepEqual(h.commands()[0].q.payload.selectedKeys.map(k=>[k.target.property,k.frame]),[['opacity',2.25],['position',4.5]]);assert.equal(h.legacy(),0);
});

// Cyrill 2026-12-16: a property key never sits on the layer row; ONE open track is already its own labelled row under the layer.
test('a single open property track draws on its own labelled row under the layer, both panels 48px',async()=>{
 const target={contextId:'scene-root',layerUid:'alpha'},h=await harness({propertyTracks:[{target,property:'position',dimension:2,items:[{frame:3,v:[1,2]},{frame:9,v:[4,5]}]}]});
 assert.equal(h.rows()[0].style.height,'48px');assert.equal(h.leftRows[0].style.height,'48px');
 assert.equal(h.rows()[1].style.height,'24px');assert.equal(h.leftRows[1].style.height,'24px');
 assert.deepEqual(h.leftRows[0].children[0].children.map(n=>n.textContent),['alpha','position']);
 assert.equal(h.bar(0).style.height,'20px');assert.deepEqual(h.keyNodes().map(n=>n.style.top),['31px','31px']);
});

test('multi-property clicks preserve typed targets and Ctrl selections across native layer rows',async()=>{
 const a={contextId:'scene-root',layerUid:'alpha'},b={contextId:'scene-root',layerUid:'beta'},h=await harness({propertyTracks:[
  {target:a,property:'opacity',dimension:1,items:[{frame:2.25,v:[50]}]},
  {target:b,property:'position',dimension:2,items:[{frame:2.25,v:[3,7]}]}]});
 assert.equal(h.keyNodes()[0].parentNode,h.rows()[0]);assert.equal(h.keyNodes()[1].parentNode,h.rows()[1]);
 h.keyNodes()[0].fire('mousedown',{button:0});h.keyNodes()[1].fire('mousedown',{button:0,ctrlKey:true});
 assert.deepEqual(h.propertyPanel.captureSelectedKeys().keys.map(k=>[k.target.target.layerUid,k.target.property,k.frame]),[['alpha','opacity',2.25],['beta','position',2.25]]);
 assert.equal(h.commands().length,0);assert.equal(h.legacy(),0);
});

test('multi-property whole-projection coordinate overflow refuses all lanes without key-frame rewrite',async()=>{
 const target={contextId:'scene-root',layerUid:'alpha'},h=await harness({propertyTracks:[
  {target,property:'opacity',dimension:1,items:[{frame:2.25,v:[50]}]},
  {target,property:'position',dimension:2,items:[{frame:1e308,v:[3,7]}]}]});
 assert.equal(h.keyNodes().length,0);assert.equal(h.rows()[0].style.height,'24px');assert.equal(h.leftRows[0].style.height,'24px');
 assert.equal(h.propertyPanel.readKeyTimelines().tracks[1].items[0].frame,1e308);assert.ok(h.root.notices.some(v=>/coordinates/.test(v)));assert.equal(h.commands().length,0);assert.equal(h.legacy(),0);
});

test('plural key range dispatch uses only its action-local lease while the public presentation getter remains fenced',async()=>{
 const target={contextId:'scene-root',layerUid:'alpha'},h=await harness({propertyTracks:[
  {target,property:'opacity',dimension:1,items:[{frame:2.25,v:[50]}]},
  {target,property:'position',dimension:2,items:[{frame:4.5,v:[3,7]}]}]});
 const keys=[{target:{kind:'property',target,property:'opacity'},frame:2.25},{target:{kind:'property',target,property:'position'},frame:4.5}];
 assert.equal(h.propertyPanel.readKeyTimelines().selectKeys(keys),true);h.down(0,'both');h.move(120);h.up(120);await h.settle();
 assert.equal(h.commands().length,1);assert.deepEqual(h.commands()[0].q.payload.selectedKeys,keys);
 assert.ok(h.queuedPublic.length>0);assert.ok(h.queuedPublic.every(value=>value===null));assert.equal(h.legacy(),0);
});
test('frame drift during queued lease validation refuses before a native range dispatch',async()=>{
 const h=await harness({beforeQueuedGuard:root=>{root.state.currentFrame++;}});h.down(0,'both');h.move(120);h.up(120);await h.settle();
 assert.ok(h.queuedPublic.length>0);assert.ok(h.queuedPublic.every(value=>value===null));assert.equal(h.commands().length,0);
 assert.equal(h.s.info().contentRevision,0);assert.equal(h.legacy(),0);
});

test('a native video placement\'s Time Remap keys draw as one selectable lane from its read, beside the property keys',async()=>{
 const h=await harness();h.root.NemoNativeTimeRemapKeys=require('../src/js/adapters/native-time-remap-keys.js');
 h.root.SM={timeRemapKeyFacts:li=>li===1?{keyCount:2,keyAtFrame:true,value:3,keys:[{frame:2,value:0,color:'#4ea9ff'},{frame:6,value:10,hold:true}]}:li===0?{keyCount:0,keys:null}:null};
 Range.refreshKeys(h.root);
 const nodes=h.keyNodes();assert.equal(nodes.length,2);
 assert.deepEqual(nodes.map(n=>n.dataset.frame),['2','6']);assert.ok(nodes.every(n=>n.parentNode===h.rows()[1]&&!n.disabled&&(n.events.get('mousedown')||[]).length===1));
 assert.ok(nodes[0].classes.has('tinted')&&!nodes[1].classes.has('tinted'));
 await nodes[0].fire('mousedown',{button:0});assert.deepEqual(h.keyNodes().map(n=>n.dataset.selected),['true','false']);
 h.root.SM={};Range.refreshKeys(h.root);assert.equal(h.keyNodes().length,0);
 assert.equal(h.commands().length,0);assert.equal(h.legacy(),0);
});

// #2524 / #2377: a plain press on a selected key keeps the group and drags it; the key menu acts on its opened selection.
const KeyGesture = require('../src/js/adapters/native-motion-key-gesture.js');
const KeyBox = require('../src/js/adapters/native-motion-key-box.js');
test('dragging a selected key group previews one shift and commits it on release; a plain press keeps the group', async () => {
  const h = await harness({ propertyKeys: [2.25, 7, 10.5] });
  const edits = []; h.root.NemoNativeMotionKeyGesture = KeyGesture; h.ports.editSelectedKeys = (a) => { edits.push(a); return Promise.resolve(true); };
  h.keyNodes()[0].fire('mousedown', { button: 0 }); h.keyNodes()[1].fire('mousedown', { button: 0, ctrlKey: true });
  assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map((k) => k.frame), [2.25, 7]);
  h.keyNodes()[0].fire('mousedown', { button: 0, clientX: 100 });
  assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map((k) => k.frame), [2.25, 7], 'the press on a selected key does not collapse the selection');
  h.doc.fire('mousemove', { clientX: 130 });
  const preview = h.keyNodes().filter((n) => n.classes.has('sel')).map((n) => n.style.transform);
  assert.deepEqual(preview, ['translateX(30px)', 'translateX(30px)']);
  assert.deepEqual(edits, [], 'nothing is written while dragging');
  h.doc.fire('mouseup', { clientX: 130 });
  assert.deepEqual(edits, [{ kind: 'shift', delta: 3 }]);
  assert.ok(h.keyNodes().every((n) => !n.style.transform));
  assert.equal(h.commands().length, 0);
  // A plain press on an UNselected key still selects just that key.
  h.keyNodes()[2].fire('mousedown', { button: 0, clientX: 100 }); h.doc.fire('mouseup', { clientX: 100 });
  assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map((k) => k.frame), [10.5]);
  assert.equal(edits.length, 1, 'a click without movement writes nothing');
});

test('the key context menu selects an unselected key first and refuses a click after the selection changed', async () => {
  const h = await harness({ propertyKeys: [2.25, 7, 10.5] });
  const edits = []; h.root.NemoNativeMotionKeyGesture = KeyGesture; h.ports.editSelectedKeys = (a) => { edits.push(a); return Promise.resolve(true); };
  h.keyNodes()[1].fire('contextmenu', { clientX: 40, clientY: 50, button: 2 });
  assert.deepEqual(h.keyEditor.captureSelectedKeys().keys.map((k) => k.frame), [7]);
  const menu = h.root.menus.pop();
  assert.deepEqual([menu.x, menu.y], [40, 50]);
  assert.equal(menu.items[0].label, 'Delete this key');
  menu.items.find((i) => i.label === 'Easy Ease  (F9)').action();
  assert.deepEqual(edits, [{ kind: 'preset', preset: 'ease' }]);
  // The selection moves on after the menu opened: the stale item commits nothing.
  h.keyNodes()[1].fire('contextmenu', { clientX: 1, clientY: 2, button: 2 });
  const stale = h.root.menus.pop();
  h.keyNodes()[0].fire('mousedown', { button: 0, ctrlKey: true });
  edits.length = 0; h.root.notices.length = 0;
  stale.items.find((i) => i.label === 'Linear  (Cmd+Alt+K)').action();
  assert.deepEqual(edits, []);
  assert.match(h.root.notices.join('|'), /selection changed/);
});

function placeKeys(h) {
  // The key buttons sit at their frame in the row, 22px apart per lane, like the real grid; rectangles follow whatever is currently drawn.
  Node.prototype.getBoundingClientRect = function () {
    if (!/native-motion-property-key/.test(this.className || '')) return { left: 0, right: 0, top: 0, bottom: 0, width: 0, height: 0 };
    const x = (Number(this.dataset.frame) + 0.5) * h.root.FC - 4.5, y = Number.parseFloat(this.style.top) || 0;
    return { left: x, right: x + 9, top: y, bottom: y + 9, width: 9, height: 9 };
  };
}
const boxes = (h) => h.doc.body.children.filter((n) => n.className === 'motion-keysel-box');
const twoRows = () => {
  const target = { contextId: 'scene-root', layerUid: 'alpha' };
  return { propertyTracks: [{ target, property: 'opacity', dimension: 1, items: [{ frame: 2, v: [50], color: '#e8b64c' }, { frame: 7, v: [75] }] }, { target, property: 'position', dimension: 2, items: [{ frame: 4, v: [3, 7] }] }] };
};

test('a tinted key carries the baseline tint class and colour; the tint is part of what the grid redraws', async () => {
  const h = await harness(twoRows());
  const [tinted, plain] = h.keyNodes();
  assert.equal(tinted.classes.has('tinted'), true);
  assert.equal(plain.classes.has('tinted'), false);
  assert.equal(tinted.style['--key-color'], '#e8b64c');
  assert.equal(plain.style['--key-color'], undefined);
});

test('#2377: a connector bar joins two consecutive keys whose value changes, tinted only when both carry the same colour; a press selects both end keys', async () => {
  const target = { contextId: 'scene-root', layerUid: 'alpha' };
  const h = await harness({ propertyTracks: [{ target, property: 'opacity', dimension: 1, items: [
    { frame: 1, v: [10], color: '#e8b64c' }, { frame: 4, v: [20], color: '#e8b64c' }, { frame: 6, v: [20] }, { frame: 9, v: [30], color: '#e8b64c' }, { frame: 11, v: [40], color: '#111111' }] }] });
  const bars = () => h.grid.querySelectorAll('.native-key-connect');
  // 1->4 changes (same colour: tinted); 4->6 holds the value (no bar); 6->9 changes (one end uncoloured: default); 9->11 changes (two colours: a boundary, default).
  assert.deepEqual(bars().map((b) => [b.dataset.keyFrom, b.dataset.keyTo, b.style.left, b.style.width, b.classes.has('tinted'), b.style['--key-color']]),
    [['1', '4', '15px', '30px', true, '#e8b64c'], ['6', '9', '65px', '30px', false, undefined], ['9', '11', '95px', '20px', false, undefined]]);
  assert.equal(h.grid.querySelectorAll('.native-key-durblock').length, 0, 'below 18px per frame no duration blocks, as the baseline');
  const before = bars()[0];
  await before.fire('mousedown', { button: 0 });
  assert.equal(h.keyNodes().filter((n) => n.dataset.selected === 'true').map((n) => n.dataset.frame).join(), '1,4');
  assert.equal(bars().find((b) => b.dataset.keyFrom === '1').classes.has('sel'), true, 'both end keys selected: the bar reads selected');
});

test('#2377: a press on a connector moves the playhead to its first key, like the baseline goToFrame(keyA.frame), and a refused move is reported', async () => {
  const target = { contextId: 'scene-root', layerUid: 'alpha' };
  const h = await harness({ propertyTracks: [{ target, property: 'opacity', dimension: 1, items: [
    { frame: 1, v: [10] }, { frame: 4, v: [20] }, { frame: 8, v: [30] }] }] });
  const jumps = []; h.root.goToFrame = (frame) => { jumps.push(frame); return Promise.resolve(); };
  const bar = (from) => h.grid.querySelectorAll('.native-key-connect').find((b) => b.dataset.keyFrom === from);
  await bar('4').fire('mousedown', { button: 0 });
  assert.deepEqual(jumps, [4], 'the playhead goes to the first end key');
  assert.equal(h.keyNodes().filter((n) => n.dataset.selected === 'true').map((n) => n.dataset.frame).join(), '4,8');
  // A failing move is reported and never throws out of the press.
  h.root.goToFrame = () => Promise.reject(new Error('refused'));
  h.root.notices.length = 0;
  await bar('1').fire('mousedown', { button: 0 });
  await new Promise((r) => setTimeout(r, 0));
  assert.match(h.root.notices.join('|'), /playhead could not move/);
});

test('#2377: dragging a connector moves both end keys with ONE shift; Alt+drag retimes the second key alone and selects the pair again', async () => {
  const target = { contextId: 'scene-root', layerUid: 'alpha' };
  const h = await harness({ propertyTracks: [{ target, property: 'opacity', dimension: 1, items: [
    { frame: 1, v: [10] }, { frame: 4, v: [20] }, { frame: 8, v: [30] }] }] });
  const edits = []; h.root.NemoNativeMotionKeyGesture = KeyGesture; h.root.NemoNativeMotionConnectorDrag = require('../src/js/adapters/native-motion-connector-drag.js');
  h.ports.editSelectedKeys = (a) => { edits.push([a, h.keyNodes().filter((n) => n.dataset.selected === 'true').map((n) => Number(n.dataset.frame))]); return Promise.resolve(true); };
  const bar = () => h.grid.querySelectorAll('.native-key-connect').find((b) => b.dataset.keyFrom === '1');
  await bar().fire('mousedown', { button: 0, clientX: 100 });
  h.doc.fire('mousemove', { clientX: 120, metaKey: true });
  assert.deepEqual(h.keyNodes().filter((n) => n.dataset.selected === 'true').map((n) => n.style.transform), ['translateX(20px)', 'translateX(20px)']);
  h.doc.fire('mouseup', { clientX: 120 });
  assert.deepEqual(edits, [[{ kind: 'shift', delta: 2 }, [1, 4]]], 'both end keys moved by one shift');
  edits.length = 0;
  await bar().fire('mousedown', { button: 0, clientX: 100, altKey: true });
  h.doc.fire('mousemove', { clientX: 120, metaKey: true });
  assert.deepEqual(h.keyNodes().map((n) => n.style.transform || ''), ['', '', ''].map((_, i) => (i === 1 ? 'translateX(20px)' : '')));
  h.doc.fire('mouseup', { clientX: 120 });
  await new Promise((r) => setTimeout(r, 0));
  assert.deepEqual(edits, [[{ kind: 'shift', delta: 2 }, [4]]], 'only the second key moved');
  assert.equal(h.commands().length, 0);
});

test('the selection box appears over keys on two rows and a skew drag commits ONE warp; Alt + dragging a selected key skews like the bottom edge', async () => {
  const h = await harness(twoRows());
  placeKeys(h);
  const edits = []; h.root.NemoNativeMotionKeyGesture = KeyGesture; h.root.NemoNativeMotionKeyBox = KeyBox;
  h.ports.editSelectedKeys = (a, o) => { edits.push([a, o]); return Promise.resolve(true); };
  h.keyNodes()[0].fire('mousedown', { button: 0 });
  h.doc.fire('mouseup', {});
  assert.equal(boxes(h).length, 0, 'one key is no box');
  h.keyNodes().find((n) => n.dataset.keyTrack.includes('position')).fire('mousedown', { button: 0, ctrlKey: true });
  assert.equal(boxes(h).length, 1, 'keys on two property rows earn the box');
  const box = boxes(h)[0];
  assert.deepEqual(box.children.map((c) => c.className.replace('motion-keysel-', '')), ['fill', 'edge motion-keysel-edge-top', 'edge motion-keysel-edge-bottom', 'edge motion-keysel-edge-left', 'edge motion-keysel-edge-right']);
  box.children[1].fire('mousedown', { clientX: 100 });
  h.doc.fire('mousemove', { clientX: 140 });
  assert.deepEqual(edits, [], 'nothing is written while dragging');
  h.doc.fire('mouseup', { clientX: 140 });
  assert.deepEqual(edits.map((e) => e[0]), [{ kind: 'warp', mode: 'top', total: 4 }]);
  const at = { contextId: 'scene-root', layerUid: 'alpha' };
  assert.deepEqual([{ target: at, property: 'position' }, { target: at, property: 'opacity' }].sort(edits[0][1].order).map((t) => t.property), ['opacity', 'position'], 'rows are top to bottom as drawn');
  assert.equal(h.commands().length, 0, 'the gesture reaches the key route, never a layer range write');
  // Alt + dragging an already selected key: the bottom edge's skew.
  edits.length = 0;
  h.keyNodes().find((n) => n.dataset.selected === 'true').fire('mousedown', { button: 0, altKey: true, clientX: 100 });
  h.doc.fire('mousemove', { clientX: 120, metaKey: true });
  h.doc.fire('mouseup', { clientX: 120 });
  assert.deepEqual(edits.map((e) => e[0]), [{ kind: 'warp', mode: 'bottom', total: 2 }]);
  // Back to one selected key: the box goes.
  h.keyNodes()[1].fire('mousedown', { button: 0 });
  h.doc.fire('mouseup', {});
  assert.equal(boxes(h).length, 0);
  delete Node.prototype.getBoundingClientRect;
});

test('dragging the grabbed key snaps to the work area with a guide line and commits the snapped shift; Cmd/Ctrl drags free', async () => {
  const h = await harness({ propertyKeys: [3, 6] });
  placeKeys(h);
  const wrap = h.doc.createElement('div'); h.doc.body.appendChild(wrap);
  h.doc.getElementById = (id) => (id === 'fg-wrap' ? wrap : wrap.children.find((c) => c.id === id) || null);
  h.root.state.waOut = 11;
  const edits = []; h.root.NemoNativeMotionKeyGesture = KeyGesture; h.root.NemoNativeMotionKeyBox = KeyBox;
  h.ports.editSelectedKeys = (a) => { edits.push(a); return Promise.resolve(true); };
  h.keyNodes()[0].fire('mousedown', { button: 0, clientX: 100 });
  h.doc.fire('mousemove', { clientX: 170 }); // 7 frames: 3 -> 10, one frame from the work area end at 11
  assert.equal(wrap.children[0].id, 'motion-snap-guide');
  assert.equal(wrap.children[0].dataset.label, 'Fin zone · 12');
  assert.equal(wrap.children[0].style.left, '115px');
  h.doc.fire('mouseup', { clientX: 170 });
  assert.deepEqual(edits, [{ kind: 'shift', delta: 8 }]);
  assert.equal(wrap.children.length, 0, 'the guide is gone after the drop');
  h.keyNodes()[0].fire('mousedown', { button: 0, clientX: 100 });
  h.doc.fire('mousemove', { clientX: 170, metaKey: true });
  h.doc.fire('mouseup', { clientX: 170, metaKey: true });
  assert.deepEqual(edits.pop(), { kind: 'shift', delta: 7 }, 'Cmd disables the snap');
  delete Node.prototype.getBoundingClientRect;
});

test('#2377 a Time Remap key is a snap candidate for a key drag, as the baseline addTrack(ld.timeRemap)', async () => {
  const h = await harness({ propertyKeys: [3, 6] });
  placeKeys(h);
  const wrap = h.doc.createElement('div'); h.doc.body.appendChild(wrap);
  h.doc.getElementById = (id) => (id === 'fg-wrap' ? wrap : wrap.children.find((c) => c.id === id) || null);
  h.root.state.waOut = 39;
  const edits = []; h.root.NemoNativeMotionKeyGesture = KeyGesture; h.root.NemoNativeMotionKeyBox = KeyBox;
  h.ports.editSelectedKeys = (a) => { edits.push(a); return Promise.resolve(true); };
  h.root.NemoNativeTimeRemapKeys = require('../src/js/adapters/native-time-remap-keys.js');
  h.root.SM = { timeRemapKeyFacts: (li) => (li === 1 ? { keyCount: 1, keyAtFrame: false, value: 0, keys: [{ frame: 10, value: 0 }] } : null) };
  Range.refreshKeys(h.root);
  h.keyNodes()[0].fire('mousedown', { button: 0, clientX: 100 });
  h.doc.fire('mousemove', { clientX: 160 }); // 6 frames: 3 -> 9, one frame from the remap key at 10
  assert.equal(wrap.children[0].dataset.label, 'Clé · 11');
  h.doc.fire('mouseup', { clientX: 160 });
  assert.deepEqual(edits, [{ kind: 'shift', delta: 7 }]);
  h.root.SM = {}; Range.refreshKeys(h.root);
  h.keyNodes()[0].fire('mousedown', { button: 0, clientX: 100 });
  h.doc.fire('mousemove', { clientX: 160 });
  h.doc.fire('mouseup', { clientX: 160 });
  assert.deepEqual(edits.pop(), { kind: 'shift', delta: 6 }, 'without the remap lane nothing is near');
  delete Node.prototype.getBoundingClientRect;
});

test('the key menu lists the colour palette and the per-key lock rows, and reaches the key route with one edit each', async () => {
  const h = await harness({ propertyKeys: [2, 7, 10] });
  const edits = []; h.root.NemoNativeMotionKeyGesture = KeyGesture;
  h.ports.editSelectedKeys = (a) => { edits.push(a); return Promise.resolve(true); };
  h.keyNodes()[0].fire('mousedown', { button: 0 }); h.keyNodes()[1].fire('mousedown', { button: 0, ctrlKey: true });
  h.keyNodes()[1].fire('contextmenu', { clientX: 40, clientY: 50, button: 2 });
  const menu = h.root.menus.pop();
  assert.ok(menu.items.some((i) => i.label === 'Lock keyframes on:' && i.disabled));
  menu.items.find((i) => i.label === '   • the out point').action();
  assert.deepEqual(edits, [{ kind: 'lockTo', mode: 'out' }]);
  menu.items.find((i) => i.label === 'Color the keys…').action();
  const palette = h.root.menus.pop();
  assert.deepEqual([palette.x, palette.y], [48, 58], 'the palette opens beside the click');
  palette.items.find((i) => i.label === 'Pink').action();
  assert.deepEqual(edits.pop(), { kind: 'color', color: '#ff6b8b' });
  palette.items.find((i) => i.label === 'Remove the color').action();
  assert.deepEqual(edits.pop(), { kind: 'color', color: null });
});

// Cyrill's mockup: an open layer's links and Transform lines come before its property rows, on both panels.
test('the timeline rows adapter head lines are reserved on both panels and shift the key lanes',async()=>{
 const target={contextId:'scene-root',layerUid:'alpha'},h=await harness({propertyTracks:[{target,property:'position',dimension:2,items:[{frame:3,v:[1,2]},{frame:9,v:[4,5]}]}]});
 h.root.NemoNativeMotionTimelineRows={collapsed:()=>false,lanes:(root,tracks,label)=>({labels:['Links','Transform'].concat(tracks.map(label)),lane:(t)=>2+tracks.indexOf(t)}),decorate:()=>{}};
 Range.refreshKeys(h.root);
 assert.equal(h.rows()[0].style.height,'96px');assert.equal(h.leftRows[0].style.height,'96px');
 assert.deepEqual(h.leftRows[0].children[0].children.map(n=>n.textContent),['alpha','Links','Transform','position']);
 assert.deepEqual(h.keyNodes().map(n=>n.style.top),['79px','79px']);
});

// Cyrill's mockup: a property with an enabled expression is followed by its expression line; the next property moves down one lane.
test('an expression line reserved by the timeline rows adapter moves the following lanes down on both panels',async()=>{
 const target={contextId:'scene-root',layerUid:'alpha'},h=await harness({propertyTracks:[{target,property:'position',dimension:2,items:[{frame:3,v:[1,2]}]},{target,property:'rotation',dimension:1,items:[{frame:9,v:[4]}]}]});
 const Rows=require('../src/js/adapters/native-motion-timeline-rows.js'),real=Rows.lanes;
 h.root.NemoNativeMotionTimelineRows={collapsed:()=>false,decorate:()=>{},lanes:(root,tracks,label)=>{const l=real({state:{appMode:'other'}},tracks,label);const labels=['Links','Transform'],at=new Map();
  tracks.forEach((t)=>{at.set(t,labels.length);labels.push(l.labels[l.lane(t)]);if(t.property==='position')labels.push('Expression: position');});return {labels,lane:(t)=>at.get(t)};}};
 Range.refreshKeys(h.root);
 assert.equal(h.rows()[0].style.height,'144px');assert.equal(h.leftRows[0].style.height,'144px');
 assert.deepEqual(h.leftRows[0].children[0].children.map(n=>n.textContent),['alpha','Links','Transform','position','Expression: position','rotation']);
 assert.deepEqual(h.keyNodes().map(n=>n.style.top),['79px','127px']);
});
