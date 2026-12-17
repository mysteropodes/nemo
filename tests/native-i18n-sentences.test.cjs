'use strict';
// 2026-12-10 UI conformance batch D: a native adapter's user-visible sentence is its own SM.t key. adapters/i18n-native.js carries
// the fr/ja/es rows, i18n-runtime.js adds them to the i18n.js tables at install, and the toast sink (timeline.js showToast) and the
// inline notices look the sentence up. A sentence listed nowhere comes back unchanged, so the adapters and the tests that assert
// their English text are untouched.
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const SRC=path.join(__dirname,'..','src','js');
const Native=require('../src/js/adapters/i18n-native.js'),Select=require('../src/js/adapters/i18n-native-select.js'),Runtime=require('../src/js/adapters/i18n-runtime.js');
function baseTables(){
  let captured=null;const sandbox={window:{NemoI18nRuntime:{install(_,I){captured=I;}}},document:{},localStorage:{}};
  vm.runInNewContext(fs.readFileSync(path.join(SRC,'i18n.js'),'utf8'),sandbox);return captured;
}
function sentences(){
  const dir=path.join(SRC,'adapters'),found=new Set(),re=/(?:notice|toast|showToast)\((?:root|host)?,? ?('(?:[^'\\]|\\.)*')\s*\)/g;
  for(const file of fs.readdirSync(dir).filter(f=>/^native-.*\.js$/.test(f))){
    const text=fs.readFileSync(path.join(dir,file),'utf8');let m;
    while((m=re.exec(text))){const value=vm.runInNewContext(m[1]);if(/^[A-Z]/.test(value)&&value.length>8)found.add(value);}
  }
  return [...found].sort();
}
// The real runtime over the real tables, in one language; `extra` stands for window.NemoI18nNative.
function install(lang,tables,extra){
  const node={style:{},classList:{toggle(){},add(){},remove(){}},setAttribute(){},addEventListener(){}};
  const root={state:{language:lang},SM:{},NemoI18nNative:extra};
  const doc={readyState:'complete',querySelectorAll:()=>[],getElementById:()=>null,querySelector:()=>null,documentElement:node,body:node,addEventListener(){}};
  Runtime.install({root,document:doc,state:()=>root.state,storage:()=>({getItem:()=>lang,setItem(){}})},tables);
  return root.SM.t;
}
const FRENCH=['Follow Path : choisissez d\'abord un calque de tracé.','Groupe aplati','La gomme n’a pas pu confirmer la dernière coupe.'];
test('every literal sentence a native adapter toasts is translated in fr, ja and es',()=>{
  const all=sentences();assert.ok(all.length>=120,'the scan still finds the adapters’ sentences ('+all.length+')');
  assert.deepEqual(Object.keys(Native),['en','fr','ja','es']);
  for(const lang of ['fr','ja','es']){
    // A sentence is translated by i18n-native.js or by the batch-4 file (i18n-native-select.js).
    const missing=all.filter(s=>!(typeof Native[lang][s]==='string'&&Native[lang][s])&&!(typeof Select[lang][s]==='string'&&Select[lang][s]));
    assert.deepEqual(missing,[],lang+' lacks '+missing.length+' native sentence(s)');
    assert.deepEqual(Object.keys(Native[lang]).sort(),Object.keys(Native.fr).sort(),'the three translated locales list the same sentences');
  }
  // English is the sentence itself: `en` only carries the French-source sentences, which `fr` repeats as they are.
  assert.deepEqual(Object.keys(Native.en).sort(),FRENCH.slice().sort());FRENCH.forEach(s=>assert.equal(Native.fr[s],s));
  for(const s of ['Native elements are unavailable.','Select frames','Done selecting','Repeat selected frames','Repetitions'])
    for(const lang of ['fr','ja','es'])assert.ok(Native[lang][s],lang+': '+s);
});
test('the runtime adds the native rows to the i18n.js tables, never over an existing key, and leaves i18n.js itself alone',()=>{
  const base=baseTables(),count=Object.keys(base.fr).length;
  assert.equal(base.fr['Nothing changed.'],undefined,'i18n.js does not carry the native sentences');
  for(const [lang,want] of [['en','Nothing changed.'],['fr','Rien n’a changé.'],['es','No ha cambiado nada.'],['ja','変更はありません。']]){
    const t=install(lang,baseTables(),Native);
    assert.equal(t('Nothing changed.'),want);assert.equal(t('Groupe aplati'),Native[lang]['Groupe aplati']);
    assert.equal(t('settingsTitle'),base[lang].settingsTitle,'existing keys answer as before');
  }
  const tables=baseTables(),t=install('fr',tables,{fr:{settingsTitle:'HIJACK','A new row':'Une ligne',bad:42},xx:{a:'b'}});
  assert.equal(t('settingsTitle'),base.fr.settingsTitle);assert.equal(t('A new row'),'Une ligne');assert.equal(t('bad'),'bad','a non-string row is not added');
  assert.equal(Object.keys(tables.fr).length,count+1);
  assert.equal(install('fr',baseTables(),undefined)('Nothing changed.'),'Nothing changed.','without the native file the sentence is shown as written');
});
test('the toast sink translates a listed sentence and shows every other text exactly as given',()=>{
  const timeline=fs.readFileSync(path.join(SRC,'timeline.js'),'utf8'),at=timeline.indexOf('\nfunction showToast(m){');assert.ok(at>=0);
  const source=timeline.slice(at,timeline.indexOf('\n',at+1));
  function sink(lang){
    const el={textContent:'',classList:{add(){},remove(){}}},window={SM:{t:install(lang,baseTables(),Native)},_toastT:0};
    const context={window,SM:window.SM,document:{getElementById:()=>el},clearTimeout(){},setTimeout(){return 1;}};
    vm.runInNewContext(source+';this.showToast=showToast;',context);
    return m=>{context.showToast(m);return el.textContent;};
  }
  const fr=sink('fr');
  assert.equal(fr('The selection could not be deleted.'),'La sélection n’a pas pu être supprimée.');
  // A base toast arrives already translated, or is a sentence no table lists: it passes through byte for byte.
  for(const text of ['Calque dupliqué','3 layer(s) selected','Saved — projet.nemo','']) assert.equal(fr(text),text);
  // Text that names an Object.prototype member, or carries markup, braces, quotes or a regex, is never resolved to anything else.
  for(const text of ['toString','constructor','__proto__','hasOwnProperty','valueOf','<b>bold</b> {n} 100% "quoted" \'single\' $1 .* [x] \\n'])
    for(const lang of ['en','fr','ja','es'])assert.equal(sink(lang)(text),text,lang+': '+text);
  const node={nodeType:1};assert.equal(sink('fr')(node),node,'a non-string message is not looked up');
  assert.match(fs.readFileSync(path.join(SRC,'adapters','native-shape-tree-ui.js'),'utf8'),/message\(say\('Native elements are unavailable\.', 'Native elements are unavailable\.'\)\)/);
});
test('index.html loads the native rows (and their i18n-native-ui.js companion) before the runtime, and the runtime right before i18n.js',()=>{
  const html=fs.readFileSync(path.join(SRC,'..','index.html'),'utf8');
  assert.match(html,/<script src="js\/adapters\/i18n-native\.js"><\/script>\n<script src="js\/adapters\/i18n-native-ui\.js"><\/script>\n<script src="js\/adapters\/i18n-native-text\.js"><\/script>\n<script src="js\/adapters\/i18n-native-select\.js"><\/script>\n<script src="js\/adapters\/i18n-native-labels\.js"><\/script>\n<script src="js\/adapters\/i18n-runtime\.js"><\/script>\n<script src="js\/i18n\.js"><\/script>/);
});
