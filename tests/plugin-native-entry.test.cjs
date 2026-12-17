'use strict';
// CS8-SDK (#2354, I34): the Plugins entry points on a native desktop project, under the real legacy-writer wrap list
// (native-opacity-operations.js install) and the real plugin host (nemo-plugin.js) and native script facade.
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const Api=require('../src/js/application/script-native-api.js'),Plugin=require('../src/js/application/script-native-plugin.js');
const Operations=require('../src/js/application/native-opacity-operations.js'),Viewport=require('../src/js/application/native-opacity-viewport.js');
const Surface=require('../src/js/adapters/native-opacity-legacy-surface.js'),Controls=require('../src/js/adapters/i18n-native-ui.js');
const PLUGIN_SOURCE=fs.readFileSync(path.join(__dirname,'../src/js/nemo-plugin.js'),'utf8');
const turn=()=>new Promise(r=>setImmediate(r));
const enc=s=>new TextEncoder().encode(s);
const PACKAGE={'nemo-plugin.json':enc('{"name":"Fixture","id":"fixture","main":"index.html"}'),'index.html':enc('<html><head></head><body>x</body></html>')};

// A stored (method 0) zip of PACKAGE, so loadArchive runs its real central-directory walk.
function storedZip(files){
  const locals=[],central=[];let offset=0;
  const u16=n=>[n&255,(n>>8)&255],u32=n=>[n&255,(n>>8)&255,(n>>16)&255,(n>>>24)&255];
  for(const [name,data] of Object.entries(files)){
    const n=enc(name),local=[...u32(0x04034b50),...u16(20),...u16(0),...u16(0),...u16(0),...u16(0),...u32(0),...u32(data.length),...u32(data.length),...u16(n.length),...u16(0),...n,...data];
    central.push([...u32(0x02014b50),...u16(20),...u16(20),...u16(0),...u16(0),...u16(0),...u16(0),...u32(0),...u32(data.length),...u32(data.length),...u16(n.length),...u16(0),...u16(0),...u16(0),...u16(0),...u32(0),...u32(offset),...n]);
    locals.push(local);offset+=local.length;
  }
  const dir=central.flat(),count=central.length;
  return new Uint8Array([...locals.flat(),...dir,...u32(0x06054b50),...u16(0),...u16(0),...u16(count),...u16(count),...u32(dir.length),...u32(offset),...u16(0)]).buffer;
}

// Just enough DOM for mount() and openFile(): elements are inert records, the iframe keeps its srcdoc, an input records its click.
function fakeDom(){
  const make=tag=>{const e={tag,style:{},children:[],className:'',parentNode:null,_text:'',clicks:0,
    appendChild(c){c.parentNode=e;e.children.push(c);return c;},addEventListener(){},click(){e.clicks++;},remove(){if(e.parentNode)e.parentNode.children=e.parentNode.children.filter(x=>x!==e);e.parentNode=null;},
    insertBefore(c){c.parentNode=e;e.children.unshift(c);},removeChild(c){c.parentNode=null;e.children=e.children.filter(x=>x!==c);},replaceChild(c,o){e.children=e.children.map(x=>x===o?c:x);},
    set textContent(v){e._text=v;},get textContent(){return e._text;},get firstChild(){return e.children[0]||null;},offsetLeft:0,offsetTop:0};return e;};
  const body=make('body'),frames=[],inputs=[];
  const document={body,createElement(tag){const e=make(tag);if(tag==='iframe')frames.push(e);if(tag==='input')inputs.push(e);return e;},addEventListener(){}};
  class DOMParser{parseFromString(){const head=make('head'),d=make('html');d.querySelector=sel=>sel==='head'?head:null;d.querySelectorAll=()=>[];d.createElement=t=>make(t);
    d.documentElement={get outerHTML(){return head.children.map(c=>c._text).join('\n');}};return d;}}
  return {document,DOMParser,frames,inputs};
}

// A desktop window: real nemo-plugin.js, the real native script modules, an open (or absent) native document, and the
// real legacy-writer wrap list installed through native-opacity-operations.js over the real wrapWriter.
function desktop({documentOpen=true,facade=true,tauri=true,cutover=true}={}){
  const info={instanceId:'i',documentId:'d',lifecycleGeneration:1,contentRevision:0,fps:24,canvasW:8,canvasH:8,totalFrames:12,
    layers:[{layerUid:'a',name:'A',visible:true},{layerUid:'b',name:'B',visible:true}]};
  const sent=[],toasts=[],legacy=[],denied=[],dom=fakeDom();
  const session={blocksLegacy:()=>true,isActive:()=>true,info:()=>info};
  const writes={rename:async(uid,name)=>{sent.push(['rename',uid,name]);info.contentRevision++;info.layers=info.layers.map(l=>l.layerUid===uid?{...l,name}:l);return {ok:true,applied:true};}};
  const ctx={TextDecoder,TextEncoder,JSON,Promise,Error,Object,Array,Uint8Array,setTimeout,btoa,document:dom.document,DOMParser:dom.DOMParser,
    showToast:m=>toasts.push(m),SM:{t:k=>k},SMMotion:{},state:{currentFrame:0,activeLayerIdx:0},_layerSel:[],goToFrame(){},
    NemoNativeObjectProject:{desktop:()=>documentOpen?session:null},NemoScriptNativeWrites:{create:()=>writes},
    SMScript:{openFile(){legacy.push('SMScript.openFile');},api(){legacy.push('SMScript.api');return {};}}};
  if(tauri)ctx.__TAURI__={core:{}};
  if(facade){ctx.NemoScriptNativeApi=Api;ctx.NemoScriptNativePlugin=Plugin;}
  ctx.window=ctx;vm.createContext(ctx);vm.runInContext(PLUGIN_SOURCE,ctx,{filename:'nemo-plugin.js'});
  const entries={...ctx.SMPlugin},wrapped=[];
  const lifecycle={inspect:()=>({phase:'legacy',session:null}),isActive:()=>false,blocksLegacy:()=>false,identity:()=>null,getNativeIdentity:()=>null};
  const surface={installGuard(){},publish(){return ()=>{};},extensionOpen:()=>ctx.SMPlugin.openCount()>0,
    // The desktop host admits no implicit legacy write: every wrapped entry refuses.
    wrap(target,names,prefix,allow){
      const targets={global:ctx,timeline:ctx.SM,motion:ctx.SMMotion,script:ctx.SMScript,plugin:ctx.SMPlugin};
      const off=names.map(name=>{wrapped.push(prefix+name);return Surface.wrapWriter(targets[target],name,kind=>{denied.push(kind);return false;},prefix+name);});
      return ()=>off.forEach(d=>d());
    }};
  if(cutover)Operations.create(lifecycle,{surface,document:{prepareNativeOpacity(){throw new Error('unused');}}},{},Viewport,{create(){return {handle(){},disposeSession(){}};}}).install();
  return {ctx,dom,sent,toasts,legacy,denied,wrapped,entries,info};
}

test('the real wrap list leaves the plugin entry points to the plugin host; the legacy script builder stays refused',()=>{
  const d=desktop();
  for(const name of ['openFile','loadArchive','loadFiles']){
    assert.ok(!d.wrapped.includes('plugin-'+name),name+' is not a legacy writer');
    assert.strictEqual(d.ctx.SMPlugin[name],d.entries[name]);
  }
  // The I33 follow-up takes SMScript.openFile off the list too (tests/script-native-open.test.cjs); SMScript.api stays refused.
  assert.ok(!d.wrapped.includes('script-openFile'));assert.ok(d.wrapped.includes('script-api'));
  assert.equal(d.ctx.SMScript.api(),false);assert.deepEqual(d.denied,['script-api']);assert.deepEqual(d.legacy,[]);
});

test('on an open native document loadFiles and loadArchive mount the panel and its writes drain through the native entries (I34)',async()=>{
  const d=desktop();
  const loaded=d.ctx.SMPlugin.loadFiles(PACKAGE);
  assert.equal(loaded.manifest.id,'fixture');assert.equal(d.ctx.SMPlugin.openCount(),1);
  assert.match(d.dom.frames[0].srcdoc,/parent\.SMPlugin\.hostApi\("fixture"/);
  // What the iframe bridge evaluates: the host hands over the native facade, never the legacy builder.
  const nemo=d.ctx.SMPlugin.hostApi('fixture',()=>d.ctx.SMScript.api());
  assert.equal(nemo.layerCount,2);nemo.layer('A').name='From plugin';await turn();
  assert.deepEqual(d.sent,[['rename','a','From plugin']]);assert.deepEqual(d.legacy,[]);
  d.ctx.SMPlugin.closeAll();
  const archived=await d.ctx.SMPlugin.loadArchive(storedZip(PACKAGE));
  assert.equal(archived.manifest.name,'Fixture');assert.equal(d.ctx.SMPlugin.openCount(),1);assert.equal(d.dom.frames.length,2);
  assert.deepEqual(d.denied,[],'no plugin entry reached the legacy-writer refusal');
});

test('openFile shows the package picker on an open native document and refuses before it otherwise',()=>{
  const ready=desktop();ready.ctx.SMPlugin.openFile();
  assert.equal(ready.dom.inputs.length,1);assert.equal(ready.dom.inputs[0].clicks,1);assert.deepEqual(ready.toasts,[]);
  const none=desktop({documentOpen:false});
  assert.equal(none.ctx.SMPlugin.openFile(),false);assert.equal(none.dom.inputs.length,0);
  assert.deepEqual(none.toasts,['Plugins run on an open native document only.']);
  const noFacade=desktop({facade:false});
  assert.equal(noFacade.ctx.SMPlugin.openFile(),false);assert.equal(noFacade.dom.inputs.length,0);assert.match(noFacade.toasts[0],/native script module/);
});

test('without an open native document or the facade, nothing mounts and nothing is written',async()=>{
  for(const opts of [{documentOpen:false},{facade:false}]){
    const d=desktop(opts);
    assert.throws(()=>d.ctx.SMPlugin.loadFiles(PACKAGE),opts.facade===false?/native script module/:/open native document only/);
    await assert.rejects(d.ctx.SMPlugin.loadArchive(storedZip(PACKAGE)));
    assert.equal(d.ctx.SMPlugin.openCount(),0);assert.equal(d.dom.frames.length,0);assert.deepEqual(d.sent,[]);assert.deepEqual(d.legacy,[]);
  }
});

test('a host with no native model (the browser build) mounts as before and keeps the legacy builder',()=>{
  const d=desktop({tauri:false,documentOpen:false,cutover:false});
  assert.equal(d.ctx.SMPlugin.loadFiles(PACKAGE).manifest.id,'fixture');assert.equal(d.ctx.SMPlugin.openCount(),1);
  d.ctx.SMPlugin.hostApi('fixture',()=>d.ctx.SMScript.api());assert.deepEqual(d.legacy,['SMScript.api']);
});

test('a plugin calling a member with no native operation gets a typed unavailable for that member; the panel keeps working',async()=>{
  const d=desktop();d.ctx.SMPlugin.loadFiles(PACKAGE);
  const nemo=d.ctx.SMPlugin.hostApi('fixture',()=>d.ctx.SMScript.api());
  assert.throws(()=>nemo.layer('A').mergeWith([nemo.layer('B')]),e=>e.code==='unavailable'&&e.row==='sdk:nemo-script.Layer.mergeWith'&&e.reason==='no-native-layer-merge');
  assert.throws(()=>nemo.layer('A').motionBlur,e=>e.code==='unavailable'&&e.reason==='no-native-motion-blur');
  await turn();
  assert.deepEqual(d.sent,[]);assert.deepEqual(d.legacy,[],'no fallback to the legacy builder');
  nemo.layer('B').name='Still works';await turn();
  assert.deepEqual(d.sent,[['rename','b','Still works']]);
});

test('the refusals go through SM.t: the English sentence is the key and stays the fallback',()=>{
  const fr=desktop({documentOpen:false});fr.ctx.SM.t=k=>Controls.fr[k]||k;
  assert.equal(fr.ctx.SMPlugin.openFile(),false);assert.deepEqual(fr.toasts,['Les plugins ne fonctionnent que sur un document natif ouvert.']);
  const mod=desktop({facade:false});mod.ctx.SM.t=k=>Controls.fr[k]||k;
  assert.throws(()=>mod.ctx.SMPlugin.loadFiles(PACKAGE),/module natif des scripts/);
  const bare=desktop({documentOpen:false});delete bare.ctx.SM.t;
  assert.throws(()=>bare.ctx.SMPlugin.loadFiles(PACKAGE),/^Error: Plugins run on an open native document only\.$/);
});
