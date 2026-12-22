'use strict';
// #2362: Select and the Labs knife read every painted record of the presented layer through the hit-test listing
// (bounds and role, never refused for being outside the editable scope) and page geometry only for the records kept.
const test=require('node:test'),assert=require('node:assert/strict');
const Reads=require('../src/js/adapters/native-object-project-reads.js');
function fixture(mode,wait=()=>{}){
  const pin={instanceId:'i',documentId:'d',lifecycleGeneration:1,contentRevision:0,documentSnapshotId:'native-object:d:0'};
  const presentation={...pin,owner:'native',status:'presented',contextId:'scene-root',frame:0,workId:'work-1',viewGeneration:1};
  const state={active:true,opening:false,pending:0,synchronizing:false,projectionReady:true,ticket:1,info:pin,presented:{...pin,available:true,presentation}};
  const target=s=>({contextId:'scene-root',layerUid:'L',strokeId:s,frameScope:{kind:'authored',frame:0}});
  const segment=i=>({point:[i,10],handleIn:[0,0],handleOut:[0,0]}),outline=Array.from({length:20},(_,i)=>segment(i));
  const items=[{stableTarget:target('ink'),closed:false,count:2,matrix:[1,0,0,1,0,0],bounds:[0,10,1,10],role:'plain',filled:false},
    {stableTarget:target('ribbon'),closed:true,count:20,matrix:[1,0,0,1,0,0],bounds:[0,10,19,10],role:'ribbon',filled:false}];
  const sent=[];let serial=0;
  const reads=Reads.create({state:()=>state,settled:async()=>{},requestId:()=>`q-${++serial}`,dispatch:async q=>{
    sent.push(q);await wait(q);const p=q.payload;let result;const rev=state.info.contentRevision;
    if(p.view){const {limit,...view}=p.view;
      if(mode==='bytes'||mode==='bytes-pose'){const end=Math.min(view.cursor+1,items.length);
        result={...view,atRevision:rev,documentSnapshotId:state.info.documentSnapshotId,total:items.length,nextCursor:end===items.length?null:end,preview:false,items:items.slice(view.cursor,end).map(i=>({...i}))};}
      else result={...view,atRevision:rev,documentSnapshotId:state.info.documentSnapshotId,total:2,nextCursor:null,preview:false,items:items.map(i=>({...i}))};
      if(mode==='unmarked')delete result.hitTest;
      if(mode==='offsets')result.items[0].vertexOffsets=[[5,-2],[0,0]];
      if(mode==='pose'||mode==='bytes-pose')result.layerMatrix=[1,0,0,1,7,-3];
    }else{
      const page=p.subselect,ribbon=p.stableTarget.strokeId==='ribbon',source=page.center?outline.slice(0,18).map(s=>mode==='motion-centres'&&page.atFrame!==undefined?{...s,point:[s.point[0]+5,s.point[1]-3]}:s):ribbon?outline:outline.slice(0,2),total=mode==='count'&&ribbon?19:source.length;
      const end=Math.min(page.cursor+page.limit,total);
      result={atRevision:rev,documentSnapshotId:state.info.documentSnapshotId,subselect:{stableTarget:p.stableTarget,closed:ribbon&&!page.center,total,cursor:page.cursor,nextCursor:end===total?null:end,preview:false,segments:source.slice(page.cursor,end).map((s,i)=>mode==='offsets'&&!ribbon&&page.cursor+i===0?{...s,point:[5,8]}:s),hitTest:true}};
      if(page.atFrame!==undefined)result.subselect.atFrame=page.atFrame;
      if(page.center)Object.assign(result.subselect,{center:true,widths:source.slice(page.cursor,end).map((_,i)=>page.cursor+i+0.5)});
    }
    return {apiVersion:2,requestId:q.requestId,instanceId:'i',documentId:'d',contentRevision:rev,ok:true,result};
  }});
  return {read:(wanted,centres)=>reads.readPresentedStrokes({contextId:'scene-root',layerUid:'L',frame:0},state.info,wanted,centres),sent,outline,pin,presentation,state};
}
test('the hit-test listing names every record and pages geometry only for the records kept',async()=>{
  const f=fixture(),r=await f.read(item=>item.role==='plain');
  assert.deepEqual(r.items.map(i=>[i.stableTarget.strokeId,i.role,Array.isArray(i.segments)]),[['ink','plain',true],['ribbon','ribbon',false]]);
  assert.deepEqual(f.sent.map(q=>q.payload.view?['view',q.payload.view.hitTest]:['geometry',q.payload.stableTarget.strokeId,q.payload.subselect.hitTest]),
    [['view',true],['geometry','ink',true]]);
  const all=await fixture().read();
  assert.deepEqual(all.items[1].segments,f.outline,'without a filter every painted outline is paged (16 + 4)');
});
test('two readers of one presentation share one listing, and a third finds it held',async()=>{
  const f=fixture(),[a,b]=await Promise.all([f.read(()=>false),f.read(()=>false)]);
  assert.deepEqual(a.items,b.items);await f.read(()=>false);
  assert.equal(f.sent.filter(q=>q.payload.view).length,1);
});
test('a listing the engine shortened to its byte cap is followed by nextCursor until every record is read (#2372 SEL-PAGE)',async()=>{
  const f=fixture('bytes'),r=await f.read(item=>item.role==='plain');
  assert.deepEqual(r.items.map(i=>[i.stableTarget.strokeId,i.role]),[['ink','plain'],['ribbon','ribbon']]);
  assert.deepEqual(f.sent.filter(q=>q.payload.view).map(q=>q.payload.view.cursor),[0,1],'the second page starts where the shortened first one ended');
});
test('an unmarked listing or geometry that disagrees with it is refused',async()=>{
  await assert.rejects(fixture('unmarked').read(),undefined,'unmarked');
  await assert.rejects(fixture('count').read(),undefined,'count');
});
test('with centres a kept ribbon also carries its centreline and widths, paged like its outline',async()=>{
  const f=fixture(),r=await f.read(undefined,true);
  assert.equal(r.items[0].center,undefined,'a plain stroke has none');
  const c=r.items[1].center;
  assert.deepEqual([c.length,c[0].width,c[17].width,c[17].point],[18,0.5,17.5,[17,10]]);
  assert.deepEqual(f.sent.filter(q=>q.payload.subselect&&q.payload.subselect.center).map(q=>q.payload.subselect.cursor),[0,16]);
  assert.equal((await fixture().read()).items[1].center,undefined,'only when asked');
});

test('a repeated read of an unchanged layer (a hover) lists and pages nothing again; a new revision reads afresh',async()=>{
  const f=fixture(),wanted=item=>item.role==='plain';
  const first=await f.read(wanted),after=f.sent.length;
  assert.ok(after>0);
  const second=await f.read(wanted);
  assert.equal(f.sent.length,after,'the second read dispatches nothing');
  assert.deepEqual(second.items.map(i=>[i.stableTarget.strokeId,Array.isArray(i.segments)]),first.items.map(i=>[i.stableTarget.strokeId,Array.isArray(i.segments)]));
  await f.read(item=>item.role==='ribbon');
  const geometry=f.sent.filter(q=>q.payload.stableTarget).length;
  await f.read(item=>item.role==='ribbon');
  assert.equal(f.sent.filter(q=>q.payload.stableTarget).length,geometry,'a record paged once stays paged');
  assert.equal(f.sent.filter(q=>q.payload.view).length,1,'the listing was read exactly once');
  // A commit moves the pinned revision: the key changes and the layer is listed again.
  const next={...f.pin,contentRevision:1,documentSnapshotId:'native-object:d:1'};
  f.state.info=next;f.state.presented={...next,available:true,presentation:{...f.presentation,...next}};
  const views=f.sent.filter(q=>q.payload.view).length;
  await f.read(wanted);
  assert.equal(f.sent.filter(q=>q.payload.view).length,views+1,'the new revision lists the layer again');
});

test('the layer\'s pose rides the hit-test listing to the reader, whichever page names it, and a listing without one reads null (R-lane-a-fixes)',async()=>{
  assert.deepEqual((await fixture('pose').read(()=>false)).layerMatrix,[1,0,0,1,7,-3]);
  const paged=fixture('bytes-pose'),read=await paged.read(()=>false);
  assert.equal(paged.sent.filter(q=>q.payload.view).length,2,'two pages');
  assert.deepEqual(read.layerMatrix,[1,0,0,1,7,-3]);
  assert.equal((await fixture().read(()=>false)).layerMatrix,null);
  const f=fixture('pose');await f.read(()=>false);const again=await f.read(()=>false);
  assert.deepEqual(again.layerMatrix,[1,0,0,1,7,-3],'a cached listing keeps its pose');
  assert.equal(f.sent.filter(q=>q.payload.view).length,1);
});
test('a repaint of the same revision lists the layer again but keeps the outlines already read',async()=>{
  const f=fixture();await f.read();
  const count=()=>[f.sent.filter(q=>q.payload.view).length,f.sent.filter(q=>q.payload.stableTarget).length],[views,pages]=count();
  f.state.presented={...f.pin,available:true,presentation:{...f.presentation,workId:'work-2',viewGeneration:2}};
  assert.deepEqual((await f.read()).items[1].segments,f.outline);
  assert.deepEqual(count(),[views+1,pages],'the outline of a record does not depend on the view');
});
test('the outlines of a selection are read together, not one round trip after another',async()=>{
  let open=0,most=0;
  const f=fixture(undefined,async q=>{if(!q.payload.stableTarget)return;most=Math.max(most,++open);await new Promise(done=>setImmediate(done));open--;});
  const r=await f.read();
  assert.equal(most,2,'both outlines were on their way at once');
  assert.deepEqual(r.items.map(i=>i.segments.length),[2,20]);
});
test('evaluated vertex contours retain point-only offsets once per read and ignore legacy offset metadata',async()=>{
  const f=fixture('offsets');
  for(const again of [false,true]){
    const r=await f.read(item=>item.role==='plain');
    assert.deepEqual(r.items[0].segments,[{point:[5,8],handleIn:[0,0],handleOut:[0,0]},{point:[1,10],handleIn:[0,0],handleOut:[0,0]}],again?'a cached geometry page is not offset twice':'first read');
  }
  assert.equal(f.outline[0].point[0],0,'the stored geometry is never mutated');
});

test('Motion centerline pages are frame-correlated and never reuse cached stored sculpt centers',async()=>{
 const f=fixture('motion-centres');
 const stored=await f.read(undefined,true);assert.deepEqual(stored.items[1].center[0].point,[0,10]);
 const motion=await f.read(undefined,'motion');assert.deepEqual(motion.items[1].center[0].point,[5,7]);
 assert.equal(motion.items[1].center[0].width,stored.items[1].center[0].width);
 const centers=f.sent.filter(q=>q.payload.subselect&&q.payload.subselect.center).map(q=>q.payload.subselect);
 assert.deepEqual(centers.map(p=>[p.cursor,p.atFrame]),[[0,undefined],[16,undefined],[0,0],[16,0]]);
 const n=f.sent.length;await f.read(undefined,'motion');assert.equal(f.sent.length,n,'evaluated centers cache only in their own frame');
});
// Layers of plain items (`totals` by layer, or one layer `L`), served up to 512 at a time as native does; `at(revision)` presents another revision.
function crowded(totals){
  const sizes=typeof totals==='number'?{L:totals}:totals;
  const target=(layer,n)=>({contextId:'scene-root',layerUid:layer,strokeId:'s'+n,frameScope:{kind:'authored',frame:0}}),state={active:true,opening:false,pending:0,synchronizing:false,projectionReady:true,ticket:1};
  const item=(layer,n)=>({stableTarget:target(layer,n),closed:true,count:4,matrix:[1,0,0,1,0,0],bounds:[n,0,n+1,1],role:'plain',filled:true});
  const outlined=(layer,n)=>({stableTarget:target(layer,n),closed:true,outline:[0,1,2,3].map(k=>[n+k,k+100*state.info.contentRevision,1,2,3,4])}); // an edit moves every stroke
  const f={state,pages:0,cursors:[]};let serial=0;
  f.at=revision=>{
    const pin={instanceId:'i',documentId:'d',lifecycleGeneration:1,contentRevision:revision,documentSnapshotId:`native-object:d:${revision}`};
    state.info=pin;state.presented={...pin,available:true,presentation:{...pin,owner:'native',status:'presented',contextId:'scene-root',frame:0,workId:'work-1',viewGeneration:1}};
  };
  const reads=Reads.create({state:()=>state,settled:async()=>{},requestId:()=>`q-${++serial}`,dispatch:async q=>{
    f.pages++;const pin=state.info,p=q.payload;
    if(p.subselect)return {apiVersion:2,requestId:q.requestId,instanceId:'i',documentId:'d',contentRevision:pin.contentRevision,ok:true,result:{atRevision:pin.contentRevision,documentSnapshotId:pin.documentSnapshotId,
      subselect:{stableTarget:p.stableTarget,closed:true,total:4,cursor:0,nextCursor:null,preview:true,segments:[0,1,2,3].map(k=>({point:[k,k],handleIn:[1,2],handleOut:[3,4]}))}}};
    const {limit,...view}=p.view,total=sizes[view.layerUid],end=Math.min(view.cursor+limit,total),editable=({bounds,role,filled,...rest})=>rest;f.cursors.push(view.cursor);
    const listed=n=>view.outlines?{...outlined(view.layerUid,n),...(view.hitTest?{}:{pointTypes:['corner','corner','corner','corner']})}:view.hitTest?item(view.layerUid,n):editable(item(view.layerUid,n));
    return {apiVersion:2,requestId:q.requestId,instanceId:'i',documentId:'d',contentRevision:pin.contentRevision,ok:true,result:{...view,atRevision:pin.contentRevision,documentSnapshotId:pin.documentSnapshotId,total,
      nextCursor:end===total?null:end,preview:!!view.preview,items:Array.from({length:end-view.cursor},(_,i)=>listed(view.cursor+i))}};
  }});
  f.read=(layer='L',wanted=()=>false)=>reads.readPresentedStrokes({contextId:'scene-root',layerUid:layer,frame:0},state.info,wanted);
  const selector={contextId:'scene-root',layerUid:'L',frame:0};
  f.editable=()=>reads.readSubselect(selector,state.info);
  f.preview=stroke=>reads.previewSubselect(selector,stroke,{kind:'move',indices:[0],delta:[1,1]},state.info);
  f.at(0);return f;
}
test('a layer of 5,000 items is read whole, page after page',async()=>{
  const f=crowded(5000),r=await f.read();
  assert.equal(r.items.length,5000);
  assert.ok(r.items.every((i,n)=>i.stableTarget.strokeId==='s'+n));
  assert.equal(f.pages,10);
});
test('the outlines of a large selection come in bulk pages, only for the strokes wanted and not yet read',async()=>{
  const f=crowded(2000),number=i=>Number(i.stableTarget.strokeId.slice(1)),r=await f.read('L',i=>number(i)>=1000);
  assert.equal(f.pages,4+2,'four pages of the listing, two of outlines');
  assert.deepEqual(r.items[1500].segments[1],{point:[1501,1],handleIn:[1,2],handleOut:[3,4]});
  assert.equal(r.items[0].segments,undefined);
  await f.read('L',i=>number(i)>=900);
  assert.equal(f.pages,7,'only the hundred more');
});
test('every stroke of a selection gets its outline, and a new revision reads all of them again',async()=>{
  const f=crowded(40),tops=r=>r.items.map(i=>i.segments&&i.segments[0].point[1]);
  assert.deepEqual(tops(await f.read('L',()=>true)),Array(40).fill(0));
  f.at(1);assert.deepEqual(tops(await f.read('L',()=>true)),Array(40).fill(100));
  const few=fixture();await few.read();few.outline[3]={point:[3,77],handleIn:[0,0],handleOut:[0,0]}; // one by one, for a few
  const next={...few.pin,contentRevision:1,documentSnapshotId:'native-object:d:1'};
  few.state.info=next;few.state.presented={...next,available:true,presentation:{...few.presentation,...next}};
  assert.deepEqual((await few.read()).items[1].segments[3].point,[3,77]);
});
test('an edit between two bulk pages ends the read as stale, with nothing half read',async()=>{
  const f=crowded(2000);let asked=0;
  await assert.rejects(f.read('L',()=>{if(!asked++)Promise.resolve().then(()=>f.at(1));return true;}),{code:'stale_revision'});
  assert.equal((await f.read('L',()=>true)).items.filter(i=>i.segments.length===4).length,2000,'and the next read is whole');
});
test('an outline that names another item, and a listing whose total changes between two pages, are refused',async()=>{
  const S=require('../src/js/adapters/native-subselect-contract.js'),target=n=>({contextId:'scene-root',layerUid:'L',strokeId:'s'+n,frameScope:{kind:'authored',frame:0}});
  const items=Array.from({length:600},(_,n)=>({stableTarget:target(n)})),sent=n=>({stableTarget:target(n),closed:false,outline:[[n,0,0,0,0,0]]});
  const page=(name,total)=>async(cursor,limit)=>({cursor,total:total(cursor),items:Array.from({length:Math.min(limit,600-cursor)},(_,i)=>sent(name(cursor+i))),nextCursor:cursor+limit<600?cursor+limit:null});
  const read=async(name,total)=>{const taken=[];try{await S.readOutlines(page(name,total),items,items,(item,g)=>taken.push([item.stableTarget.strokeId,g.segments[0].point[0]]));return taken;}catch(e){assert.ok(taken.every(([id,x])=>id==='s'+x));return e.code;}};
  assert.equal((await read(n=>n,()=>600)).length,600);
  assert.equal(await read(n=>n===3?4:n===4?3:n,()=>600),'uncorrelated','two items changed places');
  assert.equal(await read(n=>n,cursor=>cursor?601:600),'uncorrelated','one item more on the second page');
  await assert.rejects(S.readItems(page(n=>n,cursor=>cursor?601:600)),{code:'uncorrelated'});
});
test('a vertex preview asks for the page of its stroke, not for every page before it',async()=>{
  const f=crowded(2000),strokes=(await f.editable()).items;
  assert.equal(strokes.length,2000);
  const before=f.pages,asked=f.cursors.length,moved=await f.preview(strokes[1990].stableTarget);
  assert.equal(moved.segments.length,4);
  assert.deepEqual([f.pages-before,f.cursors.slice(asked)],[2,[1990]],'its points, then its place');
  f.at(1);await f.preview(strokes[20].stableTarget);
  assert.deepEqual(f.cursors.slice(asked+1),[0,8,16],'another revision is looked through from its start');
});
test('two reads of a layer at the same moment list it once, and neither sees the other\'s changes',async()=>{
  const f=crowded(2000),[a,b]=await Promise.all([f.read('L',i=>i.stableTarget.strokeId.length===2),f.read()]);
  assert.equal(f.pages,4+1,'one listing and one page of outlines');
  assert.deepEqual([a.items[3].segments.length,b.items[3].segments],[4,undefined]);
});
test('the listings kept from earlier revisions are bounded by their items, not only by their number',async()=>{
  const f=crowded(16000),cost=async revision=>{f.at(revision);const before=f.pages;await f.read();return f.pages-before;};
  for(let revision=0;revision<4;revision++)assert.equal(await cost(revision),32,`revision ${revision} is listed`);
  assert.equal(await cost(3),0,'the current listing is held');
  assert.equal(await cost(2),0,'and so is the one before it');
  assert.equal(await cost(0),32,'four listings of 16,000 items are not all kept');
});
test('the listing being read is never the one put out',async()=>{
  const f=crowded({A:10,B:16000,C:16000,D:16000}),cost=async layer=>{const before=f.pages;await f.read(layer);return f.pages-before;};
  assert.deepEqual([await cost('A'),await cost('B'),await cost('C'),await cost('D')],[1,32,32,32]);
  assert.equal(await cost('A'),0,'the oldest listing is held while it is read, whatever the later ones add up to');
});
test('the application client lets a page of strokes through whole and keeps every other object read at 4,096 bytes',async()=>{
  const SDK=require('../src/js/adapters/native-application.js'),pin={instanceId:'i',documentId:'d'},at={atRevision:0,documentSnapshotId:'native-object:d:0'};
  const target=n=>({contextId:'scene-root',layerUid:'L',strokeId:(n===20?'data:':'s')+n,frameScope:{kind:'authored',frame:0}}),view={kind:'subselect',contextId:'scene-root',layerUid:'L',frame:0,workId:'w',viewGeneration:1,cursor:0};
  const items=Array.from({length:300},(_,n)=>({stableTarget:target(n),closed:false,outline:[[0,0,0,0,0,0],[n,n,0,0,0,0]]}));
  const ask=(payload,result)=>SDK.createNativeApplicationAdapter('ui',{dispatch:async q=>({apiVersion:2,requestId:q.requestId,...pin,contentRevision:0,ok:true,result})}).dispatch({apiVersion:2,requestId:'q',...pin,operation:'query.document.object',payload});
  const form={...view,hitTest:true,outlines:true},page={...at,...form,total:300,nextCursor:null,preview:false,items};
  assert.ok(JSON.stringify(page).length>4096);
  assert.equal((await ask({...at,view:{...form,limit:300}},page)).result.items.length,300);
  const big={atRevision:0,documentSnapshotId:'x'.repeat(4097),subselect:{stableTarget:target(1),closed:false,total:1,cursor:0,nextCursor:null,preview:false,segments:[{point:[0,0],handleIn:[0,0],handleOut:[0,0]}]}};
  await assert.rejects(ask({...at,stableTarget:target(1),subselect:{cursor:0,limit:16}},big),/response exceeds 4096 encoded bytes/);
});
