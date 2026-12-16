/* Version history for native object projects, matching the base app (project.js pushVersionSnapshot / restoreVersion):
   every 30 s autosave tick the Rust host writes the native Save As bytes to <appData>/history/<projectKey>/<unixms>.json and
   keeps the newest 120, so the History panel lists them unchanged. Restoring a native snapshot replaces the open document
   through the ordinary Open admission and keeps the project's file; the replaced document is written first as a staged
   snapshot that is published only once the restore succeeded (a rejected restore leaves the history unchanged). */
(function(root,factory){
  var api=factory();
  if(typeof module==='object'&&module.exports)module.exports=api;
  else root.NemoNativeObjectVersionHistory=api;
}(typeof globalThis==='object'?globalThis:this,function(){
  'use strict';
  var WRITE='nemo_native_object_history_write',SETTLE='nemo_native_object_history_settle';
  var KEY=/^[a-z0-9-]{1,255}$/,ID=/^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/;
  function pinOf(info){
    if(!info||typeof info!=='object'||!ID.test(info.instanceId)||!ID.test(info.documentId)||
      !ID.test(info.documentSnapshotId)||!Number.isSafeInteger(info.contentRevision)||info.contentRevision<0)return null;
    return {instanceId:info.instanceId,documentId:info.documentId,documentSnapshotId:info.documentSnapshotId,
      contentRevision:info.contentRevision};
  }
  // ports: active(), info(), key(), requestId(kind), invoke(command,args), openVersion(path), backupFailed(error)
  function create(ports){
    async function write(staged){
      if(ports.active()!==true)return null;
      var pin=pinOf(ports.info()),key=ports.key();
      if(!pin||typeof key!=='string'||!KEY.test(key))return null;
      var request={apiVersion:2,requestId:ports.requestId(staged?'history-backup':'history'),instanceId:pin.instanceId,
        documentId:pin.documentId,atRevision:pin.contentRevision,documentSnapshotId:pin.documentSnapshotId,historyKey:key};
      if(staged)request.staged=true;
      var receipt=await ports.invoke(WRITE,{requestJson:JSON.stringify(request)});
      if(!receipt||receipt.requestId!==request.requestId||receipt.published!==true||typeof receipt.file!=='string')return null;
      return {instanceId:pin.instanceId,historyKey:key,file:receipt.file};
    }
    function settle(staged,keep){
      return ports.invoke(SETTLE,{requestJson:JSON.stringify({apiVersion:2,requestId:ports.requestId('history-settle'),
        instanceId:staged.instanceId,historyKey:staged.historyKey,file:staged.file,keep:keep})});
    }
    // The 30 s tick. Best effort, as in the base app: a failure is silent and the next tick tries again.
    async function snapshot(){
      try{return !!(await write(false));}catch(_){return false;}
    }
    async function restore(path){
      var staged=null,restored=false;
      try{staged=await write(true);}catch(error){ports.backupFailed(error);}
      try{restored=await ports.openVersion(path)===true;}
      finally{
        if(staged)try{await settle(staged,restored);}catch(error){ports.backupFailed(error);}
      }
      return restored;
    }
    return Object.freeze({snapshot:snapshot,restore:restore});
  }
  // Binds to the desktop native object session. object: the file UI (openVersion); omitted by the autosave tick.
  function desktop(root,object){
    var Project=root.NemoNativeObjectProject,session=Project&&Project.desktop&&Project.desktop(root);
    if(!session||!root.__TAURI__||!root.__TAURI__.core)return null;
    return create({
      active:function(){return session.isActive();},info:function(){return session.info();},
      key:function(){return root.SMProject&&root.SMProject.getProjectKey?root.SMProject.getProjectKey():null;},
      requestId:function(kind){return session.requestId(kind);},
      invoke:function(command,args){return root.__TAURI__.core.invoke(command,args);},
      openVersion:function(path){
        if(!object||typeof object.openVersion!=='function')throw new Error('Native version Restore is unavailable');
        return object.openVersion(path);
      },
      backupFailed:function(error){try{console.warn('[history] pre-restore snapshot failed',error);}catch(_){}}
    });
  }
  return Object.freeze({create:create,desktop:desktop,pinOf:pinOf,WRITE:WRITE,SETTLE:SETTLE});
}));
