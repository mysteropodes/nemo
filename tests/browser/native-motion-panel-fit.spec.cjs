'use strict';
// #2983: the right-panel Motion rows and the key drawer must show their whole label and value. Real index.html markup for
// #motion-props-sec, real css/style.css and the real native Motion adapters run in Chromium with a fake ports fixture, at the
// default #props-panel width and at -20%/+20%, with the longest translated labels and 3- to 5-digit values. WebKit (the Mac app)
// renders text wider than Chromium, so every label and value must fit with 10% slack. Controlled DOM only, not Mac acceptance.
const {test,expect}=require('@playwright/test');
const fs=require('node:fs'),path=require('node:path');
const root=path.resolve(__dirname,'../..');
const read=(file)=>fs.readFileSync(path.join(root,file),'utf8');
const adapters=['adapters/native-object-ui','application/presenter-seam','adapters/native-layer-list-presenter','adapters/native-motion-property-view','adapters/native-motion-key-lock-menu',
  'adapters/native-motion-property-keys','adapters/native-motion-property-value','adapters/native-motion-property-panel','adapters/native-motion-property-binding'].map((name)=>'src/js/'+name+'.js');
const fixture=JSON.parse(read('engineering/application/examples/native-property-metadata-v1/cases.json'));
const motion=read('src/js/motion.js'),html=read('src/index.html'),css=read('src/css/style.css'),i18n=read('src/js/i18n.js');
const PROPS=['position','anchor','rotation','scale','opacity'];
const KEYS={position:'propPosition',anchor:'propAnchorPoint',rotation:'propRotation',scale:'propScale',opacity:'propOpacity'};
const SLACK=1.1;
const DEFAULT_WIDTH=Number(/#props-panel\{width:(\d+)px;/.exec(css)[1]);

function section(){const a=html.indexOf('<div class="psec" id="motion-props-sec">'),b=html.indexOf('<div class="psec" id="assets-sec">',a);if(a<0||b<a)throw Error('motion-props-sec markup not found');return html.slice(a,b);}
function literal(name){const m=new RegExp('\\n  var '+name+' = (\\{[^\\n]*\\});').exec(motion);if(!m)throw Error(name+' not found');return new Function('return '+m[1])();}
function installer(){const a=motion.indexOf('  (function installNativeMotionMetadata(){'),b=motion.indexOf('  // Workspace continuity, restore half',a);if(a<0||b<a)throw Error('installer not found');return motion.slice(a,b);}
// The translated row labels, in i18n.js locale order (en, fr, ja, es).
function translations(){
  const out=[{},{},{},{}];
  for(const p of PROPS){const re=new RegExp(KEYS[p]+"\\s*:\\s*'([^']*)'",'g');let m,i=0;while((m=re.exec(i18n))&&i<4)out[i++][p]=m[1];}
  out.forEach((labels,i)=>{if(Object.keys(labels).length!==PROPS.length)throw Error('locale '+i+' misses a Transform label');});
  return out;
}
function fixtureData(){
  const first=fixture.cases.find((c)=>c.expectedResult);
  const targets=fixture.cases.filter((c)=>['targets-small-first-page','targets-next-page-deduplicates-authored-frames-excludes-reference-only'].includes(c.name)).flatMap((c)=>c.expectedResult.items);
  const authored=fixture.cases.filter((c)=>c.documentVariant==='authored-facts').flatMap((c)=>c.expectedResult.items);
  const rows=fixture.propertyPageOracle.map((row)=>authored.find((v)=>v.property===row.property)||row);
  return {request:first.request,categories:first.expectedResult.unavailableCategories,targets,rows};
}

async function mount(page,labels,value){
  await page.goto('about:blank');
  await page.setContent('<!doctype html><html><head><meta charset="utf-8"><style>'+css+'</style></head><body class="mode-motion">'+
    '<div style="display:flex"><div id="props-panel">'+section()+'</div></div><div id="layer-list"></div><div id="frame-hdr"></div><div id="frame-grid"></div><canvas id="drawing-canvas"></canvas></body></html>');
  for(const file of adapters)await page.addScriptTag({content:read(file)});
  return page.evaluate(async({data,source,labels,dims,value})=>{
    const sleep=(ms)=>new Promise((r)=>setTimeout(r,ms));
    const q=data.request;
    const info={instanceId:q.instanceId,documentId:q.documentId,lifecycleGeneration:1,contentRevision:q.atRevision,documentSnapshotId:q.documentSnapshotId,totalFrames:21,canvasW:320,canvasH:180,fps:24,
      layers:[{layerUid:'L0',name:'Blue',visible:true}]};
    Object.assign(window,{state:{appMode:'motion',activeLayerIdx:0,activeSymbolId:null,currentFrame:0},_layerSel:[0],showContextMenu(){},showToast(){}});
    const receipt=()=>({...info,available:true,kind:'native-object',presentation:{...info,owner:'native',status:'presented',frame:window.state.currentFrame}});
    const session={isActive:()=>true,blocksLegacy:()=>true,info:()=>info,readPresentedObjectSession:receipt};
    const base=(selector,kind)=>({instanceId:selector.instanceId,documentId:selector.documentId,atRevision:selector.atRevision,documentSnapshotId:selector.documentSnapshotId,kind});
    const ports={currentSession:()=>session,projectionReady:(v)=>v===info,readTransportGeneration:()=>0,
      async readPropertyMetadata(selector){const view=selector.view,list=view.kind==='targets'?data.targets:data.rows;
        const items=JSON.parse(JSON.stringify(list.slice(view.offset,view.offset+Math.min(view.limit,5))));
        return {...base(selector,view.kind),target:view.kind==='targets'?null:view.target,items,nextOffset:view.offset+items.length<list.length?view.offset+items.length:null,unavailableCategories:data.categories};},
      async readProperty(selector){const view=selector.view,row=data.rows.find((r)=>r.property===view.property),dim=row.dimension;
        if(view.kind==='expressionState')return {...base(selector,'expressionState'),target:view.target,property:view.property,frame:view.frame,expression:{present:false,enabled:false},evaluation:{state:'evaluated',diagnostic:null}};
        if(view.kind==='authoredKeys')return {...base(selector,'authoredKeys'),target:view.target,property:view.property,dimension:dim,trackPresent:true,
          items:[{frame:0,v:Array.from({length:dim},()=>value)},{frame:12,v:Array.from({length:dim},()=>value)}],nextOffset:null};
        return {...base(selector,'rawSample'),target:view.target,property:view.property,dimension:dim,frame:view.frame,value:Array.from({length:dim},()=>value)};},
      async editProperty(){return {applied:true,historyEntriesAdded:1};},
      async editPropertyTrack(){return {applied:true,historyEntriesAdded:1};},
      selectLayer:()=>true,repaint:()=>NemoNativeObjectUI.render(window,info,true,ports)};
    window.PROP_LABEL=labels;
    new Function('PROP_LABEL','PROP_DIM_LABELS','_motionFilterMode','localStorage',source).call(window,labels,dims,'all',{setItem(){}});
    const ok=NemoNativeObjectUI.render(window,info,true,ports);
    const until=Date.now()+3000;
    while(Date.now()<until){const body=document.getElementById('motion-props-body');if(body.querySelectorAll('.motion-prop-row input.motion-val').length>=8&&!/Loading/.test(body.textContent))break;await sleep(10);}
    await sleep(100);
    return ok;
  },{data:fixtureData(),source:installer(),labels:{...literal('PROP_LABEL'),...labels},dims:literal('PROP_DIM_LABELS'),value});
}

// Natural text width (canvas, the element's own computed font) against the content box. A clipped or ellipsised label or value
// fails, and so does one that fits in Chromium with less than 10% to spare.
function measure({props,slack}){
  const ctx=document.createElement('canvas').getContext('2d'),cs=(el)=>getComputedStyle(el);
  const textWidth=(el,text)=>{const s=cs(el);ctx.font=s.fontStyle+' '+s.fontWeight+' '+s.fontSize+' '+s.fontFamily;return ctx.measureText(text).width;};
  const content=(el)=>{const s=cs(el);return el.clientWidth-parseFloat(s.paddingLeft)-parseFloat(s.paddingRight);};
  const panel=document.getElementById('props-panel').getBoundingClientRect(),problems=[];
  const fits=(what,el,text,margin=slack)=>{
    const need=textWidth(el,text)*margin,have=content(el),box=el.getBoundingClientRect();
    if(el.scrollWidth>el.clientWidth)problems.push(what+' "'+text+'" overflows ('+el.scrollWidth+'>'+el.clientWidth+')');
    else if(need>have)problems.push(what+' "'+text+'" fits without 10% slack ('+need.toFixed(1)+'>'+have.toFixed(1)+')');
    if(box.right>panel.right+0.5||box.left<panel.left-0.5)problems.push(what+' leaves the panel');
  };
  for(const p of props){
    const row=document.querySelector('#motion-props-body .motion-prop-row[data-property="'+p+'"]');
    if(!row){problems.push(p+' row missing');continue;}
    // The label is never shrunk: the engine gives it its own text width (WebKit's, on the Mac), so the 10% slack is structural.
    const name=row.querySelector('.motion-prop-name');fits(p+' label',name,name.textContent,1);
    if(cs(name).flexShrink!=='0')problems.push(p+' label can shrink');
    const inputs=row.querySelectorAll('input.motion-val');if(!inputs.length)problems.push(p+' has no value field');
    inputs.forEach((input,i)=>fits(p+' value '+i,input,input.value));
    if(row.scrollWidth>row.clientWidth)problems.push(p+' row overflows ('+row.scrollWidth+'>'+row.clientWidth+')');
  }
  return problems;
}

const VALUES=[123,-1234.56,-12345.6];
for(const value of VALUES){
  test('Transform rows show whole labels and values at the default panel width and +/-20%, every locale, value '+value,async({page})=>{
    const problems=[];
    for(const [i,labels] of translations().entries()){
      expect(await mount(page,labels,value),'native Motion UI renders').toBe(true);
      for(const width of [DEFAULT_WIDTH,Math.round(DEFAULT_WIDTH*0.8),Math.round(DEFAULT_WIDTH*1.2)]){
        await page.evaluate((w)=>{document.getElementById('props-panel').style.width=w+'px';},width);
        for(const p of await page.evaluate(measure,{props:PROPS,slack:SLACK}))problems.push('locale '+i+' width '+width+': '+p);
      }
    }
    expect(problems).toEqual([]);
  });
}

test('key drawer under Anchor Point: the row, its key lines and the influence field stay whole',async({page})=>{
  const problems=[],labels=translations()[3];
  expect(await mount(page,labels,-1234.56),'native Motion UI renders').toBe(true);
  const sw=page.locator('#motion-props-body .motion-prop-row[data-property="anchor"] .motion-stopwatch');
  await sw.click({modifiers:['Alt']});
  await page.waitForFunction(()=>{const d=[...document.querySelectorAll('.motion-keys-drawer')].find((n)=>!n.hidden);return !!d&&d.querySelectorAll('input[type="checkbox"]').length===2;});
  await page.evaluate(()=>{const d=[...document.querySelectorAll('.motion-keys-drawer')].find((n)=>!n.hidden),p=d.querySelector('.motion-key-influence');p.value='100';});
  for(const width of [DEFAULT_WIDTH,Math.round(DEFAULT_WIDTH*0.8),Math.round(DEFAULT_WIDTH*1.2)]){
    await page.evaluate((w)=>{document.getElementById('props-panel').style.width=w+'px';},width);
    for(const p of await page.evaluate(measure,{props:['anchor'],slack:SLACK}))problems.push('width '+width+': '+p);
    const drawer=await page.evaluate(({slack})=>{
      const out=[],d=[...document.querySelectorAll('.motion-keys-drawer')].find((n)=>!n.hidden),panel=document.getElementById('props-panel').getBoundingClientRect();
      const ctx=document.createElement('canvas').getContext('2d'),s=getComputedStyle(d.querySelector('.motion-key-influence'));
      ctx.font=s.fontStyle+' '+s.fontWeight+' '+s.fontSize+' '+s.fontFamily;
      const p=d.querySelector('.motion-key-influence'),have=p.clientWidth-parseFloat(s.paddingLeft)-parseFloat(s.paddingRight);
      if(ctx.measureText(p.value).width*slack>have)out.push('influence "'+p.value+'" does not fit');
      for(const n of d.querySelectorAll('label span,button,input')){const b=n.getBoundingClientRect();if(b.width&&(b.right>panel.right+0.5||n.scrollWidth>n.clientWidth+0.5))out.push('drawer "'+(n.textContent||n.value)+'" clipped');}
      if(d.scrollWidth>d.clientWidth)out.push('drawer overflows');
      return out;
    },{slack:SLACK});
    for(const p of drawer)problems.push('width '+width+': '+p);
  }
  expect(problems).toEqual([]);
});
