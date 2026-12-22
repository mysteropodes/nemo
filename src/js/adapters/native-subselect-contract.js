/* Closed native subselect intent and read-page validation. No state or geometry writer. */
(function(root,factory){const api=factory();if(typeof module==='object'&&module.exports)module.exports=api;else root.NemoNativeSubselectContract=api;
}(typeof globalThis==='object'?globalThis:this,function(){
  'use strict';
  const EDIT='command.document.object.subselect.edit',own=(v,k)=>Object.prototype.hasOwnProperty.call(v,k);
  const object=v=>v!==null&&typeof v==='object'&&!Array.isArray(v)&&(Object.getPrototypeOf(v)===Object.prototype||Object.getPrototypeOf(v)===null);
  const exact=(v,keys,optional=[])=>object(v)&&keys.every(k=>own(v,k))&&Object.keys(v).every(k=>keys.includes(k)||optional.includes(k));
  const integer=(v,max)=>Number.isSafeInteger(v)&&v>=0&&(max===undefined||v<=max),point=v=>Array.isArray(v)&&v.length===2&&v.every(Number.isFinite);
  const indices=v=>Array.isArray(v)&&v.length>0&&v.length<=256&&v.every(n=>integer(n,255))&&new Set(v).size===v.length;
  const fail=message=>{throw new TypeError(message);};
  // #2372 SEL-STYLE: the style a panel shows for a listed item, each member optional: hex fill / stroke, a positive width, an opacity in 0..1,
  // and (SEL-STYLE2) the stroke details cap, join, miter, dashOffset, paintOrder, and (INSP-READBACK) strokeStyle and a texture anchor's brushPreset.
  const hexColour=v=>typeof v==='string'&&/^#(?:[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(v);
  const finite=v=>typeof v==='number'&&Number.isFinite(v);
  // #2372 native-fill-gradient: the record's stored two-stop gradient (record-space ends, stops as stored), the body a restyle step's fillGradient takes back.
  const listedGradient=g=>exact(g,['kind','from','to','stops'])&&['linear','radial'].includes(g.kind)&&[g.from,g.to].every(a=>Array.isArray(a)&&a.length===2&&a.every(finite))&&
    Array.isArray(g.stops)&&g.stops.length===2&&g.stops.every(t=>exact(t,['offset','color'])&&finite(t.offset)&&/^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(t.color));
  // #2372 native-stroke-gradient-along: the record's stored stroke gradient along the path, its two end colours as stored.
  const listedAlong=g=>exact(g,['from','to'])&&[g.from,g.to].every(c=>typeof c==='string'&&/^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(c));
  const listedStyle=v=>exact(v,[],['fill','stroke','width','opacity','cap','join','miter','dashOffset','paintOrder','strokeStyle','brushPreset','maskMode','maskFeather','fillGradient',
    'strokeGradientAlongPath'])&&Object.keys(v).length>0&&(!own(v,'fill')||hexColour(v.fill))&&(!own(v,'stroke')||hexColour(v.stroke))&&
    (!own(v,'width')||finite(v.width)&&v.width>0)&&(!own(v,'opacity')||finite(v.opacity)&&v.opacity>=0&&v.opacity<=1)&&(!own(v,'cap')||['butt','round','square'].includes(v.cap))&&
    (!own(v,'join')||['miter','round','bevel'].includes(v.join))&&(!own(v,'miter')||finite(v.miter)&&v.miter>=0)&&(!own(v,'dashOffset')||finite(v.dashOffset))&&(!own(v,'paintOrder')||['fillFirst','strokeFirst'].includes(v.paintOrder))&&
    (!own(v,'strokeStyle')||['solid','dashed','dotted'].includes(v.strokeStyle))&&(!own(v,'brushPreset')||typeof v.brushPreset==='string'&&v.brushPreset.length>0&&v.brushPreset.length<=96)&&
    (!own(v,'maskMode')||['add','subtract','intersect'].includes(v.maskMode))&&(!own(v,'maskFeather')||finite(v.maskFeather)&&v.maskFeather>=0)&&(!own(v,'fillGradient')||listedGradient(v.fillGradient))&&
    (!own(v,'strokeGradientAlongPath')||listedAlong(v.strokeGradientAlongPath));
  // #2256: a presented-stroke VIEW may name the entered component the workspace controller holds (never free text); the edit intent stays on the scene root.
  const viewContext=id=>{if(id==='scene-root')return true;try{const c=globalThis.NemoNativeComponentContext;return typeof id==='string'&&!!id&&!!c&&typeof c.contextId==='function'&&c.contextId(globalThis)===id;}catch(_){return false;}};
  function target(v,context){return exact(v,['contextId','layerUid','frameScope','strokeId'])&&v.contextId===(context||'scene-root')&&
    ['layerUid','strokeId'].every(k=>typeof v[k]==='string'&&v[k].length>0)&&exact(v.frameScope,['kind','frame'])&&
    ['authored','reference'].includes(v.frameScope.kind)&&integer(v.frameScope.frame,4294967295);}
  // The target of an edit or read: the scene root, or the record's own context when it is the entered component the workspace controller holds.
  const heldTarget=v=>!!v&&typeof v==='object'&&viewContext(v.contextId)&&target(v,v.contextId);
  function intent(v){
    if(!object(v))return false;let keys,valid,optional=[];
    switch(v.kind){
      case 'move':keys=['kind','indices','delta'];valid=indices(v.indices)&&point(v.delta);break;
      case 'scale':keys=['kind','indices','scale','anchor'];valid=indices(v.indices)&&point(v.scale)&&point(v.anchor);break;
      case 'rotate':keys=['kind','indices','degrees','center'];valid=indices(v.indices)&&Number.isFinite(v.degrees)&&point(v.center);break;
      case 'pointType':keys=['kind','indices','pointType'];valid=indices(v.indices)&&['corner','smooth','symmetric','collapse'].includes(v.pointType);break;
      case 'handle':keys=['kind','index','handle','point','breakPair'];optional=['pairedPoint'];valid=(!own(v,'pairedPoint')||v.breakPair===true&&point(v.pairedPoint))&&integer(v.index,255)&&['handleIn','handleOut'].includes(v.handle)&&point(v.point)&&typeof v.breakPair==='boolean';break;
      case 'toggle':keys=['kind','index'];valid=integer(v.index,255);break;
      case 'insert':keys=['kind','curve','time'];valid=integer(v.curve,255)&&Number.isFinite(v.time)&&v.time>=1e-8&&v.time<=1-1e-8;break;
      case 'delete':keys=['kind','indices'];valid=indices(v.indices);break;
      default:return false;
    }
    return valid&&exact(v,keys,optional);
  }
  function payload(op,v){if(op!==EDIT||!exact(v,['command','stableTarget','intent'],['atFrame'])||v.command!=='object.subselect.edit'||!heldTarget(v.stableTarget)||!intent(v.intent)||own(v,'atFrame')&&!integer(v.atFrame,4294967295))fail('Invalid native subselect intent');}
  function result(op,v){if(op!==EDIT||!exact(v,['applied','historyEntriesAdded'])||typeof v.applied!=='boolean'||v.historyEntriesAdded!==Number(v.applied))fail('Invalid subselect receipt');}
  function correlate(q,r){result(q.operation,r.result);if(q.instanceId!==r.instanceId||q.documentId!==r.documentId||q.expectedRevision+Number(r.result.applied)!==r.contentRevision)fail('Subselect receipt origin mismatch');}
  function readPayload(v){if(!exact(v,['atRevision','documentSnapshotId','stableTarget','subselect'])||!integer(v.atRevision)||typeof v.documentSnapshotId!=='string'||!v.documentSnapshotId||!heldTarget(v.stableTarget)||
    !exact(v.subselect,['cursor','limit'],['preview','paint','hitTest','center','atFrame'])||!integer(v.subselect.cursor,256)||!integer(v.subselect.limit,16)||!v.subselect.limit||own(v.subselect,'preview')&&!intent(v.subselect.preview)||own(v.subselect,'paint')&&v.subselect.paint!==true||
    // #2362: hit-test geometry is the painted outline of any record, never with a preview or the paint mode.
    own(v.subselect,'hitTest')&&(v.subselect.hitTest!==true||own(v.subselect,'preview')||own(v.subselect,'paint'))||own(v.subselect,'center')&&(v.subselect.center!==true||v.subselect.hitTest!==true)||own(v.subselect,'atFrame')&&(!integer(v.subselect.atFrame,4294967295)||v.subselect.hitTest!==true))fail('Invalid subselect read selector');}
  function readResult(v){
    if(!exact(v,['atRevision','documentSnapshotId','subselect'])||!integer(v.atRevision)||typeof v.documentSnapshotId!=='string'||!v.documentSnapshotId)fail('Invalid subselect read result');
    const s=v.subselect;
    if(!exact(s,['stableTarget','closed','total','cursor','nextCursor','segments','preview'],['paint','hitTest','center','widths','pointTypes','atFrame'])||own(s,'atFrame')&&(!integer(s.atFrame,4294967295)||s.hitTest!==true)||own(s,'hitTest')&&s.hitTest!==true||own(s,'center')!==own(s,'widths')||own(s,'center')&&(s.center!==true||!Array.isArray(s.widths)||!s.widths.every(Number.isFinite)||s.widths.length!==(Array.isArray(s.segments)?s.segments.length:-1))||!heldTarget(s.stableTarget)||typeof s.closed!=='boolean'||typeof s.preview!=='boolean'||own(s,'paint')&&(s.paint!==true||s.closed!==true)||
      !integer(s.total,256)||!integer(s.cursor,s.total)||!Array.isArray(s.segments)||s.segments.length>16||s.cursor+s.segments.length>s.total||
      !s.segments.every(a=>exact(a,['point','handleIn','handleOut'])&&point(a.point)&&point(a.handleIn)&&point(a.handleOut)))fail('Invalid subselect geometry page');
    // #2356: the plain editable read lists the type each vertex shows (corner, smooth or symmetric), one per segment of the page.
    if(own(s,'pointTypes')&&(!Array.isArray(s.pointTypes)||s.pointTypes.length!==s.segments.length||!s.pointTypes.every(t=>['corner','smooth','symmetric'].includes(t))||own(s,'paint')||own(s,'hitTest')||own(s,'center')))fail('Invalid subselect point types');
    const end=s.cursor+s.segments.length;
    if(end===s.total?s.nextCursor!==null:s.nextCursor!==end||!s.segments.length)fail('Invalid subselect page progress');
  }
  const sameTarget=(a,b)=>['contextId','layerUid','strokeId'].every(k=>a[k]===b[k])&&['kind','frame'].every(k=>a.frameScope[k]===b.frameScope[k]);
  function readCorrelate(p,r,documentId){readPayload(p);readResult(r);const s=r.subselect;
    if(p.atRevision!==r.atRevision||p.documentSnapshotId!==r.documentSnapshotId||!sameTarget(p.stableTarget,s.stableTarget)||s.cursor!==p.subselect.cursor||
      (own(s,'atFrame')!==own(p.subselect,'atFrame')||s.atFrame!==p.subselect.atFrame)||s.segments.length!==Math.min(p.subselect.limit,s.total-s.cursor)||s.preview!==own(p.subselect,'preview')||own(s,'paint')!==own(p.subselect,'paint')||own(s,'hitTest')!==own(p.subselect,'hitTest')||own(s,'center')!==own(p.subselect,'center')||
      documentId!==undefined&&r.documentSnapshotId!==`native-object:${documentId}:${p.atRevision}`)fail('Subselect read origin mismatch');return true;
  }
  const bytes=s=>new TextEncoder().encode(s).length;
  function viewPayload(p){
    const v=p&&p.view;
    if(!exact(p,['atRevision','documentSnapshotId','view'])||!integer(p.atRevision)||typeof p.documentSnapshotId!=='string'||!p.documentSnapshotId||
      !exact(v,['kind','contextId','layerUid','frame','workId','viewGeneration','cursor','limit'],['preview','hitTest','outlines'])||v.kind!=='subselect'||!viewContext(v.contextId)||own(v,'hitTest')&&(v.hitTest!==true||own(v,'preview'))||
      typeof v.layerUid!=='string'||!v.layerUid||typeof v.workId!=='string'||!/^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(v.workId)||
      !integer(v.frame,4294967295)||!integer(v.viewGeneration)||!v.viewGeneration||!integer(v.cursor,16384)||!integer(v.limit,own(v,'preview')?8:512)||!v.limit||own(v,'outlines')&&(v.outlines!==true||own(v,'preview'))||own(v,'preview')&&(!exact(v.preview,['stableTarget','intent'])||!target(v.preview.stableTarget,v.contextId)||!intent(v.preview.intent)))fail('Invalid subselect presentation selector');
  }
  // #2372: a listed dynamic shape is its kind and the finite members that kind owns (never the generator box): the body object.parametric.set takes back.
  const SHAPE_MEMBERS={rect:['tl','tr','br','bl'],ellipse:['startAngle','sweep','innerRadius'],star:['pointCount','innerRatio','cornerRadius']};
  function paramShape(v){
    const members=v&&typeof v==='object'&&!Array.isArray(v)&&SHAPE_MEMBERS[v.kind];
    return !!members&&Object.keys(v).every(k=>k==='kind'||members.includes(k)&&typeof v[k]==='number'&&Number.isFinite(v[k]));
  }
  // #2376: the vector groups a listed record sits in, outermost first: one to four bounded ids, each with an optional bounded name and an optional combine mode.
  const COMBINE_MODES=['none','unite','subtract','intersect','exclude'];
  const groupPath=v=>Array.isArray(v)&&v.length>=1&&v.length<=4&&v.every(g=>exact(g,['id'],['name','mode'])&&typeof g.id==='string'&&g.id.length>0&&bytes(g.id)<=128&&(!own(g,'name')||typeof g.name==='string'&&bytes(g.name)<=256)&&(!own(g,'mode')||COMBINE_MODES.includes(g.mode)));
  // #2372: a renamed element's custom name (the layer's shapeNames entry): one to 256 bytes, no control character.
  const shapeName=v=>typeof v==='string'&&v.length>0&&bytes(v)<=256&&!/[\u0000-\u001f\u007f-\u009f]/.test(v);
  // An `outlines` page: each item's points as rows [x, y, inX, inY, outX, outY]. An image, a text block or a refused geometry has none. The editable
  // listing adds the type of each vertex, or the painted outline of a pressure stroke.
  const rows=v=>Array.isArray(v)&&v.length<=256&&v.every(a=>Array.isArray(a)&&a.length===6&&a.every(Number.isFinite));
  function outlined(i,r){
    const hit=own(r,'hitTest');
    return exact(i,['stableTarget','closed'],hit?['outline']:['outline','pointTypes','paint'])&&target(i.stableTarget,r.contextId)&&i.stableTarget.layerUid===r.layerUid&&typeof i.closed==='boolean'&&
      (own(i,'outline')?rows(i.outline)&&(hit||own(i,'pointTypes')!==own(i,'paint')):!own(i,'pointTypes')&&!own(i,'paint'))&&(!own(i,'paint')||rows(i.paint))&&
      (!own(i,'pointTypes')||Array.isArray(i.pointTypes)&&i.pointTypes.length===i.outline.length&&i.pointTypes.every(t=>['corner','smooth','symmetric'].includes(t)));
  }
  function viewResult(r){
    if(!exact(r,['kind','atRevision','documentSnapshotId','contextId','layerUid','frame','workId','viewGeneration','cursor','total','nextCursor','items','preview'],['hitTest','layerMatrix','outlines'])||own(r,'outlines')&&(r.outlines!==true||r.preview===true)||own(r,'hitTest')&&r.hitTest!==true||own(r,'layerMatrix')&&(!own(r,'hitTest')||!Array.isArray(r.layerMatrix)||r.layerMatrix.length!==6||!r.layerMatrix.every(Number.isFinite)||Math.abs(r.layerMatrix[0]*r.layerMatrix[3]-r.layerMatrix[1]*r.layerMatrix[2])<1e-12)||
      typeof r.preview!=='boolean'||!integer(r.total,16384)||!integer(r.cursor,r.total)||!Array.isArray(r.items)||r.items.length>(r.preview===true?8:512)||r.cursor+r.items.length>r.total)fail('Invalid subselect selection page');
    viewPayload({atRevision:r.atRevision,documentSnapshotId:r.documentSnapshotId,view:{kind:r.kind,contextId:r.contextId,layerUid:r.layerUid,frame:r.frame,workId:r.workId,viewGeneration:r.viewGeneration,cursor:r.cursor,limit:8}});
    if(own(r,'outlines')){if(!r.items.every(item=>outlined(item,r)))fail('Invalid native subselect outline');}
    else for(const item of r.items){
      // A hit-test listing (#2362) gives every painted record its bounds, role and fill flag instead of a paint count; a raster image
      // or text block (#2372) is listed too, its bounds the painted rect/glyph box and its count 0 (no editable geometry).
      if(own(r,'hitTest')?!exact(item,['stableTarget','closed','count','matrix','bounds','role','filled'],['strokeWidth','owner','brush','group','boxAngle','xformAnchorKey','xformAnchorCustom','style','paramShape','groupPath','shapeName','vertexOffsets'])||own(item,'vertexOffsets')&&!(Array.isArray(item.vertexOffsets)&&item.vertexOffsets.length===item.count&&item.vertexOffsets.every(o=>Array.isArray(o)&&o.length===2&&o.every(Number.isFinite)))||own(item,'xformAnchorKey')&&['tl','tc','tr','ml','mc','mr','bl','bc','br'].indexOf(item.xformAnchorKey)<0||own(item,'xformAnchorCustom')&&!(Array.isArray(item.xformAnchorCustom)&&item.xformAnchorCustom.length===2&&item.xformAnchorCustom.every(Number.isFinite))||typeof item.filled!=='boolean'||own(item,'paramShape')&&!paramShape(item.paramShape)||own(item,'groupPath')&&!groupPath(item.groupPath)||own(item,'strokeWidth')&&!(typeof item.strokeWidth==='number'&&Number.isFinite(item.strokeWidth)&&item.strokeWidth>=0)||own(item,'boxAngle')&&!(typeof item.boxAngle==='number'&&Number.isFinite(item.boxAngle))||own(item,'style')&&!listedStyle(item.style)||!Array.isArray(item.bounds)||item.bounds.length!==4||!item.bounds.every(Number.isFinite)||
        !['plain','ribbon','fill','shape','brush','raster','text','mask'].includes(item.role)||own(item,'owner')&&(item.role!=='fill'||typeof item.owner!=='string'||!item.owner)||own(item,'brush')&&!['anchor','copy','bitmap'].includes(item.brush)||own(item,'group')&&(!own(item,'brush')||typeof item.group!=='string'||!item.group):!exact(item,['stableTarget','closed','count','matrix'],['paintCount']))fail('Invalid native subselect item');
      if(own(item,'shapeName')&&!shapeName(item.shapeName))fail('Invalid native subselect item');
      if(!target(item.stableTarget,r.contextId)||item.stableTarget.contextId!==r.contextId||item.stableTarget.layerUid!==r.layerUid||typeof item.closed!=='boolean'||
        !integer(item.count,256)||own(item,'paintCount')&&(!integer(item.paintCount,256)||item.paintCount<2||item.closed!==false)||!Array.isArray(item.matrix)||item.matrix.length!==6||!item.matrix.every(Number.isFinite))fail('Invalid native subselect transform');
      const m=item.matrix,det=m[0]*m[3]-m[1]*m[2];if(!Number.isFinite(det)||Math.abs(det)<1e-12)fail('Singular native subselect transform');
    }
    const end=r.cursor+r.items.length;if(end===r.total?r.nextCursor!==null:r.nextCursor!==end||!r.items.length)fail('Invalid subselect selection progress');
  }
  // A page may be shorter than the limit (the engine shortens it to fit the byte cap); the progress check in viewResult requires nextCursor to follow the items actually sent.
  function viewCorrelate(p,r,documentId){viewPayload(p);viewResult(r);
    if(p.atRevision!==r.atRevision||p.documentSnapshotId!==r.documentSnapshotId||r.preview!==own(p.view,'preview')||own(r,'hitTest')!==own(p.view,'hitTest')||own(r,'outlines')!==own(p.view,'outlines')||['kind','contextId','layerUid','frame','workId','viewGeneration','cursor'].some(k=>p.view[k]!==r[k])||
      r.items.length>Math.min(p.view.limit,r.total-r.cursor)||documentId!==undefined&&r.documentSnapshotId!==`native-object:${documentId}:${p.atRevision}`)fail('Subselect presentation origin mismatch');return true;
  }
  // Bulk reading of one listing. `page(cursor,limit,form)` answers one correlated page of it, always at the same pinned revision.
  const PAGE=512,PAGE_BYTES=524288;
  async function readItems(page){
    let cursor=0,total=null,pose=null;const items=[];
    while(cursor!==null){
      const r=await page(cursor,PAGE);
      if(total!==null&&total!==r.total)throw Object.assign(new Error('Listed items changed between pages'),{code:'uncorrelated'});
      total=r.total;for(const item of r.items)items.push(item);if(r.layerMatrix)pose=r.layerMatrix.slice();cursor=r.nextCursor;
    }
    return {items:items,pose:pose};
  }
  // The points of the `wanted` ones of `items` (a whole listing), given to `take` one by one. An item the engine lists without points is left out: its own
  // read then says why.
  async function readOutlines(page,items,wanted,take){
    const points=v=>v.map(a=>({point:[a[0],a[1]],handleIn:[a[2],a[3]],handleOut:[a[4],a[5]]})),keep=new Set(wanted),at=[];
    items.forEach((item,i)=>{if(keep.has(item))at.push(i);});
    for(let next=0;next<at.length;){
      let last=next;while(last+1<at.length&&at[last+1]-at[next]<PAGE)last++;
      const r=await page(at[next],at[last]-at[next]+1,{outlines:true});
      if(r.total!==items.length)throw Object.assign(new Error('Listed items changed between pages'),{code:'uncorrelated'});
      for(;next<at.length&&at[next]<r.cursor+r.items.length;next++){
        const item=items[at[next]],sent=r.items[at[next]-r.cursor];
        if(!sameTarget(item.stableTarget,sent.stableTarget))throw Object.assign(new Error('An outline names another item'),{code:'uncorrelated'});
        if(!sent.outline)continue;
        const geometry={closed:sent.closed,segments:points(sent.outline)};if(sent.pointTypes)geometry.pointTypes=sent.pointTypes;
        take(item,geometry,sent.paint&&{closed:true,segments:points(sent.paint)});
      }
    }
  }
  return Object.freeze({EDIT,PAGE_BYTES,readItems,readOutlines,intent,target,payload,result,correlate,readPayload,readResult,readCorrelate,viewPayload,viewResult,viewCorrelate,bytes,sameTarget});
}));
