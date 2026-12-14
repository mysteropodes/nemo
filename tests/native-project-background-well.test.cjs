'use strict';
// The native settings row wraps #p-cbg in a '.color-well' div (native-object-ui.js). '.color-well' is the toolbar
// well: position:absolute;inset:0 inside its .cw-slot. Outside a slot the BG swatch landed at the top-left of the
// positioned #top-area, over the Select (V) button, so a click on V opened the colour picker.
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const css=fs.readFileSync(path.join(__dirname,'../src/css/style.css'),'utf8').replace(/\/\*[\s\S]*?\*\//g,'');
const ui=fs.readFileSync(path.join(__dirname,'../src/js/adapters/native-object-ui.js'),'utf8');

// Every innermost rule in source order (a rule inside @media is read as if unconditional, which can only over-report).
function rules(){const out=[],re=/([^{}]+)\{([^{}]*)\}/g;let m,order=0;
  while((m=re.exec(css)))out.push({selectors:m[1].split(',').map(s=>s.trim()),body:m[2],order:order++});
  return out;}
function specificity(s){return [(s.match(/#[\w-]+/g)||[]).length,(s.match(/\.[\w-]+|\[[^\]]+\]|:(?!:)[\w-]+/g)||[]).length,(s.replace(/[#.][\w-]+|\[[^\]]+\]|:+[\w-]+/g,' ').match(/[a-z][\w-]*/gi)||[]).length];}
function cmp(a,b){for(let i=0;i<3;i++)if(a[i]!==b[i])return a[i]-b[i];return 0;}
// The winning value of a property on an element that matches exactly the given simple selectors.
function winner(matching,prop){let best=null;
  for(const r of rules())for(const s of r.selectors){if(!matching.includes(s))continue;
    const m=new RegExp('(?:^|;)\\s*'+prop+'\\s*:\\s*([^;]+)').exec(r.body);if(!m)continue;
    const cand={value:m[1].trim(),spec:specificity(s),order:r.order};
    if(!best||cmp(cand.spec,best.spec)>0||cmp(cand.spec,best.spec)===0&&cand.order>best.order)best=cand;}
  return best&&best.value;}

test('the settings BG swatch wrapper is the native-object-ui color-well wrapper',()=>{
  assert.match(ui,/wrap\.id='native-project-background';wrap\.className='color-well'/);
});

test('the settings BG swatch flows in its row instead of the toolbar well absolute placement',()=>{
  const el=['.color-well','#native-project-background'];
  assert.equal(winner(['.color-well'],'position'),'absolute','the toolbar well itself stays absolutely placed in its slot');
  assert.equal(winner(el,'position'),'relative');
  assert.equal(winner(el,'inset'),'auto');
  assert.equal(winner(el,'width'),'22px');assert.equal(winner(el,'height'),'22px');
});
