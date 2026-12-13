'use strict';
// U04 (#2370): the real app menu (timeline.js initAppMenu) against its declared desktop targets (app-menu-targets.js).
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const Targets=require('../src/js/application/app-menu-targets.js'),Plugin=require('../src/js/application/script-native-plugin.js');
const ScriptOpen=require('../src/js/application/script-native-open.js');
const timeline=fs.readFileSync(path.join(__dirname,'../src/js/timeline.js'),'utf8');
function source(name){const start=timeline.indexOf('function '+name+'(');assert.ok(start>=0,name);let at=timeline.indexOf('{',start),depth=1,end=at+1;
  while(depth){if(timeline[end]==='{')depth++;if(timeline[end]==='}')depth--;end++;}return timeline.slice(start,end);}

// Builds the menu once with every target recorded; returns the items as shown and what each click reached.
function menu({desktop=true,targets=true,kitsu=false,scriptApi=false,scriptOpen=false,pluginFacade=false,documentOpen=true,documentActive=documentOpen,frozen3d=true}={}){
  const clicked=[],calls=[],notices=[],menus=[],listeners={};
  const el=(id)=>({id,click(){clicked.push(id);},addEventListener(k,f){listeners[id+':'+k]=f;},getBoundingClientRect:()=>({left:0,bottom:0}),classList:{toggle(){}}});
  const call=(name)=>()=>calls.push(name);
  const win={
    SM:{t:(k)=>k},showContextMenu:(x,y,items)=>menus.push(items),showToast:(m)=>notices.push(m),
    SMProject:{getCurrentLabel:()=>'Untitled',open:call('SMProject.open'),save:call('SMProject.save'),saveAs:call('SMProject.saveAs')},
    SMScript:{openFile:call('SMScript.openFile')},SMPlugin:{openFile:call('SMPlugin.openFile')},SMSecondViewer:{open:call('SMSecondViewer.open')},
    SMSvgImport:{openFile:call('SMSvgImport.openFile')},SMRenderManager:{open:call('SMRenderManager.open')},
    SMKitsu:{getCurrentShot:()=>kitsu?{projectName:'P',shotName:'S'}:null},SM_FROZEN_IN_DEV:{import3d:frozen3d},
    NemoNativeObjectProject:{desktop:()=>({blocksLegacy:()=>documentOpen,isActive:()=>documentActive})}};
  if(desktop)win.__TAURI__={core:{}};
  if(targets)win.NemoAppMenuTargets=Targets;
  if(scriptApi)win.NemoScriptNativeApi={};
  if(scriptOpen){win.NemoScriptNativeApi={};win.NemoScriptNativeOpen=ScriptOpen;}
  if(pluginFacade){win.NemoScriptNativeApi={};win.NemoScriptNativePlugin=Plugin;}
  win.window=win;
  win.document={readyState:'complete',getElementById:el,querySelector:()=>null,addEventListener(){}};
  const ctx=vm.createContext(win);
  vm.runInContext(source('clickEl')+source('openObjReference')+source('initAppMenu')+';initAppMenu();',ctx);
  listeners['app-menu-btn:click']({stopPropagation(){}});
  return {items:menus[0]||null,clicked,calls,notices};
}
const actions=(items)=>Array.from(items).filter((i)=>i&&!i.sep&&!i.disabled&&typeof i.action==='function');

test('every app-menu action has a stable id and a declared desktop target',()=>{
  const {items}=menu({kitsu:true,frozen3d:false});
  const ids=actions(items).map((i)=>i.id);
  assert.equal(new Set(ids).size,ids.length,'ids are unique');
  assert.ok(ids.every(Boolean),'every action has an id');
  assert.deepEqual(ids.filter((id)=>!Object.prototype.hasOwnProperty.call(Targets.targets,id)),[],'an unclassified action must be declared');
  assert.deepEqual(Object.keys(Targets.targets).filter((id)=>!ids.includes(id)),[],'no declared target is stale');
});

test('on desktop an unavailable action shows its reason and reaches nothing; native and presentation actions run',()=>{
  const m=menu({kitsu:true});
  const byId=Object.fromEntries(actions(m.items).map((i)=>[i.id,i]));
  for(const id of ['ctx-nemo-plugin','ctx-new-view','ctx-kitsu-publish','ctx-nemo-script']){
    byId[id].action();
  }
  assert.deepEqual(m.calls,[],'no legacy script, plugin or viewer entry runs');
  assert.deepEqual(m.clicked,[],'no Kitsu button is pressed');
  assert.deepEqual(m.notices,['Plugins are unavailable in native Nemo.','A second viewer is unavailable in native Nemo.',
    'Kitsu publishing is unavailable in native Nemo.','Scripts are unavailable in native Nemo.']);
  byId['ctx-open'].action();byId['ctx-save'].action();byId['ctx-new-project'].action();byId['ctx-export'].action();byId['ctx-import-img'].action();byId['ctx-kitsu-open'].action();
  assert.deepEqual(m.calls,['SMProject.open','SMProject.save']);
  assert.deepEqual(m.clicked,['project-tab-add','btn-export','btn-import-img','btn-kitsu-open'],'Kitsu open is a native route now');
});

test('conditional targets: scripts follow the native script open host, media imports need an open native document',()=>{
  const withApi=menu({scriptOpen:true}),s=actions(withApi.items).find((i)=>i.id==='ctx-nemo-script');
  s.action();assert.deepEqual(withApi.calls,['SMScript.openFile'],'the native script API owns the run');
  const none=menu({documentOpen:false}),byId=Object.fromEntries(actions(none.items).map((i)=>[i.id,i]));
  byId['ctx-import-img'].action();byId['ctx-import-video'].action();byId['ctx-import-psd'].action();
  assert.deepEqual(none.clicked,['btn-import-psd']);
  assert.deepEqual(none.notices,['Open or create a native project first.','Open or create a native project first.']);
});

test('the Plugins entry is native with the plugin facade and an open native document, off otherwise (#2354 I34)',()=>{
  const ready=menu({pluginFacade:true}),p=actions(ready.items).find((i)=>i.id==='ctx-nemo-plugin');
  p.action();assert.deepEqual(ready.calls,['SMPlugin.openFile'],'the plugin host mounts; the panel reaches the document through the facade');
  assert.deepEqual(ready.notices,[]);
  assert.deepEqual(Targets.target({NemoScriptNativeApi:{},NemoScriptNativePlugin:Plugin,NemoNativeObjectProject:{desktop:()=>({blocksLegacy:()=>true,isActive:()=>true})}},'ctx-nemo-plugin'),{kind:'native'});
  // The host's own predicate: a document that blocks legacy writes but is not active yet cannot mount a plugin, so the menu refuses too.
  const inactive=menu({pluginFacade:true,documentActive:false}),i=actions(inactive.items).find((x)=>x.id==='ctx-nemo-plugin');
  i.action();assert.deepEqual(inactive.calls,[]);assert.deepEqual(inactive.notices,['Open or create a native project first.']);
  const closed=menu({pluginFacade:true,documentOpen:false}),c=actions(closed.items).find((i)=>i.id==='ctx-nemo-plugin');
  c.action();assert.deepEqual(closed.calls,[]);assert.deepEqual(closed.notices,['Open or create a native project first.']);
  const apiOnly=menu({scriptApi:true}),a=actions(apiOnly.items).find((i)=>i.id==='ctx-nemo-plugin');
  a.action();assert.deepEqual(apiOnly.calls,[],'the script API without the plugin facade is not enough');
  assert.deepEqual(apiOnly.notices,['Plugins are unavailable in native Nemo.']);
  for(const root of [{},{NemoScriptNativePlugin:Plugin},{NemoScriptNativePlugin:{},NemoScriptNativeApi:{}},{NemoScriptNativePlugin:Plugin,NemoScriptNativeApi:{},NemoNativeObjectProject:{desktop(){throw new Error('x');}}}])
    assert.equal(Targets.target(root,'ctx-nemo-plugin').kind,'unavailable');
});

test('Open Script is native only when the open host is ready: the script API, the picker module and an active native document (I33)',()=>{
  // The host's own predicate (script-native-open.js ready): a document that blocks legacy writes but is not active cannot run a script.
  for(const [opts,notice] of [[{scriptOpen:true,documentActive:false},'Open or create a native project first.'],
    [{scriptOpen:true,documentOpen:false},'Open or create a native project first.'],
    [{scriptApi:true},'Scripts are unavailable in native Nemo.']]){
    const m=menu(opts),s=actions(m.items).find((i)=>i.id==='ctx-nemo-script');
    s.action();assert.deepEqual(m.calls,[],JSON.stringify(opts));assert.deepEqual(m.notices,[notice]);
  }
  const doc={desktop:()=>({blocksLegacy:()=>true,isActive:()=>true})};
  assert.deepEqual(Targets.target({NemoScriptNativeApi:{},NemoScriptNativeOpen:ScriptOpen,NemoNativeObjectProject:doc},'ctx-nemo-script'),{kind:'native'});
  for(const root of [{},{NemoScriptNativeOpen:ScriptOpen,NemoNativeObjectProject:doc},{NemoScriptNativeOpen:{},NemoScriptNativeApi:{}},
    {NemoScriptNativeOpen:ScriptOpen,NemoScriptNativeApi:{},NemoNativeObjectProject:{desktop(){throw new Error('x');}}}])
    assert.equal(Targets.target(root,'ctx-nemo-script').kind,'unavailable');
});

test('without the target table the desktop menu refuses to open; the browser menu is unchanged',()=>{
  const missing=menu({targets:false});
  assert.equal(missing.items,null);assert.deepEqual(missing.notices,['The app menu is unavailable.']);
  const browser=menu({desktop:false,kitsu:true});
  const v=actions(browser.items).find((i)=>i.id==='ctx-new-view');v.action();
  assert.deepEqual(browser.calls,['SMSecondViewer.open'],'outside the desktop host every action runs as before');
  assert.deepEqual(browser.notices,[]);
});

test('an action missing from the table is unavailable on desktop, not run',()=>{
  const items=[{label:'x',id:'ctx-unknown',action(){throw new Error('ran');}},{sep:true},{label:'d',disabled:true}];
  const notices=[],g=Targets.guard({__TAURI__:{core:{}},showToast:(m)=>notices.push(m)},items);
  g[0].action();assert.deepEqual(notices,['This menu action is unavailable in native Nemo.']);
  assert.equal(g[1],items[1]);assert.equal(g[2],items[2]);
});
