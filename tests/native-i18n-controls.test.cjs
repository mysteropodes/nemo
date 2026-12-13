'use strict';
// 2026-12-11 UI conformance: the labels, tooltips, dialogs and panel notes the native adapters build in the DOM follow the interface
// language. A native-only sentence is its own SM.t key (adapters/i18n-native-ui.js, companion of i18n-native.js); a control the base
// app already translates reuses its i18n.js key. With no table, every one of them stays the English it was.
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const SRC=path.join(__dirname,'..','src','js'),ADAPTERS=path.join(SRC,'adapters');
const Controls=require('../src/js/adapters/i18n-native-ui.js'),Native=require('../src/js/adapters/i18n-native.js'),Runtime=require('../src/js/adapters/i18n-runtime.js');
function baseTables(){
  let captured=null;const sandbox={window:{NemoI18nRuntime:{install(_,I){captured=I;}}},document:{},localStorage:{}};
  vm.runInNewContext(fs.readFileSync(path.join(SRC,'i18n.js'),'utf8'),sandbox);return captured;
}
// The native adapters, plus the plugin host's and the script picker's native refusals (nemo-plugin.js #2354 I34, script-native-open.js),
// which show sentences from this table too.
const NATIVE_HOSTS=[path.join(SRC,'nemo-plugin.js'),path.join(SRC,'application/script-native-open.js')];
function adapterSource(){
  return fs.readdirSync(ADAPTERS).filter(f=>/^native-.*\.js$/.test(f)).map(f=>fs.readFileSync(path.join(ADAPTERS,f),'utf8'))
    .concat(NATIVE_HOSTS.map(f=>fs.readFileSync(f,'utf8'))).join('\n');
}
function install(lang,tables,extra){
  const node={style:{},classList:{toggle(){},add(){},remove(){}},setAttribute(){},addEventListener(){}};
  const root={state:{language:lang},SM:{},NemoI18nNative:extra};
  const doc={readyState:'complete',querySelectorAll:()=>[],getElementById:()=>null,querySelector:()=>null,documentElement:node,body:node,addEventListener(){}};
  Runtime.install({root,document:doc,state:()=>root.state,storage:()=>({getItem:()=>lang,setItem(){}})},tables);
  return root.SM.t;
}
// The browser path: i18n-native.js, then this file, both as index.html loads them, into one window.
function loadedNative(){
  const window={};const sandbox={window};
  for(const f of ['i18n-native.js','i18n-native-ui.js'])vm.runInNewContext(fs.readFileSync(path.join(ADAPTERS,f),'utf8'),sandbox);
  return window.NemoI18nNative;
}
const REUSED={btnCancel:'Cancel',layerEyeTitle:'Show / hide layer',layerLockTitle:'Lock / unlock layer',titleGuideLayerHint:null,textAnimTitle:'Animator',
  hdrTextAnimators:'Text animators',textAnimAdd:'Add animator',hdrText:'Text'};

test('every native control sentence is translated in fr, ja and es, and only there',()=>{
  assert.deepEqual(Object.keys(Controls),['fr','ja','es']);
  const keys=Object.keys(Controls.fr).sort();assert.ok(keys.length>=34,'rows: '+keys.length);
  for(const lang of ['fr','ja','es']){
    assert.deepEqual(Object.keys(Controls[lang]).sort(),keys,lang+' lists the same sentences as fr');
    for(const key of keys){
      const value=Controls[lang][key];assert.ok(typeof value==='string'&&value.trim()&&value!==key,lang+': '+key);
      for(const slot of key.match(/\{[a-z]+\}/g)||[])assert.ok(value.includes(slot),lang+' keeps '+slot+' in '+key);
    }
  }
  for(const s of ['Repeat','Unsaved changes','Motion properties','Select a palette, or create one.','This effect stack is too large to list or edit natively.'])
    for(const lang of ['fr','ja','es'])assert.ok(Controls[lang][s],lang+': '+s);
  assert.equal(Controls.fr.Repeat,'Répéter');
});

test('no row shadows an i18n.js key or an i18n-native.js row, and every row is a sentence an adapter shows',()=>{
  const base=baseTables(),source=adapterSource();
  for(const key of Object.keys(Controls.fr)){
    for(const lang of ['en','fr','ja','es'])assert.equal(Object.prototype.hasOwnProperty.call(base[lang],key),false,'i18n.js '+lang+' already has '+key);
    assert.equal(Object.prototype.hasOwnProperty.call(Native.fr,key),false,'i18n-native.js already has '+key);
    assert.ok(source.includes("'"+key+"'"),'no adapter shows '+key);
  }
});

test('the base keys the native controls reuse exist in all four locales and are the ones the adapters ask for',()=>{
  const base=baseTables(),source=adapterSource();
  for(const [key,english] of Object.entries(REUSED)){
    for(const lang of ['en','fr','ja','es'])assert.ok(typeof base[lang][key]==='string'&&base[lang][key],lang+' lacks '+key);
    if(english)assert.equal(base.en[key],english);
    assert.ok(source.includes("'"+key+"'"),'no adapter asks for '+key);
  }
});

test('loaded as index.html loads them, the rows reach SM.t in every language and English stays the sentence',()=>{
  const extra=loadedNative();
  assert.equal(extra.fr['Nothing changed.'],Native.fr['Nothing changed.'],'the i18n-native.js rows are kept');
  for(const [lang,want] of [['en','Repeat'],['fr','Répéter'],['ja','繰り返す'],['es','Repetir']]){
    const t=install(lang,baseTables(),extra);
    assert.equal(t('Repeat'),want);assert.equal(t('btnCancel'),baseTables()[lang].btnCancel);
    assert.equal(t('Unsaved changes'),lang==='en'?'Unsaved changes':Controls[lang]['Unsaved changes']);
  }
  // A row already present in window.NemoI18nNative is never replaced.
  const window={NemoI18nNative:{fr:{Repeat:'KEEP'}}};
  vm.runInNewContext(fs.readFileSync(path.join(ADAPTERS,'i18n-native-ui.js'),'utf8'),{window,module:undefined});
  assert.equal(window.NemoI18nNative.fr.Repeat,'KEEP');assert.equal(window.NemoI18nNative.ja.Repeat,'繰り返す');
});

test('the adapters route these controls through SM.t and keep the English text without a table',()=>{
  const read=f=>fs.readFileSync(path.join(ADAPTERS,f),'utf8');
  const cells=read('native-frame-cell-selection.js');
  assert.match(cells,/repeat\.textContent=word\('Repeat'\);close\.type='button';close\.textContent=word\('btnCancel','Cancel'\);/);
  assert.doesNotMatch(cells,/textContent='(Repeat|Cancel)'/);
  assert.match(read('native-layer-list-presenter.js'),/eye\.title=word\('layerEyeTitle','Show \/ hide layer'\)/);
  assert.match(read('native-object-project-file.js'),/title:say\(root,'Unsaved changes'\)/);
  assert.match(read('native-object-project-tabs-ui.js'),/cancelLabel:say\(root,'btnCancel','Cancel'\)/);
  // The helper itself: a missing table or key gives the English back, a listed one its translation.
  const helper=read('native-text-animator-desktop.js').match(/function say\(root,s,fallback\)\{.*\}/)[0];
  const say=vm.runInNewContext('('+helper+')');
  assert.equal(say({},'Remove'),'Remove');assert.equal(say({},'textAnimAdd','Add animator'),'Add animator');
  assert.equal(say({SM:{t:k=>k}},'textAnimAdd','Add animator'),'Add animator');
  assert.equal(say({SM:{t:()=>{throw new Error('x');}}},'Remove'),'Remove');
  assert.equal(say({SM:{t:install('fr',baseTables(),loadedNative())}},'Remove'),'Supprimer');
  assert.equal(say({SM:{t:install('fr',baseTables(),loadedNative())}},'textAnimAdd','Add animator'),'Ajouter un animateur');
});
