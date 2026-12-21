'use strict';
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const UI=require('../src/js/adapters/native-object-ui.js'),Binding=require('../src/js/adapters/native-motion-property-binding.js'),SDK=require('../src/js/adapters/native-application.js');
const fixture=require('../engineering/application/examples/native-property-metadata-v1/cases.json');
const clone=structuredClone;
class Node{
 constructor(doc,tag){this.ownerDocument=doc;this.tagName=tag.toUpperCase();this.children=[];this.parentNode=null;this.style={};this.dataset={};this.attrs={};this.listeners=new Map();this._text='';this.value='';this.classes=new Set();this.classList={add:x=>this.classes.add(x),remove:x=>this.classes.delete(x),contains:x=>this.classes.has(x),toggle:(x,on)=>{if(on===undefined)on=!this.classes.has(x);on?this.classes.add(x):this.classes.delete(x);return on;}};}
 set textContent(v){this.replaceChildren();this._text=String(v);}get textContent(){return this._text+this.children.map(c=>c.textContent).join('');}
 appendChild(n){if(n.parentNode)n.parentNode.removeChild(n);n.parentNode=this;this.children.push(n);return n;}
 removeChild(n){const i=this.children.indexOf(n);if(i<0)throw Error('not child');this.children.splice(i,1);n.parentNode=null;return n;}
 insertBefore(n,next){if(n.parentNode)n.parentNode.removeChild(n);const i=next?this.children.indexOf(next):this.children.length;if(i<0)throw Error('missing next');this.children.splice(i,0,n);n.parentNode=this;return n;}
 replaceChildren(...nodes){this.children.forEach(n=>n.parentNode=null);this.children=[];this._text='';nodes.forEach(n=>this.appendChild(n));}
 get nextSibling(){if(!this.parentNode)return null;const c=this.parentNode.children;return c[c.indexOf(this)+1]||null;}
 querySelector(selector){return tree(this).slice(1).find(n=>selector[0]==='.'&&String(n.className||'').split(' ').includes(selector.slice(1)))||null;}
 setAttribute(k,v){this.attrs[k]=String(v);}contains(n){for(;n;n=n.parentNode)if(n===this)return true;return false;}
 addEventListener(type,fn,capture=false){if(!this.listeners.has(type))this.listeners.set(type,[]);if(!this.listeners.get(type).some(e=>e.fn===fn&&e.capture===!!capture))this.listeners.get(type).push({fn,capture:!!capture});}
 removeEventListener(type,fn,capture=false){this.listeners.set(type,(this.listeners.get(type)||[]).filter(e=>e.fn!==fn||e.capture!==!!capture));}
 focus(){this.ownerDocument.activeElement=this;return this.fire('focus');}
 async fire(type,extra={}){let stop=false,immediate=false;const event={type,target:this,defaultPrevented:false,preventDefault(){this.defaultPrevented=true;},stopPropagation(){stop=true;},stopImmediatePropagation(){stop=true;immediate=true;},...extra};
  const path=[];for(let n=this;n;n=n.parentNode)path.push(n);
  async function phase(node,capture){event.currentTarget=node;immediate=false;for(const e of [...node.listeners.get(type)||[]])if(e.capture===capture&&!immediate)await e.fn.call(node,event);}
  for(const n of path.slice().reverse()){await phase(n,true);if(stop)return event;}
  for(const n of path){await phase(n,false);if(stop)return event;}
  return event;
 }
}
function document(){const doc=new Node(null,'#document');doc.ownerDocument=doc;doc.activeElement=null;doc.createElement=tag=>new Node(doc,tag);doc.createComment=()=>new Node(doc,'#comment');doc.body=doc.createElement('body');doc.appendChild(doc.body);doc.getElementById=function(id){function find(n){if(n.id===id)return n;for(const c of n.children){const found=find(c);if(found)return found;}return null;}return find(doc);};return doc;}
function tree(n){return[n,...n.children.flatMap(tree)];}

const tick=()=>new Promise(r=>setImmediate(r));
const motion=fs.readFileSync(path.join(__dirname,'../src/js/motion.js'),'utf8');
function host(options={}){
 const doc=document();doc.querySelector=()=>doc.modal||null;doc.readyState='complete';
 const ids=['props-panel','layer-list','frame-hdr','frame-grid','motion-props-sec','motion-props-body','drawing-canvas'];
 const nodes=Object.fromEntries(ids.map(id=>{const n=doc.createElement('div');n.id=id;return [id,n];}));
 for(const id of ['props-panel','layer-list','frame-hdr','frame-grid','drawing-canvas'])doc.body.appendChild(nodes[id]);
 nodes['props-panel'].appendChild(nodes['motion-props-sec']);const header=doc.createElement('div');header.className='phdr';nodes['motion-props-sec'].appendChild(header);nodes['motion-props-sec'].appendChild(nodes['motion-props-body']);
 const old=doc.createElement('span');old.textContent='legacy inspector';nodes['motion-props-body'].appendChild(old);
 const first=fixture.cases.find(c=>c.expectedResult),q=first.request;
 let info={instanceId:q.instanceId,documentId:q.documentId,lifecycleGeneration:1,contentRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,totalFrames:21,canvasW:320,canvasH:180,fps:24,layers:[{layerUid:'L0',name:'Blue',visible:true},{layerUid:'L1',name:'Red',visible:true}]},active=true,hold=!!options.hold,nonce=0,transportGeneration=0,ready=true;
 const root=options.root||{document:doc,state:{appMode:'motion',activeLayerIdx:0,activeSymbolId:null,currentFrame:0},_layerSel:[0],NemoNativeObjectUI:UI,NemoNativeMotionBinding:options.omitBinding?null:Binding},calls=[],waiting=[],menus=[],storage={},notices=[];
 Object.assign(root,{document:doc,NemoNativeObjectUI:UI,NemoNativeMotionBinding:options.omitBinding?null:Binding});root.state.appMode='motion';root.state.activeSymbolId=null;root._layerSel=[0];
 if(!options.root)Object.defineProperty(root.state,'layers',{get(){throw Error('LEGACY HOLDER READ');}});
 const receipt=()=>({...info,available:ready,kind:'native-object',presentation:{...info,owner:'native',status:ready?'presented':'pending',frame:root.state.currentFrame}});
 const session={isActive:()=>active,blocksLegacy:()=>true,info:()=>info,readPresentedObjectSession:receipt};
 const targets=fixture.cases.filter(c=>['targets-small-first-page','targets-next-page-deduplicates-authored-frames-excludes-reference-only'].includes(c.name)).flatMap(c=>clone(c.expectedResult.items));
 if(options.extraTargets)targets.push(...clone(options.extraTargets));
 const authored=fixture.cases.filter(c=>c.documentVariant==='authored-facts').flatMap(c=>c.expectedResult.items),rows=fixture.propertyPageOracle.map(row=>clone(authored.find(v=>v.property===row.property)||row));
 const categories=clone(first.expectedResult.unavailableCategories);
 function reply(request){const selector=request.payload,view=selector.view,list=view.kind==='targets'?targets:rows;
  let count=Math.min(view.limit,5,list.length-view.offset),result;
  do{result={instanceId:request.instanceId,documentId:request.documentId,atRevision:selector.atRevision,documentSnapshotId:selector.documentSnapshotId,kind:view.kind,target:view.kind==='targets'?null:clone(view.target),items:clone(list.slice(view.offset,view.offset+count)),nextOffset:view.offset+count<list.length?view.offset+count:null,unavailableCategories:categories};if(Buffer.byteLength(JSON.stringify(result))<=3072)break;count--;}while(count>0);
  return {apiVersion:2,requestId:request.requestId,instanceId:request.instanceId,documentId:request.documentId,contentRevision:selector.atRevision,ok:true,result};
 }
 const sdk=SDK.createNativeApplicationAdapter('ui',{dispatch(request){calls.push(clone(request));if(hold)return new Promise(resolve=>waiting.push({request,resolve}));return Promise.resolve(reply(request));}});
 const ports={currentSession:()=>session,projectionReady:value=>ready&&value===info,readTransportGeneration:()=>transportGeneration,
  readPropertyMetadata:async selector=>{assert.deepEqual(Object.keys(selector).sort(),['atRevision','documentId','documentSnapshotId','instanceId','view']);const response=await sdk.dispatch({apiVersion:2,requestId:'motion-'+(++nonce),instanceId:selector.instanceId,documentId:selector.documentId,operation:'query.document.object.property.metadata',payload:{atRevision:selector.atRevision,documentSnapshotId:selector.documentSnapshotId,view:selector.view}});if(!response.ok)throw Error('refused');return response.result;},
  selectLayer:(index,preserve,uid,expected)=>UI.select(root,info,index,preserve,uid,receipt(),ports),repaint:()=>UI.render(root,info,true,ports)};
 if(options.missingReader)delete ports.readPropertyMetadata;
 root.showContextMenu=(x,y,items)=>menus.push(items);root.showToast=message=>notices.push(message);
 const context=vm.createContext({window:root,document:doc,localStorage:{setItem:(k,v)=>storage[k]=v},PROP_LABEL:{position:'Position'},_motionFilterMode:options.preference||'all'});
 const a=motion.indexOf('  (function installNativeMotionMetadata(){'),b=motion.indexOf('  // Workspace continuity, restore half',a);assert.ok(a>0&&b>a);vm.runInContext(motion.slice(a,b),context);
 return {root,doc,nodes,header,old,calls,waiting,menus,notices,storage,ports,
  async settle(){await tick();const until=Date.now()+1500;while(/^Loading/.test(tree(nodes['motion-props-body']).find(n=>n.attrs.role==='status')?.textContent||'')){if(Date.now()>until)throw Error('Metadata did not settle');await new Promise(r=>setTimeout(r,1));}},
  paint:()=>UI.render(root,info,true,ports),rows:()=>tree(nodes['motion-props-body']).filter(n=>n.className==='lrow motion-prop-row'),
  button:label=>tree(nodes['motion-props-body']).find(n=>n.tagName==='BUTTON'&&n.textContent===label),
  stopwatch:(i=0)=>tree(nodes['motion-props-body']).filter(n=>/\bmotion-stopwatch\b/.test(n.className||''))[i],
  fx:(on=true)=>tree(nodes['motion-props-body']).find(n=>/\bmotion-expr-btn\b/.test(n.className||'')&&(!on||/\bon\b/.test(n.className))),
  funnel:()=>tree(nodes['motion-props-body']).find(n=>/\bmotion-filter-btn\b/.test(n.className||'')),
  async bake(node){await node.fire('contextmenu');const items=menus.pop();assert.ok(items&&items.length===1,'f(x) context menu offers exactly one Bake menu item');return items[0].action();},
  status:()=>tree(nodes['motion-props-body']).find(n=>n.attrs.role==='status')?.textContent,
  set hold(v){hold=v;},set ready(v){ready=v;},replace(){info={...info,lifecycleGeneration:info.lifecycleGeneration+1};},transport(){transportGeneration++;},release(){const item=waiting.shift();if(item)item.resolve(reply(item.request));},retire(){UI.restoreInspector(root);},set active(v){active=v;}};
}
test('actual ordinary Motion installer reaches visible existing inspector through native UI paint and SDK',async()=>{const h=host();h.paint();await h.settle();assert.ok(h.rows().length>5);assert.equal(h.nodes['motion-props-sec'].hidden,false);assert.equal(h.status(),'');assert.ok(h.stopwatch());assert.equal(tree(h.nodes['motion-props-body']).filter(n=>n.tagName==='BUTTON'&&n.textContent==='Keys').length,0);assert.ok(h.calls.every(c=>c.operation==='query.document.object.property.metadata'));assert.equal(h.header.listeners.get('contextmenu').length,1);h.retire();assert.deepEqual(h.nodes['motion-props-body'].children,[h.old]);});
test('every property row carries a stopwatch diamond and the sidebar has no Add key/Remove key/Enable/Disable animation text',async()=>{const h=host();h.paint();await h.settle();const body=tree(h.nodes['motion-props-body']);
 const rows=h.rows(),counts=rows.map(row=>tree(row).filter(n=>/\bmotion-stopwatch\b/.test(n.className||'')).length);assert.ok(rows.length>0);assert.ok(counts.every(c=>c<=1));assert.ok(counts.filter(c=>c===1).length>=1);
 assert.doesNotMatch(body.map(n=>n.textContent).join('\n'),/Add key|Remove key|Enable animation|Disable animation/);assert.equal(body.filter(n=>/native-motion-property-actions/.test(n.className||'')).length,0);h.retire();});
test('repeated frame paints retain controls, focus and one header listener',async()=>{const h=host();h.paint();await h.settle();const pick=h.stopwatch(),before=h.calls.length;await pick.focus();h.root.state.currentFrame=10;h.paint();await h.settle();assert.equal(h.calls.length,before);assert.equal(h.doc.activeElement,pick);assert.equal(h.header.listeners.get('contextmenu').length,1);h.retire();assert.equal(h.header.listeners.get('contextmenu').length,0);});
test('document capture routes P Shift R and U with no legacy bubble shortcut',async()=>{const h=host();let legacy=0;h.doc.addEventListener('keydown',()=>legacy++);h.paint();await h.settle();await h.doc.body.fire('keydown',{key:'p'});await h.settle();assert.equal(h.rows().length,1);assert.equal(h.rows()[0].dataset.property,'position');await h.doc.body.fire('keydown',{key:'r',shiftKey:true});await h.settle();assert.deepEqual([...new Set(h.rows().map(r=>r.dataset.property))],['position','rotation']);await h.doc.body.fire('keydown',{key:'u'});await h.settle();assert.equal(h.status(),'');assert.equal(legacy,0);assert.equal(tree(h.nodes['motion-props-body']).filter(n=>n.className==='native-motion-unavailable-group').length,4);h.retire();});
test('header filter dispatch uses ordinary preference and refuses unsupported facts',async()=>{const h=host();h.paint();await h.settle();await h.header.fire('contextmenu');assert.equal(h.menus.length,1);h.menus[0].find(i=>i.label==='expressions').action();await h.settle();assert.equal(h.rows().length,1);assert.equal(h.rows()[0].dataset.property,'xc_number');assert.equal(h.storage['nemo-motion-filter'],'expressions');h.menus[0].find(i=>i.label==='errors').action();await h.settle();assert.equal(h.rows().length,0);assert.equal(h.status(),'This Motion filter is unavailable.');h.retire();});
test('layer selection uses confirmed native UID and invalidates stale selected controls',async()=>{const h=host();h.paint();await h.settle();h.ports.selectLayer(1,false,'L1',h.ports.currentSession().info());h.paint();await h.settle();assert.equal(h.root.state.activeLayerIdx,1);assert.deepEqual(h.root._layerSel,[1]);assert.ok(h.calls.some(c=>c.payload.view.target?.layerUid==='L1'));const old=h.stopwatch(),count=h.calls.length;h.root._layerSel=[0];h.root.state.activeLayerIdx=0;h.paint();await h.settle();const after=h.calls.length;await old.fire('click',{altKey:true});assert.equal(h.calls.length,after);assert.ok(after>count);h.retire();});
test('the Path and Time rows mount under the layer name for the single active layer only and follow the panel lifecycle',async()=>{
 const h=host(),built=[],refreshed=[],disposed=[];
 h.root.NemoNativeMotionLayerLinkRows={build(root,target){const node=h.doc.createElement('div');node.className='native-motion-layer-link-rows';built.push({root,target});return {node,refresh(){refreshed.push(target.layerUid);},dispose(){disposed.push(target.layerUid);}};}};
 h.paint();await h.settle();
 assert.equal(built.length,1);assert.equal(built[0].root,h.root);assert.equal(built[0].target.layerUid,'L0');assert.equal(built[0].target.strokeId,undefined);assert.equal(typeof built[0].target.contextId,'string');
 const kids=tree(h.nodes['motion-props-body']),name=kids.findIndex(n=>n.className==='motion-props-layername'),rows=kids.findIndex(n=>n.className==='native-motion-layer-link-rows');
 assert.ok(name>=0&&rows===name+1,'the rows sit directly under the layer name');
 h.paint();await h.settle();assert.equal(built.length,1,'a frame-only paint keeps the same rows');assert.ok(refreshed.includes('L0'),'and re-reads them');
 h.root._layerSel=[0,1];h.paint();await h.settle();
 assert.equal(tree(h.nodes['motion-props-body']).filter(n=>n.className==='motion-props-layername').length,2,'two layers selected');assert.equal(built.length,1,'a multi-layer selection builds no rows');assert.equal(tree(h.nodes['motion-props-body']).filter(n=>n.className==='native-motion-layer-link-rows').length,0);
 h.retire();assert.ok(disposed.includes('L0'),'retiring the panel disposes the rows');
});
test('D18-B: the Expression controls entry joins the layer row slot with the binding pinned read and edit ports',async()=>{
 const h=host(),seen=[],disposed=[];
 h.root.NemoNativeMotionLayerLinkRows={build(){const node=h.doc.createElement('div');node.className='native-motion-layer-link-rows';return {node,refresh(){return true;},dispose(){disposed.push('link');}};}};
 h.root.NemoNativeMotionControlRows={build(root,ports,target){seen.push({root,ports,target});const node=h.doc.createElement('div');node.className='native-motion-control-rows';return {node,refresh(){return true;},dispose(){disposed.push('controls');}};},
  compose(root,a,b){const node=h.doc.createElement('div');node.className='native-motion-layer-rows';[a,b].forEach(x=>node.appendChild(x.node));return {node,refresh(){return true;},dispose(){a.dispose();b.dispose();}};}};
 h.paint();await h.settle();
 assert.equal(seen.length,1);assert.equal(seen[0].root,h.root);assert.equal(seen[0].target.layerUid,'L0');assert.equal(seen[0].target.strokeId,undefined);
 assert.deepEqual(Object.keys(seen[0].ports).sort(),['editProperty','query','readContext']);
 assert.ok(Object.values(seen[0].ports).every(f=>typeof f==='function'));
 const context=seen[0].ports.readContext();assert.equal(context.pin.documentId,h.ports.currentSession().info().documentId,'the context pin is the binding scope pin');
 const kids=tree(h.nodes['motion-props-body']),name=kids.findIndex(n=>n.className==='motion-props-layername'),slot=kids.findIndex(n=>n.className==='native-motion-layer-rows');
 assert.ok(name>=0&&slot===name+1,'one composed slot directly under the layer name');
 assert.equal(kids.filter(n=>n.className==='native-motion-control-rows').length,1);
 h.retire();assert.deepEqual(disposed.sort(),['controls','link']);
});
test('a throwing rows module cannot break the panel, which paints without them',async()=>{
 const h=host();h.root.NemoNativeMotionLayerLinkRows={build(){throw new Error('boom');}};
 h.paint();await h.settle();assert.ok(h.rows().length>5);assert.equal(h.status(),'');
 assert.equal(tree(h.nodes['motion-props-body']).filter(n=>n.className==='native-motion-layer-link-rows').length,0);h.retire();
});
test('editable/modified keys retain their normal route and no search input is rendered',async()=>{const h=host();h.paint();await h.settle();assert.equal(tree(h.nodes['motion-props-body']).filter(n=>n.attrs.type==='search'||n.type==='search').length,0);const search=tree(h.nodes['motion-props-body']).find(n=>n.tagName==='INPUT');assert.ok(search);const count=h.rows().length;let e=await search.fire('keydown',{key:'p'});assert.equal(e.defaultPrevented,false);e=await h.doc.body.fire('keydown',{key:'p',metaKey:true});assert.equal(e.defaultPrevented,false);h.retire();});
for(const kind of ['replacement','transport','presentation','frame','selection','retirement'])test('late SDK metadata cannot publish after '+kind,async()=>{const h=host({hold:true});h.paint();await tick();assert.equal(h.waiting.length,1);if(kind==='replacement')h.replace();if(kind==='transport')h.transport();if(kind==='presentation')h.ready=false;if(kind==='frame')h.root.state.currentFrame=10;if(kind==='selection')h.root._layerSel=[1];if(kind==='retirement')h.retire();h.hold=false;h.release();await tick();assert.equal(h.rows().length,0);if(kind==='retirement')assert.deepEqual(h.nodes['motion-props-body'].children,[h.old]);h.retire();});
test('missing SDK read port stays unavailable without showing legacy inspector rows',async()=>{const h=host({missingReader:true});h.paint();await h.settle();assert.equal(h.calls.length,0);assert.equal(h.rows().length,0);assert.equal(h.nodes['motion-props-sec'].hidden,true);assert.match(h.nodes['props-panel'].textContent,/Native Motion property metadata is unavailable/);h.retire();});
test('direct ordinary render call cannot read legacy holders during native ownership',async()=>{const h=host();h.paint();await h.settle();const a=motion.indexOf('  function renderMotionPropsPanel() {'),b=motion.indexOf("    body.innerHTML = '';",a);assert.ok(a>0&&b>a);const fn=motion.slice(a,b)+"throw Error('LEGACY FALLTHROUGH');}";vm.runInContext(fn,vm.createContext({window:h.root,document:h.doc,n20AllowLegacyWrite:()=>false}));const context=vm.createContext({window:h.root,document:h.doc,n20AllowLegacyWrite:()=>false});vm.runInContext(fn+';renderMotionPropsPanel();',context);h.retire();});

test('stale header menu cannot change preferences after selection or ownership changes',async()=>{const h=host();h.paint();await h.settle();await h.header.fire('contextmenu');h.root._layerSel=[1];h.menus[0].find(i=>i.label==='animated').action();assert.equal(h.storage['nemo-motion-filter'],undefined);h.retire();});
test('leaving Motion restores previous DOM and removes all owned listeners; return binds once',async()=>{const h=host();h.paint();await h.settle();h.root.state.appMode='drawing';h.paint();assert.deepEqual(h.nodes['motion-props-body'].children,[h.old]);assert.equal(h.header.listeners.get('contextmenu').length,0);h.root.state.appMode='motion';h.paint();await h.settle();assert.ok(h.rows().length>5);assert.equal(h.header.listeners.get('contextmenu').length,1);h.retire();});
test('unpresented native session cannot start metadata reads',async()=>{const h=host();h.ready=false;assert.throws(()=>h.paint(),/uncorrelated/);assert.equal(h.calls.length,0);h.retire();});

test('actual drawing canvas is an accepted reveal focus and modal capture prevents legacy routing',async()=>{const h=host();h.paint();await h.settle();const e=await h.nodes['drawing-canvas'].fire('keydown',{key:'p'});await h.settle();assert.equal(e.defaultPrevented,true);assert.equal(h.rows().length,1);let legacy=0;h.doc.addEventListener('keydown',()=>legacy++);h.doc.modal=h.doc.createElement('dialog');await h.nodes['drawing-canvas'].fire('keydown',{key:'r'});await h.settle();assert.equal(h.rows()[0].dataset.property,'position');assert.equal(legacy,0);h.retire();});
test('external inspector DOM replacement retires old controls and builds one current binding',async()=>{const h=host();h.paint();await h.settle();const old=h.stopwatch();h.nodes['motion-props-body'].replaceChildren();h.paint();await h.settle();assert.ok(h.rows().length>5);assert.equal(h.header.listeners.get('contextmenu').length,1);assert.equal(old.listeners.get('click').length,0);h.retire();});
test('unselected reveal uses all native layers and preserves multiple selected targets',async()=>{const h=host();h.root._layerSel=[];h.paint();await h.settle();await h.doc.body.fire('keydown',{key:'p'});await h.settle();assert.equal(h.rows().length,2);assert.deepEqual(h.rows().map(r=>JSON.parse(r.dataset.targetKey)[1]),['L0','L1']);h.root._layerSel=[1,0];h.paint();await h.settle();await h.doc.body.fire('keydown',{key:'r'});await h.settle();assert.equal(h.rows().length,2);assert.ok(h.rows().every(r=>r.dataset.property==='rotation'));h.retire();});

test('actual A S T reveal routes and E M remain explicitly unavailable',async()=>{const h=host();h.paint();await h.settle();for(const [key,property] of [['a','anchor'],['s','scale'],['t','opacity']]){await h.doc.body.fire('keydown',{key});await h.settle();assert.equal(h.rows().length,1);assert.equal(h.rows()[0].dataset.property,property);}for(const key of ['e','m']){await h.doc.body.fire('keydown',{key});await h.settle();assert.equal(h.status(),'This Motion reveal is unavailable.');}h.retire();});
test('module absence leaves the native inspector unavailable and never activates legacy metadata',async()=>{const h=host({omitBinding:true});h.paint();await h.settle();assert.equal(h.calls.length,0);assert.equal(h.rows().length,0);assert.equal(h.nodes['motion-props-sec'].hidden,true);assert.match(h.nodes['props-panel'].textContent,/Native Motion property values and edits are unavailable/);const a=motion.indexOf('  function renderMotionPropsPanel() {'),b=motion.indexOf("    body.innerHTML = '';",a),context=vm.createContext({window:h.root,document:h.doc,n20AllowLegacyWrite:()=>false});vm.runInContext(motion.slice(a,b)+"throw Error('LEGACY FALLTHROUGH');};renderMotionPropsPanel();",context);assert.equal(h.calls.length,0);h.retire();});
test('duplicate native Motion registration is rejected',()=>{const h=host();assert.throws(()=>UI.bindMotion(h.root,{render(){return {retire(){}};},retire(){}}),/already bound/);h.retire();});

test('direct public reveal entrypoints consume native ownership even with missing binding',async()=>{const h=host({omitBinding:true}),a=motion.indexOf('  function routeNativeMotionRead('),b=motion.indexOf('  function handlePropShortcut(',a),helper=motion.slice(a,b);const ctx=vm.createContext({window:h.root,state:h.root.state,PROP_SHORTCUT:{p:'position'},n20AllowLegacyWrite:()=>false});for(const [name,end] of [['handlePropShortcut','    // Filtering'],['handleRevealAnimatedShortcut','    // U is a TOGGLE'],['handleRevealEffectsShortcut','    return revealByLayerPredicate'],['handleRevealMattesShortcut','    return revealByLayerPredicate']]){const start=motion.indexOf('  function '+name+'('),finish=motion.indexOf(end,start);assert.ok(start>0&&finish>start);vm.runInContext(helper+motion.slice(start,finish)+"throw Error('LEGACY FALLTHROUGH');}",ctx);let consumed;assert.doesNotThrow(()=>{consumed=vm.runInContext(name+"('p',false)",ctx);});assert.equal(consumed,true);}h.retire();});
async function ordinaryProjectHost(){
 const {createRequire}=require('node:module'),ownerPath=path.join(__dirname,'native-object-project-desktop-ports.test.cjs'),ownerSource=fs.readFileSync(ownerPath,'utf8');
 const makeOwner=new Function('require',ownerSource.slice(0,ownerSource.indexOf('\ntest('))+';return fixture;')(createRequire(ownerPath));
 const f=makeOwner();await f.open();const h=host({root:f.root}),Project=require('../src/js/adapters/native-object-project.js'),before=f.session.info();
 f.root.NemoNativeObjectProject=Project;require('../src/js/bootstrap/native-opacity-application.js').bindObjectUI(f.root);
 f.mutateReply(reply=>{const request=f.calls.at(-1).r;if(request.operation!=='query.document.object.property.metadata')return;const v=request.payload.view,list=v.kind==='targets'?[{kind:'context',contextId:'scene-root'},{kind:'layer',target:{contextId:'scene-root',layerUid:'drawing'}}]:fixture.propertyPageOracle.slice(0,5);reply.result={instanceId:request.instanceId,documentId:request.documentId,atRevision:request.payload.atRevision,documentSnapshotId:request.payload.documentSnapshotId,kind:v.kind,target:v.kind==='targets'?null:v.target,items:clone(list.slice(v.offset,v.offset+v.limit)),nextOffset:null,unavailableCategories:clone(fixture.cases.find(c=>c.expectedResult).expectedResult.unavailableCategories)};});
 return {f,h,Project,before};
}
test('ordinary UI paint and public reveal use actual sole Project cached port and SDK owner request IDs',async()=>{
 const {f,h,Project,before}=await ordinaryProjectHost();
 assert.equal(Project.paintUI(f.root,false),true);await h.settle();assert.equal(h.rows().length,5);assert.equal(h.status(),'');assert.ok(h.stopwatch());
 await h.doc.body.fire('keydown',{key:'p'});await h.settle();assert.equal(h.rows().length,1);assert.equal(h.rows()[0].dataset.property,'position');assert.equal(Project.desktop(f.root),f.session);assert.strictEqual(f.session.info(),before);assert.equal(f.transports.length,1);
 const queries=f.calls.filter(c=>c.r?.operation==='query.document.object.property.metadata');assert.ok(queries.length>=2);assert.ok(queries.every(c=>/^project-metadata-/.test(c.r.requestId)&&!('expectedRevision'in c.r)));assert.ok(f.calls.every(c=>!c.r?.operation?.startsWith('command.')));h.retire();
});

test('ordinary Motion inspector recovers automatically when the requested frame finishes presenting',async()=>{
 const {f,h,Project,before}=await ordinaryProjectHost();
 h.nodes['drawing-canvas'].getBoundingClientRect=()=>({left:20.5,top:30.25,width:320.5,height:180.25});
 try{
  assert.equal(Project.paintUI(f.root,false),true);await h.settle();
  assert.equal(h.rows().length,5);
  for(const frame of [1,0]){
   let release;const wait={promise:new Promise(resolve=>{release=resolve;})};
   f.previewGate(wait);f.root.state.currentFrame=frame;
   const preview=f.session.presentPreview(frame);await tick();
   assert.equal(f.session.readPresentedObjectSession(),null);
   assert.equal(Project.paintUI(f.root,true),true);await h.settle();
   assert.equal(h.rows().length,0);assert.match(h.status(),/unavailable/);
   release();await preview;f.previewGate(null);
   await new Promise(resolve=>setTimeout(resolve,0));await h.settle();
   // No extra paint, keypress or selection after native completion.
   assert.equal(h.rows().length,5);
   assert.equal(h.header.listeners.get('contextmenu').length,1);
   assert.equal(f.session.readPresentedObjectSession().presentation.frame,frame);
   assert.strictEqual(f.session.info(),before);
  }
  assert.ok(f.calls.every(c=>!c.r?.operation?.startsWith('command.')));
  let release;f.previewGate({promise:new Promise(resolve=>{release=resolve;})});
  f.root.state.currentFrame=1;const retiredPreview=f.session.presentPreview(1);await tick();
  h.retire();const reads=f.calls.filter(c=>c.r?.operation==='query.document.object.property.metadata').length;
  release();await retiredPreview;await new Promise(resolve=>setTimeout(resolve,0));await h.settle();
  assert.deepEqual(h.nodes['motion-props-body'].children,[h.old]);
  assert.equal(h.header.listeners.get('contextmenu').length,0);
  assert.equal(f.calls.filter(c=>c.r?.operation==='query.document.object.property.metadata').length,reads);
 }finally{h.retire();}
});

test('ordinary Motion hooks expose known cleared selection only after native editor retirement',async()=>{
 const h=host();assert.equal(typeof UI.readSelectedMotionKeys,'function');
 const ordinary=Binding.createOrdinary(h.root,{});const info=h.ports.currentSession().info();assert.equal(ordinary.captureSelectedKeys(info),null,'Motion with no qualified editor is unknown');
 h.root.state.appMode='animation';const cleared=ordinary.captureSelectedKeys(info);assert.deepEqual(cleared.keys,[]);assert.equal(cleared.isCurrent(),true);
 ordinary.dispose();assert.equal(cleared.isCurrent(),false);assert.equal(ordinary.captureSelectedKeys(info),null);h.retire();
});


test('actual ordinary Drawing paint retires native keys and exposes only a current known-cleared selection',async()=>{
 const h=host();h.paint();await h.settle();h.root.state.appMode='drawing';h.paint();
 const snapshot=UI.readSelectedMotionKeys(h.root,h.ports.currentSession().info());
 assert.ok(snapshot);assert.deepEqual(snapshot.keys,[]);assert.equal(snapshot.isCurrent(),true);
 h.root.state.appMode='motion';assert.equal(snapshot.isCurrent(),false);h.retire();
});

test('ordinary key timeline observer is dynamic safe and detachable without manufacturing an unopened property projection',()=>{
 const h=host(),events=[],ordinary=Binding.createOrdinary(h.root,{keyTimelineChanged:reason=>events.push(reason)});
 assert.equal(ordinary.readKeyTimeline(),null);let notified=0;
 assert.equal(ordinary.setKeyTimelineListener(()=>{notified++;throw Error('observer');}),true);
 assert.equal(notified,1);assert.ok(events.includes('listener'));assert.equal(ordinary.readKeyTimeline(),null);
 assert.equal(ordinary.setKeyTimelineListener(3),false);assert.equal(ordinary.setKeyTimelineListener(null),true);
 const n=notified;ordinary.dispose();assert.equal(notified,n);assert.equal(ordinary.readKeyTimeline(),null);assert.equal(ordinary.setKeyTimelineListener(()=>{}),false);h.retire();
});

test('actual Panel reuses first inspector and reopens identities without duplicate track instances',async()=>{
 const source=fs.readFileSync(path.join(__dirname,'native-motion-key-timeline.test.cjs'),'utf8');
 const begin=source.indexOf('// BEGIN REUSABLE REAL PROPERTY PANEL FIXTURE'),end=source.indexOf('// END REUSABLE REAL PROPERTY PANEL FIXTURE');assert.ok(begin>0&&end>begin);
 const createPropertyPanel=new Function('require',source.slice(begin,end)+'\nreturn createPropertyPanel;')(require);
 const doc=document(),container=doc.createElement('div');doc.body.appendChild(container);
 const pin={instanceId:'panel-instance',documentId:'panel-document',lifecycleGeneration:1,contentRevision:4,documentSnapshotId:'panel-snapshot'},target={contextId:'scene-root',layerUid:'panel-layer'};
 const context=()=>({pin,frame:3,viewGeneration:1,presented:{...pin,available:true,presentation:{...pin,owner:'native',status:'presented',frame:3}}});
 const h=createPropertyPanel({document:doc,container,readContext:context,tracks:[{target,property:'opacity',dimension:1,items:[{frame:1,v:[50]}]},{target,property:'position',dimension:2,items:[{frame:2,v:[5,7]}]}]});
 assert.equal(await h.ready,true);const initial=tree(container).find(node=>node.className==='native-motion-property-keys');
 await h.openProperty(target,'opacity');assert.strictEqual(tree(container).find(node=>node.className==='native-motion-property-keys'),initial);
 await h.openProperty(target,'position');assert.equal(h.readKeyTimelines().tracks.length,2);assert.equal(h.readKeyTimeline().property,'position');
 await h.openProperty(target,'opacity');assert.equal(h.readKeyTimeline().property,'opacity');assert.equal(tree(container).filter(node=>node.className==='native-motion-property-keys').length,2);
 const view=h.readKeyTimelines();h.dispose();assert.equal(view.isCurrent(),false);assert.equal(h.readKeyTimelines(),null);assert.equal(tree(container).filter(node=>node.className==='native-motion-property-keys').length,0);
});


test('ordinary native Motion bake uses the existing exact pinned public intent and refuses retired UI scope',async()=>{
 const h=host(),read=h.ports.readPropertyMetadata,writes=[];
 h.ports.readPropertyMetadata=async selector=>{
  const result=await read(selector);
  if(result.kind==='properties')result.items.forEach(row=>{if(row.authored&&row.authored.availability==='available'){row.authored.expressionEnabled=true;}});
  return result;
 };
 const app=SDK.createNativeApplicationAdapter('bake-ui',{dispatch:async request=>{
  writes.push(clone(request));return {apiVersion:2,requestId:request.requestId,instanceId:request.instanceId,
   documentId:request.documentId,contentRevision:request.expectedRevision+1,ok:true,result:{applied:true,historyEntriesAdded:1}};
 }});
 h.ports.editProperty=async(payload,pin,current)=>{
  assert.equal(current(),true);
  return app.dispatch({apiVersion:2,requestId:'ordinary-bake',instanceId:pin.instanceId,documentId:pin.documentId,
   expectedRevision:pin.contentRevision,operation:'command.document.object.property.edit',payload});
 };
 h.paint();await h.settle();const button=h.fx();assert.ok(button);
 h.root.state.currentFrame++; // Whole-composition bake uses frame-independent metadata.
 await h.bake(button);assert.equal(writes.length,1);
 assert.deepEqual(writes[0].payload.action,{kind:'bake'});
 assert.equal(writes[0].payload.command,'object.property.edit');
 assert.equal(typeof writes[0].expectedRevision,'number');
 const retired=h.fx();assert.ok(retired);h.replace();
 await retired.fire('click');assert.equal(h.menus.length,0,'retired owner is not even offered the menu');assert.equal(writes.length,1,'retired owner cannot reuse the old native intent');
 h.retire();
});

test('real Order inspector exposes its bake and reads without granting unavailable generic value or key writes',async()=>{
 const Panel=require('../src/js/adapters/native-motion-property-panel.js'),doc=document(),container=doc.createElement('div');doc.body.appendChild(container);
 const pin={instanceId:'order-instance',documentId:'order-document',lifecycleGeneration:1,contentRevision:0,documentSnapshotId:'order-snapshot'},target={contextId:'scene-root',layerUid:'L0'};
 const context=()=>({pin,frame:3,viewGeneration:1,presented:{...pin,available:true,presentation:{...pin,owner:'native',status:'presented',frame:3}}});
 const row=clone(fixture.propertyPageOracle.find(r=>r.property==='opacity'));row.property='order';row.authored={availability:'available',keyCount:2,hasStaticOverride:true,expressionEnabled:true};
 const categories=clone(fixture.cases.find(c=>c.expectedResult).expectedResult.unavailableCategories),writes=[],menus=[];
 const panel=Panel.create(container,{document:doc,readContext:context,readSelection:()=>target,readSelections:()=>[target],readContextId:()=>target.contextId,
  async query(q){return {instanceId:q.instanceId,documentId:q.documentId,atRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,kind:q.view.kind,target:q.view.kind==='targets'?null:q.view.target,items:q.view.kind==='targets'?[{kind:'context',contextId:target.contextId},{kind:'layer',target}]:[clone(row)],nextOffset:null,unavailableCategories:categories};},
  async readProperty(q){return {instanceId:q.instanceId,documentId:q.documentId,atRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,kind:q.view.kind,target:q.view.target,property:'order',dimension:1,...q.view.kind==='rawSample'?{frame:q.view.frame,value:[20]}:{trackPresent:true,items:[{frame:0,v:[17]},{frame:15,v:[32]}],nextOffset:null}};},
  showContextMenu(x,y,items){menus.push(items);},async editProperty(p){writes.push(p);return {applied:true,historyEntriesAdded:1};},editPropertyTrack(){throw Error('Order generic track writer must remain unavailable');}});
 assert.equal(await panel.refresh(true),true);await tick();await tick();
 const numeric=tree(container).filter(n=>n.tagName==='INPUT'&&n.className==='pi scrub motion-val');assert.equal(numeric.length,1);assert.ok(numeric.every(n=>n.disabled&&n.readOnly));
 const bake=tree(container).find(n=>/\bmotion-expr-btn\b/.test(n.className||'')&&/\bon\b/.test(n.className));assert.ok(bake);await bake.fire('contextmenu');assert.equal(writes.length,0,'f(x) context menu only offers Bake');await menus.pop()[0].action();
 assert.equal(writes.length,1);assert.equal(writes[0].property,'order');assert.deepEqual(writes[0].action,{kind:'bake'});
 await tree(container).find(n=>/\bmotion-stopwatch\b/.test(n.className||'')).fire('click',{altKey:true});await tick();
 const checks=tree(container).filter(n=>n.type==='checkbox');assert.equal(checks.length,2);assert.ok(checks.every(n=>n.disabled));
 const keyPanel=tree(container).find(n=>n.className==='native-motion-property-keys');assert.ok(tree(keyPanel).filter(n=>n.tagName==='INPUT').every(n=>n.disabled));
 assert.equal(panel.readKeyTimeline().selectFrames([0]),false);assert.equal(writes.length,1);panel.dispose();
});

// #2377 first presenter slice: exercise the ordinary native UI caller, not a
// parallel mount harness. The fixed row order below comes from the pre-slice
// metadata fixture, independently of whichever presenter is registered.
const Seam=require('../src/js/application/presenter-seam.js');
function replacement(h,label){
 const events=[],contexts=[],marker=h.doc.createElement('button');marker.textContent=label;
 const timeline={source:label},selected={keys:[{source:label}],isCurrent:()=>contexts.at(-1)?.isCurrent()===true};
 let handleRetired=0,providerRetired=0,listener=null;
 const handle={retire(){handleRetired++;},shortcut(key,shift){events.push(['shortcut',key,shift]);return Promise.resolve(true);},
  readKeyTimeline(){events.push(['timeline']);return timeline;},readKeyTimelines(){events.push(['timelines']);return timeline;},
  captureSelectedKeys(){events.push(['selected']);return selected;},setKeyTimelineListener(fn){listener=fn;events.push(['listener',typeof fn]);}};
 const provider={render(mount,context){contexts.push(context);events.push(['render']);if(marker.parentNode!==mount)mount.replaceChildren(marker);return handle;},retire(){providerRetired++;events.push(['provider-retire']);}};
 return {provider,handle,events,contexts,marker,timeline,selected,notify(){if(listener)listener('test');},get handleRetired(){return handleRetired;},get providerRetired(){return providerRetired;}};
}
test('registered Motion presenter owns actual UI paint and all returned-handle action/read routes',async()=>{
 const h=host(),p=replacement(h,'replacement'),unregister=Seam.register(h.root,'motion-properties',p.provider);let rangePorts=null;
 h.root.NemoNativeLayerRangeDesktop={mount(root,grid,info,ports){rangePorts=ports;},refreshKeys(){},retire(){}};
 try{
  h.paint();await h.settle();
  assert.ok(h.nodes['motion-props-body'].children.length===1&&h.nodes['motion-props-body'].children[0]===p.marker);assert.equal(h.calls.length,0,'default metadata binding must not mount');assert.equal(Seam.getPresenter(h.root,'motion-properties'),p.provider);
  assert.equal(UI.routeMotionShortcut(h.root,'p',true),true);await tick();
  assert.deepEqual(p.events.find(e=>e[0]==='shortcut'),['shortcut','p',true]);
  assert.strictEqual(UI.readSelectedMotionKeys(h.root,h.ports.currentSession().info()),p.selected);
  assert.ok(rangePorts,'ordinary native layer consumer receives the presenter read ports');
  assert.strictEqual(rangePorts.readMotionKeyTimeline(h.ports.currentSession().info()),p.timeline);
  assert.strictEqual(rangePorts.readMotionKeyTimelines(h.ports.currentSession().info()),p.timeline);
  assert.equal(h.header.listeners.get('contextmenu')?.length||0,0,'default header handler never mounts');
 }finally{h.retire();unregister();}
 assert.equal(p.handleRetired,1);assert.ok(h.nodes['motion-props-body'].children.length===1&&h.nodes['motion-props-body'].children[0]===h.old);
});
test('Motion presenter replacement invalidates retained context and retires prior handle before the new render',async()=>{
 const h=host(),a=replacement(h,'first'),b=replacement(h,'second');let remove=Seam.register(h.root,'motion-properties',a.provider);
 try{
  h.paint();const context=a.contexts[0];assert.equal(context.isCurrent(),true);
  h.root.state.currentFrame=5;h.paint();assert.equal(context.isCurrent(),true,'surface lifetime does not replace existing frame/revision fences');
  await a.marker.focus();h.paint();assert.strictEqual(h.doc.activeElement,a.marker);assert.equal(a.handleRetired,0);
  remove();assert.equal(context.isCurrent(),false,'unregistration immediately fences retained work');
  const render=b.provider.render;b.provider.render=function(mount,ctx){assert.equal(a.handleRetired,1);return render(mount,ctx);};
  remove=Seam.register(h.root,'motion-properties',b.provider);h.paint();
  assert.ok(h.nodes['motion-props-body'].children.length===1&&h.nodes['motion-props-body'].children[0]===b.marker);assert.equal(a.handleRetired,1);assert.equal(h.calls.length,0);
  h.retire();assert.equal(b.contexts.at(-1).isCurrent(),false);assert.equal(b.handleRetired,1);
  h.retire();assert.equal(b.handleRetired,1,'retirement is idempotent');
 }finally{h.retire();remove();}
});
test('Motion presenter session, mount and mode replacement invalidate previously captured surface guards',async()=>{
 for(const change of [h=>h.replace(),h=>{h.nodes['motion-props-body'].id='retired-body';const body=h.doc.createElement('div');body.id='motion-props-body';h.nodes['motion-props-sec'].appendChild(body);},h=>{h.root.state.appMode='drawing';}]){
  const h=host(),p=replacement(h,'guarded'),unregister=Seam.register(h.root,'motion-properties',p.provider);
  try{h.paint();const context=p.contexts[0];assert.equal(context.isCurrent(),true);change(h);assert.equal(context.isCurrent(),false);h.paint();assert.equal(p.handleRetired,1);}
  finally{h.retire();unregister();}
 }
});
test('Motion presenter failure or malformed handle fails closed and restores the original inspector',async()=>{
 for(const variant of ['throw','null','missing-retire','bad-optional','missing-provider-retire']){
  const h=host();let context;const provider={render(mount,ctx){context=ctx;mount.replaceChildren(h.doc.createElement('div'));
   if(variant==='throw')throw Error('renderer failed');if(variant==='null')return null;if(variant==='missing-retire')return {};
   return {retire(){},...(variant==='bad-optional'?{shortcut:3}:{})};},retire(){}};
  if(variant==='missing-provider-retire')delete provider.retire;
  const unregister=Seam.register(h.root,'motion-properties',provider);
  try{assert.doesNotThrow(()=>h.paint());assert.deepEqual(h.nodes['motion-props-body'].children,[h.old],variant);
   assert.equal(UI.routeMotionShortcut(h.root,'p',false),false);if(context)assert.equal(context.isCurrent(),false);assert.equal(h.calls.length,0);}
  finally{h.retire();unregister();}
 }
});
test('default Motion surface preserves the fixed native row sequence, focus and single listeners',async()=>{
 const h=host();try{
  h.paint();await h.settle();assert.deepEqual(h.rows().map(row=>row.dataset.property),['position','anchor','rotation','scale','opacity','order','xc_number','xc_angle','xc_point','xc_color','xc_on']);
  const search=h.stopwatch(),count=h.calls.length,keyListeners=h.doc.listeners.get('keydown').length;
  await search.focus();h.root.state.currentFrame=4;h.paint();await h.settle();
  assert.strictEqual(h.doc.activeElement,search);assert.equal(h.calls.length,count);assert.equal(h.header.listeners.get('contextmenu').length,1);assert.equal(h.doc.listeners.get('keydown').length,keyListeners);
 }finally{h.retire();}
});
test('retired default Motion surface cannot accept delayed metadata or a retained filter-menu action',async()=>{
 const h=host();h.paint();await h.settle();await h.header.fire('contextmenu');const action=h.menus[0].find(i=>i.label==='expressions').action;
 h.hold=true;h.replace();h.paint();await tick();assert.ok(h.waiting.length);h.retire();const calls=h.calls.length;
 action();h.hold=false;while(h.waiting.length)h.release();await tick();await tick();
 assert.equal(h.calls.length,calls);assert.ok(h.nodes['motion-props-body'].children.length===1&&h.nodes['motion-props-body'].children[0]===h.old);assert.equal(h.header.listeners.get('contextmenu').length,0);
});
test('retired Motion surface fences an already queued native bake before dispatch',async()=>{
 const h=host(),read=h.ports.readPropertyMetadata;let entered,release;const started=new Promise(r=>entered=r),gate=new Promise(r=>release=r),writes=[];
 h.ports.readPropertyMetadata=async selector=>{const result=await read(selector);if(result.kind==='properties')result.items.forEach(row=>{if(row.authored?.availability==='available')row.authored.expressionEnabled=true;});return result;};
 h.ports.editProperty=async(payload,pin,current)=>{entered();await gate;if(!current())throw Error('retired before dispatch');writes.push(payload);return {applied:true,historyEntriesAdded:1};};
 h.paint();await h.settle();const button=h.fx();assert.ok(button);const click=h.bake(button);await started;
 h.retire();release();await click;await tick();assert.equal(writes.length,0);assert.ok(h.nodes['motion-props-body'].children.length===1&&h.nodes['motion-props-body'].children[0]===h.old);
});

test('failed replacement render retires both the prior handle and newly allocated provider lifetime',()=>{
 const h=host(),p=replacement(h,'prior'),off=Seam.register(h.root,'motion-properties',p.provider);
 try{
  h.paint();const prior=p.contexts[0];
  p.provider.render=(mount)=>{mount.replaceChildren(h.doc.createElement('div'));return {retire(){},shortcut:0};};
  h.paint();assert.equal(p.handleRetired,1);assert.equal(p.providerRetired,1);
  assert.equal(prior.isCurrent(),false);assert.deepEqual(h.nodes['motion-props-body'].children,[h.old]);
 }finally{h.retire();off();}
});
test('inactive native session immediately fences a retained replacement presenter context',()=>{
 const h=host(),p=replacement(h,'active'),off=Seam.register(h.root,'motion-properties',p.provider);let refreshes=0;
 h.root.NemoNativeLayerRangeDesktop={mount(){},retire(){},owns(){return false;},refreshKeys(){refreshes++;}};
 try{
  h.paint();const context=p.contexts[0];assert.equal(context.isCurrent(),true);p.notify();assert.equal(refreshes,1);
  h.active=false;assert.equal(context.isCurrent(),false);p.notify();assert.equal(refreshes,1);
  assert.equal(UI.readSelectedMotionKeys(h.root,h.ports.currentSession().info()),null);h.paint();assert.equal(p.handleRetired,1);
 }finally{h.retire();off();}
});
test('unregistering the default native provider fences queued writes without requiring another UI paint',async()=>{
 const h=host({omitBinding:true}),provider=Binding.createOrdinary(h.root,{acceptsTarget:()=>true}),off=Seam.register(h.root,'motion-properties',provider);
 h.root.NemoNativeMotionBinding=Binding; // Module loads after the ordinary installer; the explicit seam provider owns this mount.
 const read=h.ports.readPropertyMetadata;let entered,release;
 const started=new Promise(resolve=>entered=resolve),gate=new Promise(resolve=>release=resolve),writes=[];
 h.ports.readPropertyMetadata=async selector=>{const result=await read(selector);if(result.kind==='properties')result.items.forEach(row=>{if(row.authored?.availability==='available')row.authored.expressionEnabled=true;});return result;};
 h.ports.editProperty=async(payload,pin,current)=>{entered();await gate;if(!current())throw Error('provider replaced');writes.push(payload);return {ok:true,result:{applied:true,historyEntriesAdded:1}};};
 try{
  h.paint();await h.settle();const bake=h.fx();assert.ok(bake);
  const click=h.bake(bake);await started;off();const reads=h.calls.length;release();await click;await tick();
  assert.equal(writes.length,0);assert.equal(h.calls.length,reads,'retired provider cannot refresh the replacement');
 }finally{release();h.retire();off();provider.dispose();}
});

// #2377 motion-sidebar-ms-1: the sidebar carries baseline chrome only (layer name, Transform group), never the
// native-only target chips, "Context" heading, toolbar buttons, search box or a steady-state status line.
test('default Motion sidebar renders the baseline layer-name row and Transform group with no native-only chrome',async()=>{
 const h=host();try{
  h.paint();await h.settle();const nodes=tree(h.nodes['motion-props-body']),names=nodes.filter(n=>n.className==='motion-props-layername');
  assert.ok(names.length>=1&&names[0].textContent.length>0);
  const header=nodes.find(n=>n.className==='lrow motion-group-row');assert.ok(header);assert.match(header.textContent,/^Transform/);
  assert.ok(nodes.indexOf(names[0])<nodes.indexOf(header)&&nodes.indexOf(header)<nodes.indexOf(h.rows()[0]));
  assert.equal(nodes.filter(n=>n.className==='phdr'||n.className==='native-motion-target-header').length,0);
  const labels=nodes.filter(n=>n.tagName==='BUTTON').map(n=>n.textContent);
  for(const chrome of ['All','P','A','R','S','T','U','E','M','animated','modified','expressions','Red'])assert.ok(!labels.includes(chrome),chrome);
  assert.ok(!labels.some(t=>/^(native-|Context|im_)/.test(t)));assert.equal(labels.filter(t=>t==='Cancel').length,1);
  assert.equal(nodes.filter(n=>n.tagName==='INPUT'&&n.type==='search').length,0);
  const toolbar=nodes.find(n=>n.attrs.role==='toolbar'),status=nodes.find(n=>n.attrs.role==='status');
  assert.equal(toolbar.hidden,true,'Cancel is only visible while a read is loading');assert.equal(status.hidden,true);assert.equal(status.textContent,'');
 }finally{h.retire();}
});
test('Motion sidebar shows the status line only for loading and the Cancel control only while loading',async()=>{
 const h=host({hold:true});try{
  h.paint();await tick();const nodes=()=>tree(h.nodes['motion-props-body']),toolbar=()=>nodes().find(n=>n.attrs.role==='toolbar'),status=()=>nodes().find(n=>n.attrs.role==='status');
  assert.equal(h.waiting.length,1);
  h.hold=false;h.release();await h.settle();assert.equal(toolbar()?.hidden,true);assert.equal(status()?.hidden,true);
  h.root.state.currentFrame=10;h.paint();await h.settle();assert.equal(status().hidden,true);
 }finally{h.retire();}
});
function directPanel(options={}){
 const Panel=require('../src/js/adapters/native-motion-property-panel.js'),doc=document(),container=doc.createElement('div');doc.body.appendChild(container);
 const pin={instanceId:'ms1-instance',documentId:'ms1-document',lifecycleGeneration:1,contentRevision:0,documentSnapshotId:'ms1-snapshot'};
 const layer={contextId:'scene-root',layerUid:'L0'},shape={...layer,strokeId:'native-stroke:1:0'},text={...layer,strokeId:'native-text:6:0'},image={...layer,strokeId:'native-raster:7:0'};
 const context=()=>({pin,frame:3,viewGeneration:1,presented:{...pin,available:true,presentation:{...pin,owner:'native',status:'presented',frame:3}}});
 const row=name=>{const found=fixture.propertyPageOracle.find(x=>x.property===name),r=clone(found||fixture.propertyPageOracle.find(x=>x.property==='opacity'));r.property=name;return r;},categories=clone(fixture.cases.find(c=>c.expectedResult).expectedResult.unavailableCategories);
 const state={selected:options.selected||[shape,text,image]},translations=options.translations||{hdrTransform:'Transform',hdrTransformElement:'Transform (element)',noLayerSelected:'No layer selected'};
 const calls=[];let gate=null;
 const panel=Panel.create(container,{document:doc,readContext:context,readSelection:()=>state.selected[0]||null,readSelections:()=>state.selected,readContextId:()=>layer.contextId,
  translate:k=>translations[k]||k,labelTarget:t=>t.strokeId===undefined?'My Layer':null,
  async query(q){calls.push(q.view);if(gate)await gate.promise;const targets=[{kind:'context',contextId:layer.contextId},{kind:'layer',target:layer},{kind:'element',target:shape},{kind:'element',target:text},{kind:'element',target:image}];
   return {instanceId:q.instanceId,documentId:q.documentId,atRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,kind:q.view.kind,target:q.view.kind==='targets'?null:q.view.target,items:q.view.kind==='targets'?targets:(options.rows||['position','opacity']).map(row),nextOffset:null,unavailableCategories:categories};},
  readProperty:undefined});
 return {Panel,panel,doc,container,state,layer,shape,text,image,hold(){let release;gate={promise:new Promise(r=>release=r)};return ()=>{gate=null;release();};},calls,body:()=>tree(container)};
}
test('element targets get the layer-name row plus the element Transform header and interim kind/ordinal labels',async()=>{
 const d=directPanel();assert.equal(await d.panel.refresh(true),true);await tick();
 const names=d.body().filter(n=>n.className==='motion-props-layername'),headers=d.body().filter(n=>n.className==='lrow motion-group-row');
 assert.deepEqual(names.map(n=>n.textContent),['My Layer'],'one layer-name row per layer, not per element');
 assert.deepEqual(headers.map(n=>n.textContent),['Transform (element)','Transform (element)','Transform (element)']);
 assert.deepEqual(headers.map(n=>n.children[0].title),['Shape 1','Text 2','Image 3']);
 assert.equal(d.body().filter(n=>n.tagName==='BUTTON'&&/native-|Context/.test(n.textContent)).length,0);
 assert.equal(d.body().filter(n=>n.className==='lrow motion-prop-row').length,6);
 d.panel.dispose();
});
test('layer targets use the layer Transform header and an empty selection shows the no-layer text',async()=>{
 const d=directPanel({selected:[]});d.state.selected=[];
 assert.equal(await d.panel.refresh(true),true);
 assert.deepEqual(d.body().filter(n=>n.className==='motion-props-layername').map(n=>n.textContent),['No layer selected']);
 assert.equal(d.body().filter(n=>n.className==='lrow motion-group-row').length,0);
 assert.equal(d.body().find(n=>n.attrs.role==='status').hidden,true);
 d.state.selected=[d.layer];assert.equal(await d.panel.refresh(true),true);
 assert.deepEqual(d.body().filter(n=>n.className==='lrow motion-group-row').map(n=>n.textContent),['Transform']);
 d.panel.dispose();
});
test('hidden search, filters and reveal keys keep their object and keyboard routes without rendered controls',async()=>{
 const d=directPanel({selected:[directPanel().layer]});assert.equal(await d.panel.refresh(true),true);
 assert.equal(d.body().filter(n=>n.tagName==='BUTTON').length,1,'only the hidden Cancel button exists');
 const rows=()=>d.body().filter(n=>n.className==='lrow motion-prop-row').map(n=>n.dataset.property);
 assert.deepEqual(rows(),['position','opacity']);
 assert.equal(d.panel.setSearch('opac'),true);assert.deepEqual(rows(),['opacity']);assert.equal(d.panel.setSearch(''),true);
 for(const [key,property] of [['p','position'],['a','anchor'],['r','rotation'],['s','scale'],['t','opacity']]){await d.container.fire('keydown',{key});await tick();await tick();}
 assert.equal(d.panel.setFilter('modified'),true);assert.equal(d.panel.setFilter('bogus'),false);
 await d.container.fire('keydown',{key:'u'});await tick();await tick();
 assert.equal(d.body().find(n=>n.attrs.role==='status').hidden,true,'U reveal carries its limits in the footer, not a status banner');
 d.panel.dispose();
});
test('unavailable families stay silent in the default view and appear once as a dim footer under U',async()=>{
 const d=directPanel({selected:[directPanel().layer]});assert.equal(await d.panel.refresh(true),true);
 const footers=()=>d.body().filter(n=>n.className&&String(n.className).includes('native-motion-unavailable-groups')),status=()=>d.body().find(n=>n.attrs.role==='status');
 assert.equal(footers().length,0);assert.equal(d.body().filter(n=>n.className==='native-motion-unavailable-group').length,0);
 assert.equal(status().hidden,true);assert.equal(status().textContent,'');
 await d.container.fire('keydown',{key:'u'});await tick();await tick();
 assert.equal(footers().length,1);assert.match(footers()[0].className,/lrow motion-group-row/);
 assert.deepEqual(d.body().filter(n=>n.className==='native-motion-unavailable-group').map(n=>n.dataset.family),['discreteTiming','textAnimators','conditionalGeometry','folderAncestors']);
 assert.equal(status().hidden,true);
 await d.container.fire('keydown',{key:'u'});await tick();await tick();assert.equal(footers().length,0);
 d.panel.dispose();
});
test('property rows follow the baseline propsFor order regardless of native page order',async()=>{
 const d=directPanel({selected:[directPanel().layer],rows:['opacity','anchor','position']});assert.equal(await d.panel.refresh(true),true);
 assert.deepEqual(d.body().filter(n=>n.className==='lrow motion-prop-row').map(n=>n.dataset.property),['position','anchor','opacity']);
 d.panel.dispose();
});
test('a duplicator host lists its eight per-copy offsets in the baseline order, the 3D ones last, whatever the native page order',async()=>{
 const names=async rows=>{const d=directPanel({selected:[directPanel().layer],rows});assert.equal(await d.panel.refresh(true),true);const out=d.body().filter(n=>n.className==='lrow motion-prop-row').map(n=>n.dataset.property);d.panel.dispose();return out;};
 // A native page is bounded (3072 bytes), so the eight rows arrive over pages; each page is ordered on its own.
 assert.deepEqual(await names(['dupOffsetRotY','dupOffsetPosZ','dupOffsetHue','dupOffsetPos']),['dupOffsetPos','dupOffsetHue','dupOffsetPosZ','dupOffsetRotY']);
 assert.deepEqual(await names(['dupOffsetRotX','dupOffsetRot','dupOffsetScale','dupOffsetOpacity']),['dupOffsetRot','dupOffsetScale','dupOffsetOpacity','dupOffsetRotX']);
 assert.deepEqual(await names(['dupOffsetRotX','order','dupOffsetPos','position']),['position','order','dupOffsetPos','dupOffsetRotX'],'the Transform rows come first');
});
test('the conditional layer rows keep their native order after the Transform rows and the effector rows get their baseline names',async()=>{
 const d=directPanel({selected:[directPanel().layer],rows:['position','matteOn','effRadius','effOffPosition','pathPercent'],translations:{propEffRadius:'Rayon'}});
 assert.equal(await d.panel.refresh(true),true);
 const rows=d.body().filter(n=>n.className==='lrow motion-prop-row');
 assert.deepEqual(rows.map(n=>n.dataset.property),['position','matteOn','effRadius','effOffPosition','pathPercent'],'the native order');
 const text=r=>tree(r).map(n=>n.textContent).filter(Boolean);
 assert.ok(text(rows[2]).includes('Rayon'), 'a translated name when the language has one');
 assert.ok(text(rows[3]).includes('Offset Position'), 'the channel offsets are named as the baseline names them');
 d.panel.dispose();
});
test('Cancel is visible only while the native read is in flight and cancelling clears the read',async()=>{
 const d=directPanel({selected:[directPanel().layer]}),release=d.hold();
 const first=d.panel.refresh(true);await tick();
 const toolbar=d.body().find(n=>n.attrs.role==='toolbar'),status=d.body().find(n=>n.attrs.role==='status');
 assert.equal(toolbar.hidden,false);assert.equal(status.hidden,false);assert.match(status.textContent,/^Loading/);
 assert.equal(d.panel.cancel(),true);assert.equal(toolbar.hidden,true);assert.match(status.textContent,/cancelled/);
 release();await first;await tick();assert.equal(toolbar.hidden,true);
 d.panel.dispose();
});
test('property rows use the baseline row markup: lrow motion-prop-row, name, X/Y labels, unit and styled scrub fields',async()=>{
 const h=host();try{
  h.paint();await h.settle();
  await h.doc.body.fire('keydown',{key:'p'});await h.settle();
  for(const k of ['a','r','s','t']){await h.doc.body.fire('keydown',{key:k,shiftKey:true});await h.settle();}
  await tick();await tick();
  const props=[...new Set(h.rows().map(r=>r.dataset.property))];
  for(const p of ['position','anchor','rotation','scale','opacity'])assert.ok(props.includes(p),p+' row');
  const expectUnit={position:'px',anchor:'px',rotation:'°',scale:'%',opacity:'%'},expectDims={position:2,anchor:2,rotation:1,scale:2,opacity:1};
  for(const row of h.rows()){
   const p=row.dataset.property;if(!expectDims[p])continue;
   const kids=tree(row),name=row.children.find(n=>n.className==='lnm motion-prop-name');assert.ok(name);
   assert.equal(name.className,'lnm motion-prop-name');assert.equal(name.children.length,1);assert.equal(name.children[0].tagName,'SPAN');assert.ok(name.children[0].textContent.length>0);
   assert.ok(!/Default|Animated \(|Static override|Expression$/.test(row.textContent.replace(name.textContent,'')),'no detail word fused to the label: '+row.textContent);
   const fields=kids.find(n=>n.className==='native-motion-property-value motion-fields');assert.ok(fields,p+' fields');
   const inputs=kids.filter(n=>n.tagName==='INPUT');assert.equal(inputs.length,expectDims[p],p+' inputs');
   inputs.forEach(i=>{assert.equal(i.className,'pi scrub motion-val');assert.equal(i.type,'number');assert.equal(i.dataset.step,'1');assert.equal(i.step,'1');});
   const dimLabels=kids.filter(n=>n.className==='motion-dim-label').map(n=>n.textContent);assert.deepEqual(dimLabels,expectDims[p]===2?['X','Y']:[]);
   const units=kids.filter(n=>n.className==='motion-unit').map(n=>n.textContent);assert.deepEqual(units,[expectUnit[p]]);
   assert.ok(!kids.some(n=>n.tagName==='SPAN'&&/read-only/i.test(n.textContent)),'no read-only sentence');
  }
 }finally{h.retire();}
});

// #2377 MS-5: baseline Transform header funnel, f(x) indicator and the on-demand keys drawer.
test('Transform header carries the baseline hide-unanimated funnel wired to the persisted filter preference',async()=>{
 const h=host();try{
  h.paint();await h.settle();
  const header=tree(h.nodes['motion-props-body']).find(n=>n.className==='lrow motion-group-row'),funnel=h.funnel();
  assert.ok(header&&funnel&&funnel.parentNode===header,'funnel sits inside the .lrow.motion-group-row header');
  assert.equal(funnel.className,'motion-filter-btn');assert.equal(funnel.title,'Show only animated properties');assert.match(funnel.innerHTML,/<svg/);
  const all=h.rows().length;assert.ok(all>5);
  await funnel.fire('click');await h.settle();
  assert.equal(h.storage['nemo-motion-filter'],'animated','same persisted preference key');
  assert.equal(h.funnel().className,'motion-filter-btn on');assert.equal(h.funnel().title,'Show all properties');
  assert.ok(h.rows().length<all,'unanimated rows are hidden');
  await h.funnel().fire('click');await h.settle();
  assert.equal(h.storage['nemo-motion-filter'],'all');assert.equal(h.funnel().className,'motion-filter-btn');assert.equal(h.rows().length,all);
 }finally{h.retire();}
});
test('there is no per-row Keys or Bake button; the drawer opens on demand from the stopwatch only',async()=>{
 const h=host();try{
  h.paint();await h.settle();
  const body=h.nodes['motion-props-body'],labels=()=>tree(body).filter(n=>n.tagName==='BUTTON').map(n=>n.textContent);
  assert.ok(!labels().includes('Keys')&&!labels().includes('Bake expression'));
  const sw=h.stopwatch(),line=sw.parentNode.parentNode.parentNode;assert.equal(line.className,'lrow motion-prop-row');
  const drawers=()=>tree(body).filter(n=>/\bmotion-keys-drawer\b/.test(n.className||'')&&!n.hidden);
  assert.equal(drawers().length,0,'closed until requested');
  await h.settle();
  await sw.fire('click');await h.settle();assert.equal(drawers().length,0,'a plain click only drives the key toggle');
  await sw.fire('click',{altKey:true});await h.settle();
  assert.equal(drawers().length,1);const drawer=drawers()[0];
  assert.equal(drawer.className,'lrow motion-expr-editor motion-keys-drawer');const after=line.parentNode.children[line.parentNode.children.indexOf(line)+1];assert.strictEqual(drawer.parentNode,after,'drawer slot directly follows its property row');assert.equal(after.className,'motion-keys-slot');
  assert.ok(tree(drawer).some(n=>n.className==='native-motion-property-keys'&&!n.hidden));
  await h.funnel().fire('click');await h.settle();
  assert.ok(drawers().every(d=>{const sib=d.parentNode.parentNode.children,i=sib.indexOf(d.parentNode);return sib[i-1].className==='lrow motion-prop-row';}),'a repaint re-seats open drawers under a surviving row');
  const other=h.stopwatch(1);if(other){await other.fire('dblclick');await h.settle();assert.ok(drawers().length>=1,'double-click also opens a drawer');}
 }finally{h.retire();}
});
test('f(x) indicator mirrors expressionEnabled and only offers Bake through a menu',async()=>{
 const h=host(),read=h.ports.readPropertyMetadata,writes=[];let nth=0;
 h.ports.readPropertyMetadata=async selector=>{const result=await read(selector);if(result.kind==='properties')result.items.forEach(row=>{if(row.authored?.availability==='available')row.authored.expressionEnabled=(nth++%2===0);});return result;};
 h.ports.editProperty=async(payload,pin,current)=>{writes.push(payload);return {applied:true,historyEntriesAdded:1};};
 try{
  h.paint();await h.settle();
  const all=tree(h.nodes['motion-props-body']).filter(n=>/\bmotion-expr-btn\b/.test(n.className||''));
  assert.ok(all.length>=2);assert.ok(all.every(n=>/^lico motion-expr-btn( on)?$/.test(n.className)));
  assert.ok(all.some(n=>/ on$/.test(n.className))&&all.some(n=>!/ on$/.test(n.className)));
  const off=all.find(n=>!/ on$/.test(n.className));await off.fire('contextmenu');assert.equal(h.menus.length,0,'an off indicator offers nothing');
  const on=h.fx();await on.fire('contextmenu');assert.equal(writes.length,0,'opening the menu alone never writes');assert.equal(h.menus.length,1);
  assert.deepEqual(h.menus[0].map(i=>i.label),['Bake expression']);
  await h.menus.pop()[0].action();assert.equal(writes.length,1);assert.deepEqual(writes[0].action,{kind:'bake'});assert.equal(writes[0].command,'object.property.edit');
 }finally{h.retire();}
});

// D18-C (#2376): the expression editor is a drawer in the SAME per-row slot as the keys drawer, so the grid side re-reserves its height
// through the one layout notification (CLAUDE.md section 11); f(x) toggles it, Bake moves to the context menu.
test('f(x) click opens one expression drawer in the row slot, announces open/close, survives a repaint, and rows carry their pick tags',async()=>{
 const Panel=require('../src/js/adapters/native-motion-property-panel.js'),doc=document(),container=doc.createElement('div');doc.body.appendChild(container);
 const pin={instanceId:'x-instance',documentId:'x-document',lifecycleGeneration:1,contentRevision:0,documentSnapshotId:'x-snapshot'},target={contextId:'scene-root',layerUid:'L0'};
 const context=()=>({pin,frame:3,viewGeneration:1,presented:{...pin,available:true,presentation:{...pin,owner:'native',status:'presented',frame:3}}});
 const row=clone(fixture.propertyPageOracle.find(r=>r.property==='opacity'));row.authored={availability:'available',keyCount:0,hasStaticOverride:false,expressionEnabled:true};
 const categories=clone(fixture.cases.find(c=>c.expectedResult).expectedResult.unavailableCategories),layout=[],writes=[];
 const panel=Panel.create(container,{document:doc,readContext:context,readSelection:()=>target,readSelections:()=>[target],readContextId:()=>target.contextId,
  async query(q){return {instanceId:q.instanceId,documentId:q.documentId,atRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,kind:q.view.kind,target:q.view.kind==='targets'?null:q.view.target,items:q.view.kind==='targets'?[{kind:'context',contextId:target.contextId},{kind:'layer',target}]:[clone(row)],nextOffset:null,unavailableCategories:categories};},
  async readProperty(q){const b={instanceId:q.instanceId,documentId:q.documentId,atRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,kind:q.view.kind,target:q.view.target,property:q.view.property,dimension:1};
   if(q.view.kind==='expressionSource')return {...b,expression:{enabled:true,code:'value'}};
   if(q.view.kind==='expressionState')return {...b,frame:q.view.frame,expression:{present:true,enabled:true},evaluation:{state:'evaluated',diagnostic:null}};
   return {...b,frame:q.view.frame,value:[100]};},
  keyTimelineChanged:r=>layout.push(r),showContextMenu(){},async editProperty(p){writes.push(p);return {applied:true,historyEntriesAdded:1};},translate:k=>k});
 assert.equal(await panel.refresh(true),true);await tick();await tick();
 const rowsNow=()=>tree(container).filter(n=>n.className==='lrow motion-prop-row');
 const line=rowsNow()[0];assert.ok(line);assert.equal(line._nemoPick.property,'opacity');assert.equal(line._nemoPick.controlType,null);assert.deepEqual(line._nemoPick.target,target);
 const fx=tree(container).find(n=>/\bmotion-expr-btn\b/.test(n.className||''));assert.ok(fx);
 const slot=line.nextSibling;assert.equal(slot.className,'motion-keys-slot');
 const drawers=()=>tree(container).filter(n=>/\bmotion-expr-drawer\b/.test(n.className||''));
 await fx.fire('click');await tick();await tick();
 const open=drawers().filter(n=>n.parentNode===slot&&!n.hidden);assert.equal(open.length,1,'one expression drawer, in the row slot');
 assert.match(String(open[0].className),/\blrow motion-expr-editor\b/);
 assert.equal(tree(open[0]).find(n=>/\bmotion-expr-code\b/.test(n.className||'')).value,'value');
 assert.ok(layout.includes('expression-open'));assert.equal(writes.length,0,'opening writes nothing');
 assert.equal(await panel.refresh(true),true);await tick();await tick();
 const again=drawers().filter(n=>!n.hidden);assert.equal(again.length,1);assert.strictEqual(again[0].parentNode,rowsNow()[0].nextSibling,'re-seated under the same row after a repaint');
 await tree(container).find(n=>/\bmotion-expr-btn\b/.test(n.className||'')).fire('click');await tick();
 assert.equal(drawers().filter(n=>!n.hidden).length,0);assert.ok(layout.includes('expression-close'));assert.equal(writes.length,0);
 panel.dispose();
});
// Mac trial of abad5e0b: the f(x) of a property without an expression opened nothing and said nothing. The panel is built on the first paint;
// when the native edit port was not offered at that moment (a project not presented yet) the editor was never built and every later press
// fell to the Bake offer, which has nothing to offer without an expression. The editor is now built on the press, or the press says why.
function fxPanel(withEdit){
 const Panel=require('../src/js/adapters/native-motion-property-panel.js'),doc=document(),container=doc.createElement('div');doc.body.appendChild(container);
 const pin={instanceId:'x-instance',documentId:'x-document',lifecycleGeneration:1,contentRevision:0,documentSnapshotId:'x-snapshot'},target={contextId:'scene-root',layerUid:'L0'};
 const context=()=>({pin,frame:3,viewGeneration:1,presented:{...pin,available:true,presentation:{...pin,owner:'native',status:'presented',frame:3}}});
 const row=clone(fixture.propertyPageOracle.find(r=>r.property==='opacity'));row.authored={availability:'available',keyCount:0,hasStaticOverride:false,expressionEnabled:false};
 const categories=clone(fixture.cases.find(c=>c.expectedResult).expectedResult.unavailableCategories),toasts=[],menus=[];
 const ports={document:doc,readContext:context,readSelection:()=>target,readSelections:()=>[target],readContextId:()=>target.contextId,
  async query(q){return {instanceId:q.instanceId,documentId:q.documentId,atRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,kind:q.view.kind,target:q.view.kind==='targets'?null:q.view.target,items:q.view.kind==='targets'?[{kind:'context',contextId:target.contextId},{kind:'layer',target}]:[clone(row)],nextOffset:null,unavailableCategories:categories};},
  async readProperty(q){const b={instanceId:q.instanceId,documentId:q.documentId,atRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,kind:q.view.kind,target:q.view.target,property:q.view.property,dimension:1};
   if(q.view.kind==='expressionSource')return {...b,expression:null};
   if(q.view.kind==='expressionState')return {...b,frame:q.view.frame,expression:{present:false,enabled:false},evaluation:{state:'evaluated',diagnostic:null}};
   return {...b,frame:q.view.frame,value:[100]};},
  keyTimelineChanged(){},showContextMenu:(x,y,items)=>menus.push(items),showToast:m=>toasts.push(m),translate:k=>k,editProperty:undefined};
 const panel=Panel.create(container,ports);
 if(withEdit)ports.editProperty=async()=>({applied:true,historyEntriesAdded:1});
 return {panel,container,ports,toasts,menus,fx:()=>tree(container).find(n=>/\bmotion-expr-btn\b/.test(n.className||'')),
  drawers:()=>tree(container).filter(n=>/\bmotion-expr-drawer\b/.test(n.className||'')&&!n.hidden)};
}
test('f(x) opens the expression editor once the edit port is offered, even if it was not when the panel was built',async()=>{
 const p=fxPanel(true);assert.equal(await p.panel.refresh(true),true);await tick();await tick();
 assert.equal(p.drawers().length,0);await p.fx().fire('click');await tick();await tick();
 assert.equal(p.drawers().length,1,'the editor drawer is open under the row');assert.deepEqual(p.toasts,[]);assert.deepEqual(p.menus,[]);
 p.panel.dispose();
});
test('f(x) without an edit port says that expression editing is unavailable instead of doing nothing',async()=>{
 const p=fxPanel(false);assert.equal(await p.panel.refresh(true),true);await tick();await tick();
 await p.fx().fire('click');await tick();
 assert.equal(p.drawers().length,0);assert.deepEqual(p.toasts,['Expression editing is unavailable.']);assert.deepEqual(p.menus,[]);
 p.panel.dispose();
});
// #2256 B-comp-edit-rest: the Motion inspector of an ENTERED component (baseline enterSymbol swapped state.layers, so the Motion panel worked on the component's layers).
// The scene's own paint is skipped while a component is entered, so Project asks paintMotionHeld for the inspector: real UI, Binding, Panel and SDK.
test('inside an entered component the Motion inspector reads and lists the ENTERED rows with the held context id',async()=>{
 const h=host();h.paint();await h.settle();const before=h.calls.length;
 Object.assign(h.root,{NemoNativeComponentContext:{presented:()=>({contextId:'comp-a',totalFrames:12,fps:12}),layers:()=>[{layerUid:'in-1',name:'Inner 1'},{layerUid:'in-2',name:'Inner 2'}]}});
 h.root.state.activeSymbolId='comp-a';h.root.state.activeLayerIdx=1;h.root._layerSel=[1];h.root.state.currentFrame=3;
 // The owner lists the component's own targets (the fixture owner only knows the scene root's), exactly as object_property_targets.rs does for a component.
 const read=h.ports.readPropertyMetadata;
 h.ports.readPropertyMetadata=async selector=>{const result=await read(selector);
  if(result.kind==='targets')result.items=[{kind:'context',contextId:'comp-a'},{kind:'layer',target:{contextId:'comp-a',layerUid:'in-1'}},{kind:'layer',target:{contextId:'comp-a',layerUid:'in-2'}}];return result;};
 UI.paintMotionHeld(h.root,h.ports);await h.settle();
 const views=h.calls.slice(before).map(c=>c.payload&&c.payload.view).filter(v=>v&&v.target);
 assert.ok(views.length>0,'a property read was sent');
 assert.ok(views.every(v=>v.target.contextId==='comp-a'&&v.target.layerUid==='in-2'),'every read names the held context and the active ENTERED row');
 assert.ok(h.rows().length>5,'the property rows are listed');h.retire();
});
// Mac runs 7 and 8 (#2986): values follow the frame, the panel stays on screen. The owner answers after a delay, as the desktop host does.
// A rawSample at frame f reads [10f, 10f+1, …]; the property dimension is the one its metadata row declared.
function valued(h,delay=4){const dims=new Map(),samples=[],keyReads=[],read=h.ports.readPropertyMetadata;
 h.ports.readPropertyMetadata=async selector=>{const result=await read(selector);if(result.kind==='properties')result.items.forEach(row=>dims.set(row.property,row.dimension));return result;};
 h.ports.readProperty=async q=>{await new Promise(r=>setTimeout(r,delay));const v=q.view,head={instanceId:q.instanceId,documentId:q.documentId,atRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,kind:v.kind,target:v.target,property:v.property};
  if(v.kind==='rawSample'){samples.push([v.target.layerUid,v.property,v.frame]);const d=dims.get(v.property)||1;return {...head,dimension:d,frame:v.frame,value:Array.from({length:d},(_,i)=>v.frame*10+i)};}
  keyReads.push(h.root.state.currentFrame);return {...head,dimension:dims.get(v.property)||1,trackPresent:true,items:[],nextOffset:null};};
 return {samples,keyReads,inputs:()=>tree(h.nodes['motion-props-body']).filter(n=>n.tagName==='INPUT'&&/\bmotion-val\b/.test(n.className||'')&&!/\bmotion-key-influence\b/.test(n.className)).map(n=>n.value)}; // the value boxes only: the drawer's influence box shares the class
}
const wait=ms=>new Promise(r=>setTimeout(r,ms));
async function until(fn,ms=1500){const end=Date.now()+ms;while(!fn()){if(Date.now()>end)return false;await wait(2);}return true;}
const same=(a,b)=>a.length===b.length&&a.every((n,i)=>n===b[i]);
const atFrame=f=>value=>value!==''&&Math.floor(Number(value)/10)===f;
function enter(h,frame){Object.assign(h.root,{NemoNativeComponentContext:{presented:()=>({contextId:'comp-a',totalFrames:12,fps:12}),layers:()=>[{layerUid:'in-1',name:'Inner 1'}]}});
 h.root.state.activeSymbolId='comp-a';h.root.state.activeLayerIdx=0;h.root._layerSel=[0];h.root.state.currentFrame=frame;
 const read=h.ports.readPropertyMetadata;h.ports.readPropertyMetadata=async selector=>{const result=await read(selector);
  if(result.kind==='targets')result.items=[{kind:'context',contextId:'comp-a'},{kind:'layer',target:{contextId:'comp-a',layerUid:'in-1'}}];return result;};}
test('inside an entered component a frame change re-reads the values in place at the new frame',async()=>{
 const h=host(),v=valued(h);h.paint();await h.settle();enter(h,3);
 UI.paintMotionHeld(h.root,h.ports);await h.settle();assert.ok(await until(()=>v.inputs().length&&v.inputs().every(atFrame(3))),'frame 3 values');
 const rows=h.rows();assert.ok(rows.length>5);
 h.root.state.currentFrame=4;UI.paintMotionHeld(h.root,h.ports);
 assert.notEqual(h.status(),'Loading properties…','a frame change is not a new view');assert.ok(v.inputs().every(atFrame(3)),'the shown values stay until the new read lands');
 assert.ok(await until(()=>v.inputs().every(atFrame(4))),'the values follow the frame');
 assert.ok(same(h.rows(),rows),'the same rows stay on screen');assert.equal(h.status(),'');h.retire();
});
// Mac run 8: playing inside a component blinked between the rows and "Loading properties…" on every tick.
test('playback ticks inside an entered component keep the panel and its last values on screen, then land on the stop frame',async()=>{
 const h=host(),v=valued(h,6);h.paint();await h.settle();enter(h,3);
 UI.paintMotionHeld(h.root,h.ports);await h.settle();assert.ok(await until(()=>v.inputs().length&&v.inputs().every(atFrame(3))));
 const rows=h.rows(),statuses=[],blank=[];h.root.state.playing=true;const before=v.samples.length;
 for(let f=4;f<=11;f++){h.root.state.currentFrame=f;UI.paintMotionHeld(h.root,h.ports);
  for(let k=0;k<2;k++){statuses.push(h.status());if(v.inputs().some(x=>x===''))blank.push(f);assert.ok(same(h.rows(),rows),'frame '+f+': the rows stay');await wait(2);}}
 assert.ok(!statuses.includes('Loading properties…'),'no loading placeholder while playing');assert.deepEqual(blank,[],'no value is blanked while playing');
 const perTick=(v.samples.length-before)/8;assert.ok(v.samples.length-before<8*rows.length,'reads are coalesced, not one batch per tick ('+perTick+')');
 h.root.state.playing=false;UI.paintMotionHeld(h.root,h.ports);
 assert.ok(await until(()=>v.inputs().every(atFrame(11))),'the values land on the frame playback stopped at');assert.ok(same(h.rows(),rows));h.retire();
});
test('an open key drawer stays open through playback ticks inside an entered component and is read again at the stop frame',async()=>{
 const h=host(),v=valued(h,3);h.paint();await h.settle();enter(h,3);
 UI.paintMotionHeld(h.root,h.ports);await h.settle();assert.ok(await until(()=>v.inputs().length&&v.inputs().every(atFrame(3))));
 const body=h.nodes['motion-props-body'],drawers=()=>tree(body).filter(n=>/\bmotion-keys-drawer\b/.test(n.className||'')&&!n.hidden);
 await h.stopwatch().fire('click',{altKey:true});assert.ok(await until(()=>drawers().length===1),'the drawer opens');
 h.root.state.playing=true;
 for(let f=4;f<=8;f++){h.root.state.currentFrame=f;UI.paintMotionHeld(h.root,h.ports);assert.equal(drawers().length,1,'frame '+f+': the drawer stays');await wait(2);}
 h.root.state.playing=false;UI.paintMotionHeld(h.root,h.ports);
 assert.ok(await until(()=>v.keyReads.some(r=>r>=8)&&v.inputs().every(atFrame(8))),'the drawer and the values are read again at the stop frame');
 assert.equal(drawers().length,1,'the drawer is still open');h.retire();
});
// Mac run 8: a component INSTANCE in the scene (its own layer row, nothing entered). Nothing else invalidates its scope on a frame change, so
// the presented refresh (paintMotionInspector) must re-read its values at the playhead, as the baseline Motion panel shows them.
test('at the scene root a presented frame refresh re-reads the values of a layer nothing else invalidates',async()=>{
 const h=host(),v=valued(h);h.paint();await h.settle();assert.ok(await until(()=>v.inputs().length&&v.inputs().every(atFrame(0))),'frame 0 values');
 const rows=h.rows();h.root.state.currentFrame=5;assert.equal(UI.paintMotionInspector(h.root),true);
 assert.notEqual(h.status(),'Loading properties…');assert.ok(await until(()=>v.inputs().every(atFrame(5))),'the values follow the frame');
 assert.ok(same(h.rows(),rows));assert.ok(v.samples.some(s=>s[0]==='L0'&&s[2]===5),'the active row is sampled at the new frame');h.retire();
});
test('paintMotionHeld does nothing at the scene root and outside Motion',async()=>{
 const h=host();h.paint();await h.settle();const before=h.calls.length;
 UI.paintMotionHeld(h.root,h.ports);await h.settle();
 assert.equal(h.calls.length,before,'no context is entered: the scene paint owns the inspector');
 Object.assign(h.root,{NemoNativeComponentContext:{presented:()=>({contextId:'comp-a',totalFrames:12,fps:12}),layers:()=>[{layerUid:'in-1',name:'Inner 1'}]}});
 h.root.state.appMode='anim2d';UI.paintMotionHeld(h.root,h.ports);await h.settle();
 assert.equal(h.calls.length,before,'Animation 2D has no Motion inspector');h.retire();
});
// Baseline motion.js handlePropShortcut/revealAnimated: a second press of the same key clears the filter, and the sidebar
// Transform group lists every row of the selection again (the fold only concerns the timeline accordion).
test('a second press of a property key or of U restores every row of the sidebar',async()=>{const h=host();h.paint();await h.settle();
 const all=h.rows().map(r=>r.dataset.property);assert.ok(all.length>5);
 for(const key of ['t','p']){await h.doc.body.fire('keydown',{key});await h.settle();assert.equal(h.rows().length,1,key+' isolates one row');
  await h.doc.body.fire('keydown',{key});await h.settle();assert.deepEqual(h.rows().map(r=>r.dataset.property),all,'second '+key+' restores all rows');}
 await h.doc.body.fire('keydown',{key:'u'});await h.settle();await h.doc.body.fire('keydown',{key:'u'});await h.settle();
 assert.deepEqual(h.rows().map(r=>r.dataset.property),all,'second U restores all rows');
 assert.equal(tree(h.nodes['motion-props-body']).filter(n=>n.className==='native-motion-unavailable-group').length,0);h.retire();});
test('the static Motion placeholder is hidden once the native Motion editor has painted',async()=>{const h=host();h.paint();await h.settle();
 const notes=tree(h.nodes['props-panel']).filter(n=>n.attrs&&n.attrs.role==='status'&&/Native Motion property values and edits are unavailable/.test(n.textContent)&&!n.children.length);
 assert.equal(notes.length,1);assert.equal(notes[0].hidden,true);assert.ok(h.rows().length>5);h.retire();});
// A project holding a component lists its context beside the scene's in the targets read: the scene inspector stays the scene's
// (baseline motion.js renders the active layer's properties whatever components the project declares), and its known key selection
// still reaches the range drag (native-layer-range-desktop.js selected()).
test('a project that declares a component keeps the scene Motion inspector and its key selection readable',async()=>{
 const h=host({extraTargets:[{kind:'context',contextId:'comp-a'},{kind:'layer',target:{contextId:'comp-a',layerUid:'in-1'}}]});
 h.root.NemoNativeComponentContext={SCENE:'scene-root',presented:()=>null,contextId:()=>'scene-root'};
 h.paint();await h.settle();
 assert.ok(h.rows().length>5,'scene properties are listed');assert.equal(h.status(),'');
 const keys=UI.readSelectedMotionKeys(h.root,h.ports.currentSession().info());
 assert.ok(keys,'the scene key selection is known');assert.deepEqual(keys.keys,[]);assert.equal(keys.isCurrent(),true);h.retire();
});
