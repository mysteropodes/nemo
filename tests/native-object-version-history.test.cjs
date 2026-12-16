'use strict';
// Version history parity for native object projects: the 30 s snapshot request, the staged pre-restore backup, the
// in-place restore through the ordinary Open admission, and the History panel route that picks it.
const test=require('node:test');
const assert=require('node:assert/strict');
const Project=require('../src/js/adapters/native-object-project.js');
const Files=require('../src/js/adapters/native-object-project-file.js');
const Workflow=require('../src/js/application/native-object-save-as-workflow.js');
const Ack=require('../src/js/application/native-object-saved-acknowledgement.js');
const History=require('../src/js/adapters/native-object-version-history.js');
const Legacy=require('../src/js/adapters/native-legacy-import.js');

const INFO={instanceId:'instance',documentId:'document-1',contentRevision:4,documentSnapshotId:'snapshot-4',
  lifecycleGeneration:1,documentDigest:'a'.repeat(64),byteCount:10};

function adapter(extra={}){
  const calls=[];let n=0;
  const ports={active:()=>true,info:()=>INFO,key:()=>'scene-json-1a2b',requestId:kind=>kind+'-'+(++n),
    invoke:async(command,args)=>{
      const r=JSON.parse(args.requestJson);calls.push([command,r]);
      if(command===History.WRITE)return {apiVersion:2,requestId:r.requestId,instanceId:r.instanceId,documentId:r.documentId,
        atRevision:r.atRevision,published:true,file:r.staged?'77.json.pending':'77.json',byteCount:10,savedAtMs:77};
      return {apiVersion:2,requestId:r.requestId,instanceId:r.instanceId,file:r.file,kept:r.keep,settled:true};
    },
    openVersion:async()=>true,backupFailed:e=>calls.push(['backup-failed',String(e&&e.message||e)]),...extra};
  return {history:History.create(ports),calls};
}

test('a tick asks the host for one snapshot of the presented revision in the base history folder',async()=>{
  const {history,calls}=adapter();
  assert.equal(await history.snapshot(),true);
  assert.deepEqual(calls,[[History.WRITE,{apiVersion:2,requestId:'history-1',instanceId:'instance',documentId:'document-1',
    atRevision:4,documentSnapshotId:'snapshot-4',historyKey:'scene-json-1a2b'}]]);
});

test('no project, an unusable key or a failing host writes nothing and never throws',async()=>{
  for(const extra of [{active:()=>false},{info:()=>null},{key:()=>'../escape'},{key:()=>null}]){
    const {history,calls}=adapter(extra);
    assert.equal(await history.snapshot(),false);assert.deepEqual(calls,[]);
  }
  const {history}=adapter({invoke:async()=>{throw new Error('disk full');}});
  assert.equal(await history.snapshot(),false);
});

test('restore stages the replaced document, opens the snapshot, then publishes the backup',async()=>{
  const order=[];
  const {history,calls}=adapter({openVersion:async path=>{order.push(['open',path]);return true;}});
  assert.equal(await history.restore('/app/history/scene-json-1a2b/50.json'),true);
  assert.equal(calls[0][1].staged,true);
  assert.deepEqual(order,[['open','/app/history/scene-json-1a2b/50.json']]);
  assert.deepEqual(calls[1],[History.SETTLE,{apiVersion:2,requestId:'history-settle-2',instanceId:'instance',
    historyKey:'scene-json-1a2b',file:'77.json.pending',keep:true}]);
});

test('a rejected or failing restore removes the staged backup, leaving the history unchanged',async()=>{
  for(const openVersion of [async()=>false,async()=>null,async()=>{throw new Error('refused');}]){
    const {history,calls}=adapter({openVersion});
    const result=await history.restore('/h/1.json').catch(e=>e);
    assert.notEqual(result,true);
    assert.equal(calls[1][0],History.SETTLE);assert.equal(calls[1][1].keep,false);
  }
  // A backup the host could not write does not block the restore (base best-effort policy).
  const {history,calls}=adapter({invoke:async()=>{throw new Error('disk full');}});
  assert.equal(await history.restore('/h/1.json'),true);
  assert.deepEqual(calls,[['backup-failed','disk full']]);
});

test('the History panel restores a native snapshot in place and still converts a baseline one',async()=>{
  const files={'/h/native.json':'{"format":"nemo.native-project-document","formatVersion":1}','/h/base.json':'{"layers":[]}'};
  const seen=[],restored=[];
  const root={__TAURI__:{core:{invoke:async()=>assert.fail('no host call expected')},path:{appDataDir:async()=>'/app'},
    fs:{readTextFile:async p=>files[p],mkdir:async()=>{},writeTextFile:async(p)=>seen.push(['convert-write',p])}},
    NemoNativeObjectVersionHistory:{desktop:(r,object)=>{assert.equal(object,OBJECT);return {restore:async p=>{seen.push(['version',p]);return true;}};}}};
  const OBJECT={isActive:()=>true};
  const legacy=Legacy.bind(root,{object:OBJECT,open:async p=>{seen.push(['open',p]);return true;},name:()=>'Scene',
    notice:()=>{},restored:()=>restored.push(1)});
  assert.equal(await legacy.restore('/h/native.json'),true);
  assert.deepEqual(seen,[['version','/h/native.json']]);
  assert.equal(await legacy.restore('/h/base.json'),true);
  assert.deepEqual(seen.slice(1),[['convert-write','/app/legacy-import/Scene (restored).json'],['open','/app/legacy-import/Scene (restored).json']]);
  assert.equal(restored.length,2);
});

// Real session and file UI against a fake native host: openVersion is the ordinary Open admission of the snapshot file.
function host(){
  let number=0,meta=null;const calls=[];
  const invoke=async(command,args)=>{
    const r=args?JSON.parse(args.requestJson):null;calls.push({command,r});
    if(command==='nemo_native_object_client_status')return {apiVersion:2,instanceId:'instance',available:!!meta,...meta};
    if(command==='nemo_native_object_bootstrap'){
      number++;const cfg=r.newProject||{canvasW:320,canvasH:180,fps:24};
      meta={apiVersion:2,instanceId:'instance',documentId:'document-'+number,contentRevision:0,documentSnapshotId:'snapshot-'+number,
        lifecycleGeneration:number,documentDigest:String(number).repeat(64),byteCount:1000,...cfg,totalFrames:Math.round(cfg.fps*5),
        layers:[{layerUid:'layer-1',name:'Layer 1',visible:true}],reference:null,undoDepth:0,redoDepth:0};
      return {apiVersion:2,requestId:r.requestId,instanceId:'instance',documentId:meta.documentId,contentRevision:0,resourceCount:0,viewportAvailable:false};
    }
    if(command==='nemo_native_object_reference')return {...meta,requestId:r.requestId};
    if(command==='nemo_native_object_preview')return {status:'presented',workId:'work-'+calls.length,viewGeneration:number};
    throw Error('Unexpected native route: '+command);
  };
  return {invoke,calls};
}

test('openVersion opens the snapshot through Open, keeps the project file, skips the second confirm and stays dirty',async()=>{
  const h=host(),events=[];
  const s=Project.create({invoke:h.invoke,
    mapping:info=>({cssBounds:{width:640,height:360},physicalExtent:{width:640,height:360},compositionExtent:{width:info.canvasW,height:info.canvasH}})});
  const ui=Files.create(s,{readUI:()=>({handle:'tab',generation:1}),confirmReplace:async()=>{events.push('confirm');return true;},
    occlude:()=>{},reveal:()=>{},restore:()=>{},opened:p=>{events.push(['opened',p]);return true;},
    created:n=>{events.push(['created',n]);return true;},versionOpened:()=>{events.push('version');return true;},
    commit:()=>true,repaint:()=>{},pick:async()=>null,notice:()=>{},failed:()=>events.push('failed'),refused:()=>events.push('refused')},Workflow,Ack);
  assert.equal(await ui.newProject({w:320,h:180,fps:24,name:'Scene'}),true);
  events.length=0;
  assert.equal(await ui.openVersion('/app/history/scene/50.json'),true);
  const opens=h.calls.filter(c=>c.command==='nemo_native_object_bootstrap').map(c=>c.r);
  assert.equal(opens.at(-1).sourcePath,'/app/history/scene/50.json');assert.equal(opens.at(-1).projectOnly,true);
  assert.deepEqual(events,['version'],'no replace prompt (History already asked), no Open commit to the snapshot path');
  assert.equal(ui.isDirty(),true,'the restored version is unsaved, as in the base app');
});
