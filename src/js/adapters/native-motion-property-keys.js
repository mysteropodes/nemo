/* Ordinary native authored-key inspector. Ports supply correlated D11 reads and
 * acknowledged D12 inner receipts; this component owns only DOM and selection. */
(function(root,factory){
  var node=typeof module==='object'&&module.exports,api=factory(node?require('./native-motion-property-view.js'):root.NemoNativeMotionPropertyView,node?require('./native-motion-key-lock-menu.js'):root.NemoNativeMotionKeyLockMenu);
  if(typeof module==='object'&&module.exports)module.exports=api;else root.NemoNativeMotionPropertyKeys=api;
}(typeof globalThis==='object'?globalThis:this,function(View,LockMenu){
  'use strict';
  var MAX_SELECTED=4096,MAX_ADDRESSES=32; // up to 32 keys are addressed one by one; a larger selection is named as runs of frames
  function object(v){return !!v&&typeof v==='object'&&!Array.isArray(v);}
  function exact(v,required,optional){return object(v)&&required.every(function(k){return Object.prototype.hasOwnProperty.call(v,k);})&&Object.keys(v).every(function(k){return required.includes(k)||(optional||[]).includes(k);});}
  function vector(v,n){return Array.isArray(v)&&v.length===n&&Array.from(v).every(Number.isFinite);}
  function uint(v){return Number.isSafeInteger(v)&&v>=0&&v<=4294967295;}
  function freeze(v){if(object(v)||Array.isArray(v)){Object.values(v).forEach(freeze);Object.freeze(v);}return v;}
  function targetKey(t){return JSON.stringify([t.contextId,t.layerUid,Object.prototype.hasOwnProperty.call(t,'strokeId'),t.strokeId]);}
  function authoredKey(v,dimension){
    if(!exact(v,['frame','v'],['hold','curvePoints','hIn','hOut','lockTo','color'])||!Number.isFinite(v.frame)||!vector(v.v,dimension))return false;
    if('lockTo'in v&&v.lockTo!==null&&!['in','out','layer'].includes(v.lockTo))return false;
    if('hold'in v&&typeof v.hold!=='boolean')return false;
    if('color'in v&&!(typeof v.color==='string'&&/^#(?:[0-9a-f]{6}|[0-9a-f]{8})$/i.test(v.color)))return false;
    if(['hIn','hOut'].some(function(k){return k in v&&!vector(v[k],2);}))return false;
    if('curvePoints'in v&&v.curvePoints!==null){
      if(!Array.isArray(v.curvePoints))return false;
      var previous=-Infinity;
      for(var point of v.curvePoints){if(!exact(point,['x','y'],['tx','ty'])||!Object.values(point).every(Number.isFinite)||point.x<=previous)return false;previous=point.x;}
      if(v.curvePoints.length>=2&&(v.curvePoints[0].x!==0||previous!==1))return false;
    }
    return true;
  }
  function page(q,v){
    if(!exact(v,['instanceId','documentId','atRevision','documentSnapshotId','kind','target','property','dimension','trackPresent','items','nextOffset']))throw Error('Malformed native key page.');
    if(new TextEncoder().encode(JSON.stringify(v)).length>3072)throw Error('Native key page exceeds its bound.');
    var t=View.normalizeTarget(v.target);
    if(['instanceId','documentId','atRevision','documentSnapshotId'].some(function(k){return v[k]!==q[k];})||v.kind!=='authoredKeys'||!t||targetKey(t)!==targetKey(q.view.target)||v.property!==q.view.property)throw Error('Foreign native key page.');
    if(!Number.isInteger(v.dimension)||v.dimension<1||v.dimension>4||typeof v.trackPresent!=='boolean'||!Array.isArray(v.items)||v.items.length>8||!v.items.every(function(k){return authoredKey(k,v.dimension);}))throw Error('Malformed authored keys.');
    if(!v.trackPresent&&(v.items.length||v.nextOffset!==null))throw Error('Missing native track has keys.');
    if(v.nextOffset!==null&&(!uint(v.nextOffset)||v.items.length!==8||v.nextOffset!==q.view.offset+v.items.length||v.nextOffset<=q.view.offset))throw Error('Invalid native key continuation.');
    return v;
  }
  function create(container,ports){
    if(!View||!container||!ports||!ports.document||typeof ports.readContext!=='function'||typeof ports.readProperty!=='function')throw TypeError('Native key inspector ports unavailable');
    var doc=ports.document,serial=0,retired=false,accepted=null,busy=false,selected=new Set(),selectionEpoch=0,notifying=false,checks=[],bindings=[],rowBindings=[],actionNodes=[];
    var element=make('section',''),title=make('div',''),status=make('div',''),rows=make('div',''),toolbar=make('div','');
    element.className='native-motion-property-keys';element.hidden=true;element.setAttribute('aria-label','Authored property keys');
    status.setAttribute('role','status');toolbar.setAttribute('role','toolbar');
    element.appendChild(title);element.appendChild(status);element.appendChild(rows);element.appendChild(toolbar);container.appendChild(element);
    function make(tag,label){var n=doc.createElement(tag);n.textContent=label;return n;}
    function listen(node,type,fn,list){node.addEventListener(type,fn);(list||bindings).push([node,type,fn]);}
    function unbind(list){list.forEach(function(b){b[0].removeEventListener(b[1],b[2]);});list.length=0;}
    function mounted(){return !retired&&element.parentNode===container&&(!('isConnected'in container)||container.isConnected);}
    function current(value,ticket){try{var c=ports.readContext();return mounted()&&ticket===serial&&View.isCurrentContext(value.token,c)&&c.frame===value.frame;}catch(_){return false;}}
    function ownerCurrent(value,ticket){try{var c=ports.readContext(),p=c&&c.pin;return mounted()&&ticket===serial&&View.captureContext(c)&&c.frame===value.frame&&['instanceId','documentId','lifecycleGeneration'].every(function(k){return p[k]===value.token.pin[k];});}catch(_){return false;}}
    function timelineChanged(reason){
      if(notifying||typeof ports.keyTimelineChanged!=='function')return;
      notifying=true;try{ports.keyTimelineChanged(reason);}catch(_){}finally{notifying=false;}
    }
    function clearRows(){unbind(rowBindings);checks=[];rows.replaceChildren();}
    function controls(){var enable=!!accepted&&!busy&&current(accepted,serial)&&typeof ports.editPropertyTrack==='function';actionNodes.forEach(function(n){n.disabled=!enable||!selected.size;});if(percent)percent.disabled=!enable;rowBindings.forEach(function(b){b[0].disabled=!enable;});}
    function reset(message,hide){++serial;accepted=null;selected.clear();busy=false;clearRows();element.hidden=!!hide;status.textContent=message||'';controls();timelineChanged('reset');}
    function refuse(message){reset(message,false);return false;}
    function receipt(value){return exact(value,['applied','historyEntriesAdded'])&&typeof value.applied==='boolean'&&value.historyEntriesAdded===(value.applied?1:0);}
    async function apply(action){
      var value=accepted,ticket=serial,writer=ports.editPropertyTrack;
      if(busy||!value||!current(value,ticket)||typeof writer!=='function'||!selected.size)return refuse('Native key action is unavailable or stale.');
      var addresses=value.items.filter(function(k){return selected.has(k.frame);}).map(function(k){return {target:value.target,property:value.property,frame:k.frame};}),selections=addresses;
      if(!addresses.length||addresses.length>MAX_SELECTED)return refuse('Select at least 1 native key.');
      if(addresses.length>MAX_ADDRESSES){
        var runs=[],open=null;
        value.items.slice().sort(function(a,b){return a.frame-b.frame;}).forEach(function(k){if(!selected.has(k.frame)){open=null;return;}if(open)open[1]=k.frame;else{open=[k.frame,k.frame];runs.push(open);}});
        selections=[{target:value.target,property:value.property,ranges:runs}];
      }
      var payload=freeze({command:'object.property.track.edit',selections:selections,action:action});
      busy=true;controls();status.textContent='Waiting for native key edit…';timelineChanged('busy');
      try{
        // Queue entry suppresses presentedSession while pending. Binding guards
        // owner/frame/selection there; this predicate owns local UI lifetime.
        var result=await writer(payload,value.token.pin,function(){return mounted()&&ticket===serial&&accepted===value&&selected.size===addresses.length&&addresses.every(function(k){return selected.has(k.frame);});});
        if(!receipt(result))throw Error('Malformed native key receipt.');
        if(!ownerCurrent(value,ticket)){if(ticket===serial&&!retired)return refuse('Native key view became stale; selections cleared.');return false;}
        reset(result.applied?'Native key edit accepted. Select the property again to read its keys.':'Native key edit made no change. Select the property again to read its keys.',false);
        if(typeof ports.refresh==='function'){try{await ports.refresh();}catch(_){if(!retired&&serial===ticket+1)status.textContent='Native key receipt accepted; native refresh unavailable. Select the property again.';}}
        return true;
      }catch(error){
        if(ticket!==serial||retired)return false;
        return refuse('Native key edit refused: '+String(error&&error.message||error));
      }
    }
    function button(label,action){var n=make('button',label);n.type='button';listen(n,'click',function(){return apply(action);});toolbar.appendChild(n);actionNodes.push(n);return n;}
    [['Linear','linear'],['Ease','ease'],['Ease In','easeIn'],['Ease Out','easeOut'],['Hold','hold']].forEach(function(pair){button(pair[0],{kind:'preset',preset:pair[1]});});
    var percent=make('input','');percent.type='number';percent.step='any';percent.className='pi scrub motion-val motion-key-influence';percent.dataset.step='1';percent.dataset.nativeScrub='commit';percent.placeholder='%';percent.min='0';percent.max='100';percent.title='Key influence percent';percent.setAttribute('aria-label','Key influence percent');toolbar.appendChild(percent);
    // #2983, baseline buildKeyEaseBox: the field takes the clamped value at once; the native owner clamps the raw value it receives.
    function commitInfluence(side){var raw=String(percent.value),number=Number(raw);if(!raw.trim()||!Number.isFinite(number)){status.textContent='Enter a finite influence percentage.';return false;}
      influenceSide=side;percent.value=String(Math.min(100,Math.max(0,number)));
      return apply({kind:'influence',side:side,percent:number});}
    function influence(side,label){var n=make('button',label);n.type='button';listen(n,'click',function(){return commitInfluence(side);});toolbar.appendChild(n);actionNodes.push(n);}
    // Baseline applies the box on its change (Enter, blur, scrub release). One shared field: it applies to the side last chosen with a
    // button. data-native-scrub="commit" (as the key ease box): ui.js takes no legacy checkpoint and fires ONE change at release, then
    // puts the start text back, so the clamped value is shown again after it. A release on the start value writes nothing.
    var influenceStart=null;
    function markInfluenceStart(){influenceStart=String(percent.value);}
    listen(percent,'pointerdown',markInfluenceStart);listen(percent,'focus',markInfluenceStart);
    function onInfluenceChange(){
      if(!influenceSide){status.textContent='Choose Incoming or Outgoing influence first.';return false;}
      var start=influenceStart,number=Number(percent.value);
      if(start!==null&&start.trim()&&Number.isFinite(number)&&Math.min(100,Math.max(0,number))===Number(start)){percent.value=start;return false;}
      var result=commitInfluence(influenceSide),shown=String(percent.value);influenceStart=shown;
      setTimeout(function(){if(!retired&&start!==null&&percent.value===start&&start!==shown)percent.value=shown;},0);
      return result;
    }
    listen(percent,'change',onInfluenceChange);
    // After a read, the field shows the stored influence of the selected keys on the side last applied (baseline easeInPercent/
    // easeOutPercent), so it never keeps an out-of-range draft nor empties when the key edit's own refresh reads the keys again.
    var influenceSide=null,MARGIN=0.02;
    function edgePercent(k,side){var pts=k&&k.curvePoints;if(!Array.isArray(pts)||pts.length<2)return null;var p=pts[side==='out'?1:pts.length-2];
      var amount=((side==='out'?p.x:1-p.x)-MARGIN)/(0.5-2*MARGIN);return Math.round(Math.max(0,Math.min(1,amount))*100);}
    function showInfluence(){
      var value=accepted;if(!value||!influenceSide||!selected.size||!percent)return;
      var keys=value.items.slice().sort(function(a,b){return a.frame-b.frame;}),found=keys.map(function(k,i){if(!selected.has(k.frame))return undefined;
        return influenceSide==='out'?(i<keys.length-1?edgePercent(k,'out'):null):(i>0?edgePercent(keys[i-1],'in'):null);}).filter(function(v){return v!==undefined&&v!==null;});
      if(found.length&&found.every(function(v){return v===found[0];}))percent.value=String(found[0]);
    }
    influence('in','Incoming influence');influence('out','Outgoing influence');button('Subdivide',{kind:'subdivide'});
    // D37: the baseline per-key "Lock keyframes on:" menu. Items read the selected keys' native lockTo; a pick is one track edit that
    // is refused when the view, the read or the selection changed after the menu opened.
    var lockButton=make('button',LockMenu?LockMenu.title({SM:{t:ports.translate}})+'…':'Lock keys…');lockButton.type='button';
    listen(lockButton,'click',function(){var box=lockButton.getBoundingClientRect?lockButton.getBoundingClientRect():null;return openLockMenu(box?box.left:0,box?box.bottom+2:0);});
    toolbar.appendChild(lockButton);actionNodes.push(lockButton);
    function openLockMenu(x,y){
      var value=accepted,ticket=serial,epoch=selectionEpoch,show=ports.showContextMenu;
      if(busy||!value||!current(value,ticket)||!selected.size||typeof ports.editPropertyTrack!=='function'||typeof show!=='function'||!LockMenu){status.textContent='Native key lock is unavailable or stale.';return false;}
      var frames=Array.from(selected),keys=value.items.filter(function(k){return selected.has(k.frame);});
      if(!keys.length||keys.length!==frames.length)return refuse('Native key selection is stale.');
      function active(mode){return keys.every(function(k){return k.lockTo===mode;});}
      show(x,y,LockMenu.items({SM:{t:ports.translate}},active,function(next){
        if(busy||accepted!==value||serial!==ticket||selectionEpoch!==epoch||!current(value,ticket)){status.textContent='Native key selection changed; open the lock menu again.';return false;}
        return apply({kind:'lockTo',mode:next});
      }));return true;
    }
    var cancelButton=make('button','Cancel key read');cancelButton.type='button';listen(cancelButton,'click',cancel);toolbar.appendChild(cancelButton);
    function render(value,ticket){
      clearRows();
      value.items.forEach(function(k){
        var label=make('label',''),check=make('input',''),text=make('span','Frame '+String(k.frame+1)+' · '+JSON.stringify(k.v)+(k.hold===true?' · Hold':''));
        check.type='checkbox';check.setAttribute('aria-label','Select key at frame '+String(k.frame+1));
        listen(check,'change',function(){
          if(accepted!==value||!current(value,ticket)||busy||typeof ports.editPropertyTrack!=='function'){check.checked=false;return refuse('Native key selection is unavailable or stale.');}
          var proposed=Array.from(selected);if(check.checked&&!selected.has(k.frame))proposed.push(k.frame);else proposed=proposed.filter(function(frame){return frame!==k.frame;});
          if(proposed.length>MAX_SELECTED||!acceptSelection(proposed)){check.checked=selected.has(k.frame);status.textContent='Select at most '+MAX_SELECTED+' current native keys across open tracks.';return;}
          if(check.checked)selected.add(k.frame);else selected.delete(k.frame);
          selectionEpoch++;status.textContent=selected.size+' native key(s) selected.';controls();timelineChanged('selection');
          showInfluence();
        },rowBindings);
        listen(label,'contextmenu',function(event){if(!selected.has(k.frame)||typeof ports.showContextMenu!=='function')return;if(event.preventDefault)event.preventDefault();openLockMenu((event.clientX||0)+8,(event.clientY||0)+8);},rowBindings);
        checks.push({frame:k.frame,node:check});label.appendChild(check);label.appendChild(text);rows.appendChild(label);
      });
      status.textContent=!value.trackPresent?'No authored track.':!value.items.length?'Authored track is empty.':typeof ports.editPropertyTrack!=='function'?'Authored keys are read-only; native track editor unavailable.':value.items.length+' authored key(s). Select up to 32.';
      controls();
    }
    async function open(input,property){
      reset('',false);var ticket=serial,target=View.normalizeTarget(input),context,token;
      try{context=ports.readContext();token=View.captureContext(context);}catch(_){}
      if(!target||typeof property!=='string'||!property||!token)return refuse('Native key read is unavailable.');
      var value={token:token,frame:context.frame,target:target,property:property,items:[],trackPresent:null,dimension:null};
      title.textContent=property+' · '+(target.strokeId===undefined?target.layerUid:target.strokeId);status.textContent='Reading native authored keys…';
      var offset=0,previous=-Infinity;
      try{
        for(;;){
          if(!current(value,ticket))throw Error('Stale native key read.');
          var q=freeze({instanceId:token.pin.instanceId,documentId:token.pin.documentId,atRevision:token.pin.contentRevision,documentSnapshotId:token.pin.documentSnapshotId,view:{kind:'authoredKeys',target:target,property:property,offset:offset,limit:8}});
          if(new TextEncoder().encode(JSON.stringify(q)).length>4096)throw Error('Native key selector exceeds its bound.');
          var result=await ports.readProperty(q);
          if(!current(value,ticket))throw Error('Stale native key read.');
          page(q,result);
          if(value.dimension!==null&&(value.dimension!==result.dimension||value.trackPresent!==result.trackPresent))throw Error('Inconsistent native key pages.');
          value.dimension=result.dimension;value.trackPresent=result.trackPresent;
          for(var k of result.items){if(k.frame<=previous)throw Error('Duplicate or unordered authored frame.');previous=k.frame;value.items.push(freeze(JSON.parse(JSON.stringify(k))));}
          if(result.nextOffset===null)break;
          offset=result.nextOffset;
          await new Promise(function(resolve){setTimeout(resolve,0);});
          if(!current(value,ticket))throw Error('Stale native key read.');
        }
        if(!current(value,ticket))throw Error('Stale native key read.');
        accepted=value;render(value,ticket);timelineChanged('read');return true;
      }catch(error){if(ticket!==serial||retired)return false;return refuse('Native key read refused: '+String(error&&error.message||error));}
    }
    function acceptSelection(frames){try{return typeof ports.acceptKeySelection!=='function'||ports.acceptKeySelection(frames)===true;}catch(_){return false;}}
    function readKeyTimeline(){
      try{
        var value=accepted,ticket=serial,epoch=selectionEpoch;
        if(retired||busy||!value||!current(value,ticket))return null;
        function isCurrent(){return accepted===value&&selectionEpoch===epoch&&!busy&&current(value,ticket);}
        function proposedFrames(frames){
          if(!isCurrent()||typeof ports.editPropertyTrack!=='function'||!Array.isArray(frames)||frames.length>MAX_SELECTED)return null;
          var values=Array.from(frames),seen=new Set(),available=new Set(value.items.map(function(k){return k.frame;}));
          if(!values.every(function(frame){if(!Number.isFinite(frame)||!available.has(frame)||seen.has(frame))return false;seen.add(frame);return true;}))return null;
          return acceptSelection(values)&&isCurrent()?values:null;
        }
        function canSelectFrames(frames){try{return proposedFrames(frames)!==null;}catch(_){return false;}}
        function selectFrames(frames){
          try{
            var values=proposedFrames(frames);if(values===null)return false;
            var seen=new Set(values);
            if(selected.size===seen.size&&Array.from(selected).every(function(frame){return seen.has(frame);}))return true;
            selected.clear();values.forEach(function(frame){selected.add(frame);});selectionEpoch++;
            checks.forEach(function(check){check.node.checked=selected.has(check.frame);});
            status.textContent=selected.size+' native key(s) selected.';controls();timelineChanged('selection');
            showInfluence();return true;
          }catch(_){return false;}
        }
        var projection={pin:Object.assign({},value.token.pin),frame:value.frame,viewGeneration:value.token.viewGeneration,
          target:Object.assign({},value.target),property:value.property,items:value.items.map(function(k){var item={frame:k.frame,selected:selected.has(k.frame)};if(k.hold===true)item.hold=true;if(k.lockTo)item.lockTo=k.lockTo;if(k.color)item.color=k.color;if(Array.isArray(k.v))item.v=k.v.slice();['hIn','hOut'].forEach(function(h){if(Array.isArray(k[h])&&(k[h][0]||k[h][1]))item[h]=k[h].slice();});if(Array.isArray(k.curvePoints)&&k.curvePoints.length)item.curvePoints=JSON.parse(JSON.stringify(k.curvePoints));return item;})};
        Object.defineProperties(projection,{isCurrent:{value:isCurrent},selectFrames:{value:selectFrames},canSelectFrames:{value:canSelectFrames}});
        return freeze(projection);
      }catch(_){return null;}
    }
    function captureSelectedKeys(){
      try{
        if(retired||busy||!mounted())return null;
        var context=ports.readContext(),token=View.captureContext(context);
        if(!token)return null;
        if(selected.size&&(!accepted||!current(accepted,serial)))return null;
        var keys=selected.size?accepted.items.filter(function(k){return selected.has(k.frame);}).map(function(k){
          return {target:{kind:'property',target:accepted.target,property:accepted.property},frame:k.frame};}):[];
        if(keys.length!==selected.size)return null;
        var capturedSerial=serial,capturedEpoch=selectionEpoch,capturedAccepted=accepted,capturedFrames=JSON.stringify(Array.from(selected)),value={pin:Object.assign({},token.pin),frame:context.frame,viewGeneration:context.viewGeneration,keys:keys};
        Object.defineProperty(value,'isCurrent',{value:function(){return mounted()&&!retired&&!busy&&serial===capturedSerial&&JSON.stringify(Array.from(selected))===capturedFrames;}});
        // A local selection proof only. A queued writer must independently prove its own captured presentation.
        Object.defineProperty(value,'isSelectionCurrent',{value:function(lease){try{
          var now=ports.readContext(lease),p=now&&now.pin;
          return mounted()&&!retired&&!busy&&serial===capturedSerial&&accepted===capturedAccepted&&selectionEpoch===capturedEpoch&&
            JSON.stringify(Array.from(selected))===capturedFrames&&now&&now.frame===value.frame&&now.viewGeneration===value.viewGeneration&&p&&
            ['instanceId','documentId','lifecycleGeneration','contentRevision','documentSnapshotId'].every(function(k){return p[k]===token.pin[k];});
        }catch(_){return false;}}});
        return freeze(value);
      }catch(_){return null;}
    }
    // #2524: a local, port-free proof of the selection a queued batch edit was built from.
    function selectionKey(){return retired||!accepted?null:[serial,selectionEpoch,Array.from(selected).sort(function(a,b){return a-b;})];}
    function cancel(){reset('Native key read cancelled.',false);return true;}
    controls();
    return Object.freeze({element:element,open:open,readKeyTimeline:readKeyTimeline,selectionKey:selectionKey,captureSelectedKeys:captureSelectedKeys,clear:function(){reset('',true);},cancel:cancel,dispose:function(){if(retired)return;reset('',true);retired=true;unbind(bindings);if(element.parentNode===container)container.removeChild(element);timelineChanged('dispose');}});
  }
  return Object.freeze({create:create});
}));
