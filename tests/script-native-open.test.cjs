'use strict';
// CS8-SDK (#2354, I33 follow-up): "Open Script…" on a native desktop project, under the real legacy-writer wrap list
// (native-opacity-operations.js install), the real script runner (nemo-script.js), the real picker (script-native-open.js)
// and the real native script facade (script-native-api.js).
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const Api=require('../src/js/application/script-native-api.js'),Open=require('../src/js/application/script-native-open.js');
const Operations=require('../src/js/application/native-opacity-operations.js'),Viewport=require('../src/js/application/native-opacity-viewport.js');
const Surface=require('../src/js/adapters/native-opacity-legacy-surface.js'),Controls=require('../src/js/adapters/i18n-native-ui.js');
const SCRIPT_SOURCE=fs.readFileSync(path.join(__dirname,'../src/js/nemo-script.js'),'utf8');
const turn=()=>new Promise(r=>setImmediate(r));

// Just enough DOM for the picker: an input records its click and its change listener; FileReader hands back the chosen text.
function fakeDom(){
  const inputs=[];
  const make=tag=>{const e={tag,style:{},listeners:{},clicks:0,removed:false,files:null,
    addEventListener(k,f){e.listeners[k]=f;},click(){e.clicks++;},remove(){e.removed=true;}};if(tag==='input')inputs.push(e);return e;};
  const document={body:{appendChild(c){return c;}},createElement:make};
  class FileReader{readAsText(f){this.result=f.text;this.onload();}}
  // Picks a file in the last picker shown.
  const choose=(name,text)=>{const inp=inputs[inputs.length-1];inp.files=[{name,text}];inp.listeners.change();};
  return {document,FileReader,inputs,choose};
}

// A desktop window: real nemo-script.js, the real native script modules, an open (or absent) native document, and the
// real legacy-writer wrap list installed through native-opacity-operations.js over the real wrapWriter.
function desktop({documentOpen=true,facade=true,picker=true,tauri=true,cutover=true}={}){
  const info={instanceId:'i',documentId:'d',lifecycleGeneration:1,contentRevision:0,fps:24,canvasW:8,canvasH:8,totalFrames:12,
    layers:[{layerUid:'a',name:'A',visible:true},{layerUid:'b',name:'B',visible:true}]};
  const sent=[],toasts=[],denied=[],dom=fakeDom();
  const session={blocksLegacy:()=>true,isActive:()=>true,info:()=>info};
  const writes={rename:async(uid,name)=>{sent.push(['rename',uid,name]);info.contentRevision++;info.layers=info.layers.map(l=>l.layerUid===uid?{...l,name}:l);return {ok:true,applied:true};}};
  // state.layers is the legacy document: any read or write of it is recorded.
  const legacy=[],state={currentFrame:0,activeLayerIdx:0};
  Object.defineProperty(state,'layers',{get(){legacy.push('read');return [];},set(){legacy.push('write');}});
  const ctx={Promise,Error,Object,Array,JSON,setTimeout,document:dom.document,FileReader:dom.FileReader,
    showToast:m=>toasts.push(m),SM:{t:k=>k==='toastExecutedSuffix'?' » exécuté':k},SMMotion:{},
    state,_layerSel:[],goToFrame(){},NemoNativeLayerPlayheadCutUI:{scripting:()=>function(){}},
    NemoNativeObjectProject:{desktop:()=>documentOpen?session:null},NemoScriptNativeWrites:{create:()=>writes}};
  if(tauri)ctx.__TAURI__={core:{}};
  if(facade)ctx.NemoScriptNativeApi=Api;
  if(picker)ctx.NemoScriptNativeOpen=Open;
  ctx.window=ctx;vm.createContext(ctx);vm.runInContext(SCRIPT_SOURCE,ctx,{filename:'nemo-script.js'});
  const entries={...ctx.SMScript},wrapped=[];
  const lifecycle={inspect:()=>({phase:'legacy',session:null}),isActive:()=>false,blocksLegacy:()=>false,identity:()=>null,getNativeIdentity:()=>null};
  const surface={installGuard(){},publish(){return ()=>{};},extensionOpen:()=>false,
    // The desktop host admits no implicit legacy write: every wrapped entry refuses.
    wrap(target,names,prefix,allow){
      const targets={global:ctx,timeline:ctx.SM,motion:ctx.SMMotion,script:ctx.SMScript,plugin:ctx.SMPlugin};
      const off=names.filter(name=>targets[target]&&typeof targets[target][name]==='function')
        .map(name=>{wrapped.push(prefix+name);return Surface.wrapWriter(targets[target],name,kind=>{denied.push(kind);return false;},prefix+name);});
      return ()=>off.forEach(d=>d());
    }};
  if(cutover)Operations.create(lifecycle,{surface,document:{prepareNativeOpacity(){throw new Error('unused');}}},{},Viewport,{create(){return {handle(){},disposeSession(){}};}}).install();
  const legacyUntouched=()=>legacy.length===0;
  return {ctx,dom,sent,toasts,denied,wrapped,entries,info,legacyUntouched};
}

test('the real wrap list leaves SMScript.openFile to the picker; the legacy builder SMScript.api stays refused',()=>{
  const d=desktop();
  assert.ok(!d.wrapped.includes('script-openFile'),'openFile is not a legacy writer');
  assert.strictEqual(d.ctx.SMScript.openFile,d.entries.openFile);
  assert.ok(d.wrapped.includes('script-api'));assert.equal(d.ctx.SMScript.api(),false);assert.deepEqual(d.denied,['script-api']);
});

test('on an open native document Open Script picks the file and its writes drain through the native entries',async()=>{
  const d=desktop();
  assert.equal(d.ctx.SMScript.openFile(),true);
  assert.equal(d.dom.inputs.length,1);assert.equal(d.dom.inputs[0].clicks,1);assert.equal(d.dom.inputs[0].accept,'.js,.nemo');
  d.dom.choose('rename.js','nemo.layer("A").name = "From script"; nemo.layerCount');
  await turn();await turn();
  assert.deepEqual(d.sent,[['rename','a','From script']]);
  assert.deepEqual(d.toasts,['Script « rename.js » exécuté']);
  assert.equal(d.ctx.__nemoScriptLast.ok,true);assert.equal(d.ctx.__nemoScriptLast.value,2);assert.equal(d.dom.inputs[0].removed,true);
  assert.deepEqual(d.denied,[],'no entry reached the legacy-writer refusal');assert.ok(d.legacyUntouched(),'state.layers is untouched');
});

test('a script calling a member with no native operation gets its typed refusal in the toast; nothing is written',async()=>{
  const d=desktop();d.ctx.SMScript.openFile();
  d.dom.choose('pivot.js','nemo.layer("A").name = "Never"; nemo.addPivot("x")');
  await turn();await turn();
  assert.equal(d.ctx.__nemoScriptLast.ok,false);assert.equal(d.ctx.__nemoScriptLast.code,'unavailable');
  assert.equal(d.toasts.length,1);assert.match(d.toasts[0],/^« pivot\.js » : /);
  assert.deepEqual(d.sent,[],'a failing script sends nothing');assert.deepEqual(d.denied,[]);assert.ok(d.legacyUntouched());
});

test('without an active native document or the native script module, Open Script refuses before any picker',()=>{
  const none=desktop({documentOpen:false});
  assert.equal(none.ctx.SMScript.openFile(),false);assert.equal(none.dom.inputs.length,0);
  assert.deepEqual(none.toasts,['Scripts run on an open native document only.']);
  const noFacade=desktop({facade:false});
  assert.equal(noFacade.ctx.SMScript.openFile(),false);assert.equal(noFacade.dom.inputs.length,0);
  assert.deepEqual(noFacade.toasts,['Scripts require the native script module (not loaded).']);
  const noPicker=desktop({picker:false});
  assert.equal(noPicker.ctx.SMScript.openFile(),false);assert.equal(noPicker.dom.inputs.length,0);
  for(const d of [none,noFacade,noPicker]){assert.deepEqual(d.sent,[]);assert.deepEqual(d.denied,[]);assert.ok(d.legacyUntouched());}
  // ready() is the predicate the app menu asks (app-menu-targets.js ctx-nemo-script).
  assert.equal(Open.ready(desktop().ctx),true);assert.equal(Open.ready(none.ctx),false);assert.equal(Open.ready(noFacade.ctx),false);
});

test('a document closed after the picker opened gets no write: the run refuses and the toast says why',async()=>{
  const d=desktop();d.ctx.SMScript.openFile();
  d.ctx.NemoNativeObjectProject.desktop=()=>null;
  d.dom.choose('late.js','nemo.layer("A").name = "Late"');
  await turn();
  assert.deepEqual(d.sent,[]);assert.deepEqual(d.toasts,['« late.js » : Scripts run on an open native document only.']);
});

test('a host with no native model (the browser build) shows the picker as before',()=>{
  const d=desktop({tauri:false,documentOpen:false,facade:false,cutover:false});
  assert.equal(Open.refusal(d.ctx),null);
  assert.equal(d.ctx.SMScript.openFile(),true);assert.equal(d.dom.inputs.length,1);assert.equal(d.dom.inputs[0].clicks,1);
});

test('the refusals go through SM.t: the English sentence is the key and stays the fallback',async()=>{
  const fr=desktop({documentOpen:false});fr.ctx.SM.t=k=>Controls.fr[k]||k;
  assert.equal(fr.ctx.SMScript.openFile(),false);assert.deepEqual(fr.toasts,['Les scripts ne fonctionnent que sur un document natif ouvert.']);
  const mod=desktop({facade:false});mod.ctx.SM.t=k=>Controls.es[k]||k;
  mod.ctx.SMScript.openFile();assert.deepEqual(mod.toasts,['Los scripts requieren el módulo nativo de scripts (no cargado).']);
  const late=desktop();late.ctx.SM.t=k=>Controls.ja[k]||k;late.ctx.SMScript.openFile();
  late.ctx.NemoNativeObjectProject.desktop=()=>null;late.dom.choose('late.js','1');await turn();
  assert.deepEqual(late.toasts,['« late.js » : スクリプトは開いているネイティブドキュメントでのみ動作します。']);
  const bare=desktop({documentOpen:false});delete bare.ctx.SM.t;
  bare.ctx.SMScript.openFile();assert.deepEqual(bare.toasts,['Scripts run on an open native document only.']);
});
