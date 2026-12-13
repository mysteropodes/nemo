'use strict';
// Installed trial at 60c8de00 (step 23): on a native project, File > Save As, File > Save and the in-app "Save as…" opened no
// save panel and toasted "Save cancelled or unavailable. Choose a new file path.". The steps before it had fenced the native
// session (a script edit the UI could not project): Save As then refused before the picker, correctly, but with a sentence that
// read like a cancelled dialog. These tests run the real file adapter, Save As workflow, saved acknowledgement, native session
// and desktop ports against a fake Tauri core/dialog and a fake native owner.
const test=require('node:test'),assert=require('node:assert/strict');
const Desktop=require('../src/js/adapters/native-object-project-desktop.js');
const Files=require('../src/js/adapters/native-object-project-file.js');
const Project=require('../src/js/adapters/native-object-project.js');
const Workflow=require('../src/js/application/native-object-save-as-workflow.js');
const Ack=require('../src/js/application/native-object-saved-acknowledgement.js');
const Save=require('../src/js/adapters/project-native-save.js');
const Tables=require('../src/js/adapters/i18n-native-select.js');
const turn=()=>new Promise(setImmediate);
const STOPPED='This project cannot be saved: its native session stopped after an error. Close the project and reopen its last saved file.';

function fixture({lang='en',pick='/trial/Project.json',workflow=Workflow}={}){
  let installed=false,revision=0,failUI=false,synchronize=null,binding=null;
  const commands=[],requests=[],notices=[],dialogs=[],meta={tabId:'tab-1',path:null,name:'Untitled'};
  const info=()=>({apiVersion:2,instanceId:'instance',documentId:'document',lifecycleGeneration:1,contentRevision:revision,
    documentSnapshotId:'snapshot-'+revision,canvasW:320,canvasH:180,fps:24,totalFrames:12,
    documentDigest:(revision?'b':'a').repeat(64),byteCount:100,reference:null,undoDepth:revision,redoDepth:0,
    layers:[{layerUid:'drawing',visible:true}]});
  const root={state:{},document:{getElementById:()=>({classList:{contains:()=>false}})},requestAnimationFrame:fn=>setImmediate(fn),
    updateUI:()=>{if(failUI)throw Error('row projection refused');},
    NemoNativeObjectProjectFile:Files,NemoNativeObjectProjectDesktop:Desktop,
    NemoNativeObjectSaveAsWorkflow:workflow,NemoNativeObjectSavedAcknowledgement:Ack,
    SM:{t:key=>lang==='en'?key:(Tables[lang][key]||key)},
    SMProjectDocument:{baseName:path=>path.split('/').pop().replace(/\.json$/,'')},showToast:text=>notices.push(text),
    NemoNativeViewportUnderlay:{desktop:()=>({frame:()=>0,mapping:()=>({cssBounds:{x:0,y:0,width:320,height:180},
      physicalExtent:{width:320,height:180},compositionExtent:{width:320,height:180},reportedDpr:1}),
      projectionReady:value=>Files.projectionReadyForUI(root,value)})}};
  root.__TAURI__={core:{invoke:async(command,args)=>{
    const request=args&&JSON.parse(args.requestJson);commands.push(command);requests.push({command,request});
    if(command==='nemo_native_object_client_status')return {...info(),available:installed};
    if(command==='nemo_native_object_bootstrap'){installed=true;return {...info(),requestId:request.requestId,resourceCount:0,viewportAvailable:false};}
    if(command==='nemo_native_object_reference')return {...info(),requestId:request.requestId};
    if(command==='nemo_native_object_preview')return {status:'presented',workId:'work-'+commands.length,viewGeneration:1};
    if(command==='nemo_native_object_save_as')return {apiVersion:2,requestId:request.requestId,instanceId:request.instanceId,
      documentId:request.documentId,atRevision:request.atRevision,documentSnapshotId:request.documentSnapshotId,byteCount:100,published:true,cleanupPending:false};
    throw Error('Unexpected native command '+command);
  }},dialog:{save:async options=>{dialogs.push(options);return typeof pick==='function'?pick(options):pick;}},
  fs:{writeTextFile:()=>assert.fail('legacy file write'),rename:()=>assert.fail('legacy rename'),remove:()=>assert.fail('legacy remove')}};
  // The revision subscription is the native owner's: an edit made outside the UI (a script) arrives as an event.
  const session=Project.create(Object.assign(Desktop.createPorts(root),{
    subscribeRevisions:async sync=>{synchronize=sync;return binding={instanceId:'instance',documentId:'document',lifecycleGeneration:1,
      contentRevision:revision,subscriptionId:'subscription-1'};},
    unsubscribeRevisions:async()=>{},subscriptionActive:()=>true}));
  root.NemoNativeObjectProject={desktop:()=>session};
  const legacy=()=>assert.fail('legacy writer');
  const ui=Save.bindProjectUI(root,{read:()=>({...meta,canvasW:320,canvasH:180,fps:24}),serialize:legacy,prepare:legacy,
    commit:(path,name)=>{meta.path=path;meta.name=name;},touchRecent:()=>{},renderRecents:()=>{},markSaved:legacy,remember:legacy,
    invalidate:legacy,isDirty:legacy,notice:text=>notices.push(text),show:()=>{},hide:()=>{},opened:()=>{},repaint:()=>{},recoveryDiscard:()=>{}});
  return {root,session,ui,commands,requests,notices,dialogs,meta,
    saves:()=>requests.filter(r=>r.command==='nemo_native_object_save_as').map(r=>r.request),
    async scriptEdit({projectable}){failUI=!projectable;revision++;
      const done=synchronize({instanceId:'instance',documentId:'document',lifecycleGeneration:1,requestId:'script-1',
        fromRevision:revision-1,toRevision:revision},binding);
      await done.then(()=>true,()=>false);await turn();}};
}
async function fresh(options){
  const f=fixture(options);
  assert.equal(await f.ui.nativeObject.newProject({w:320,h:180,fps:24,totalFrames:12}),true);
  assert.equal(f.session.isActive(),true);f.notices.length=0;
  return f;
}

test('fresh native project: Save As opens the system save panel, writes through the native owner and applies saved status',async()=>{
  const f=await fresh();
  assert.equal(f.ui.isDirty(),true);
  const result=await f.ui.saveAs();
  assert.equal(result.acknowledged,true);
  assert.equal(f.dialogs.length,1);
  assert.equal(f.dialogs[0].title,'Save Project As');
  assert.deepEqual(f.dialogs[0].filters,[{name:'Nemo Project',extensions:['json']}]);
  assert.equal(f.saves().length,1);
  assert.equal(f.saves()[0].destinationPath,'/trial/Project.json');
  assert.equal('replace' in f.saves()[0],false);
  assert.deepEqual(f.notices,['Saved: Project']);
  assert.equal(f.meta.path,'/trial/Project.json');
  assert.equal(f.ui.isDirty(),false);
});

test('Save on an untitled native project behaves like Save As; Save on a titled one replaces in place and says Saved',async()=>{
  const f=await fresh();
  assert.equal((await f.ui.save()).acknowledged,true);
  assert.equal(f.dialogs.length,1);assert.equal(f.saves().length,1);assert.equal('replace' in f.saves()[0],false);
  assert.deepEqual(f.notices,['Saved: Project']);
  f.notices.length=0;
  assert.equal((await f.ui.save()).acknowledged,true);
  assert.equal(f.dialogs.length,1,'no panel for an in-place Save');
  assert.equal(f.saves().length,2);assert.equal(f.saves()[1].replace,true);assert.equal(f.saves()[1].destinationPath,'/trial/Project.json');
  assert.deepEqual(f.notices,['Saved']);
});

test('closing the save panel is silent, writes nothing and keeps the project unsaved (as in the base app)',async()=>{
  const f=await fresh({pick:null});
  const result=await f.ui.saveAs();
  assert.equal(result.acknowledged,false);assert.equal(result.reason,'picker-cancelled');
  assert.equal(f.dialogs.length,1);assert.equal(f.saves().length,0);
  assert.deepEqual(f.notices,[]);
  assert.equal(f.meta.path,null);assert.equal(f.ui.isDirty(),true);
});

test('Save As still works after a script edit the UI projected (the trial document state is not required)',async()=>{
  const f=await fresh();
  await f.scriptEdit({projectable:true});
  assert.equal(f.session.isActive(),true);
  assert.equal((await f.ui.saveAs()).acknowledged,true);
  assert.equal(f.saves()[0].atRevision,1);
  assert.deepEqual(f.notices,['Saved: Project']);
});

test('trial step 23: after a script edit fenced the session, Save, Save As and the in-app button refuse before the panel, readably',async()=>{
  const f=await fresh();
  await f.scriptEdit({projectable:false});
  assert.equal(f.session.isActive(),false,'the failed synchronization fenced the native session');
  assert.equal(f.ui.nativeObject.isActive(),true,'the project still blocks the legacy writer');
  f.notices.length=0;
  for(const entry of ['saveAs','save','saveAs']){
    const result=await f.ui[entry]();
    assert.equal(result.acknowledged,false);
    assert.equal(result.reason,'current-presented-object-session-unavailable');
  }
  assert.equal(f.dialogs.length,0,'no destination is asked for a session that cannot save');
  assert.equal(f.saves().length,0);
  assert.equal(f.notices.filter(text=>text===STOPPED).length,3);
  assert.equal(f.notices.includes('Save cancelled or unavailable. Choose a new file path.'),false);
  assert.equal(f.ui.isDirty(),true);
});

test('the stopped-session refusal and the in-place Saved notice are translated',async()=>{
  for(const lang of ['fr','ja','es']){
    const f=await fresh({lang});
    assert.equal((await f.ui.save()).acknowledged,true);
    assert.equal((await f.ui.save()).acknowledged,true);
    assert.equal(f.notices[0],Tables[lang]['Saved: {name}'].replace('{name}','Project'));
    assert.equal(f.notices[1],Tables[lang].Saved);
    f.notices.length=0;
    await f.scriptEdit({projectable:false});f.notices.length=0;
    await f.ui.saveAs();
    assert.equal(f.notices.length,1);
    assert.ok(Tables[lang][STOPPED]);
    assert.equal(f.notices[0],Tables[lang][STOPPED]);
  }
  assert.match(Tables.fr[STOPPED],/Fermez/);
});

test('a document changed during the save and a session still updating each get their own sentence',async()=>{
  const outcomes=[
    [{status:'stale-before-dispatch',eligibleCurrentSave:false,reason:'pin-changed-during-picker'},'Save cancelled: the project changed during the save. Try again.'],
    [{status:'cancelled',eligibleCurrentSave:false,reason:'cancelled-before-picker'},'Save cancelled: the project changed during the save. Try again.'],
    [{status:'unavailable',eligibleCurrentSave:false,reason:'current-presented-object-session-unavailable'},'Save unavailable: the project is still updating. Try again in a moment.'],
    [{status:'refused',eligibleCurrentSave:false,reason:'native-pin-refused'},'Save cancelled or unavailable. Choose a new file path.'],
  ];
  for(const [written,sentence] of outcomes){
    const f=await fresh({workflow:{run:async()=>Object.freeze(written)}});
    const result=await f.ui.saveAs();
    assert.equal(result.acknowledged,false);
    assert.deepEqual(f.notices,[sentence]);
    assert.equal(f.saves().length,0);assert.equal(f.ui.isDirty(),true);
  }
});
