'use strict';
// The key drawer numbers frames like the timeline ruler (1-based: ruler cell text is i+1) and the
// influence field uses the Motion field styling instead of an unstyled native input.
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const root=path.join(__dirname,'..');
const keys=fs.readFileSync(path.join(root,'src/js/adapters/native-motion-property-keys.js'),'utf8');
const css=fs.readFileSync(path.join(root,'src/css/style.css'),'utf8');
test('drawer rows label frames 1-based like the ruler',()=>{
 assert.match(keys,/'Frame '\+String\(k\.frame\+1\)/);
 assert.match(keys,/'Select key at frame '\+String\(k\.frame\+1\)/);
 assert.doesNotMatch(keys,/'Frame '\+String\(k\.frame\)/);
});
test('influence button sends the raw value, then shows the clamped stored value',()=>{
 assert.match(keys,/percent:number\}\)\)\.then\(function\(done\)\{if\(done===true&&!retired\)percent\.value=String\(Math\.min\(100,Math\.max\(0,number\)\)\)/);
});
test('right-panel rows give the label its width',()=>{
 assert.match(css,/#motion-props-body \.motion-prop-row\{padding-left:6px;gap:3px;\}/);
 assert.match(css,/#motion-props-body \.motion-prop-row \.pi\.motion-val\{width:42px;\}/);
});
test('influence input is styled as a Motion field and scrubbable',()=>{
 assert.match(keys,/percent\.className='pi scrub motion-val motion-key-influence'/);
 assert.match(css,/\.motion-keys-drawer \.pi\.motion-key-influence\{/);
 assert.match(css,/\.native-motion-property-value\.motion-fields\{gap:2px;\}/);
 assert.match(css,/\.native-motion-property-status:empty\{position:absolute;/);
 assert.match(keys,/percent\.min='0';percent\.max='100'/);
});
