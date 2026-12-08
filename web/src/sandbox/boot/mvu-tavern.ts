// mvu-tavern.ts — MVU 变量视图、JSR v4.13.0 事件总线与酒馆 API（从 boot-script.ts 拆出）
// 源函数 SHA-256 短哈希校验点保留在注释中(6ccd4bda787e 见 mvu/unwrap.ts 与 boot.test.ts)。
import { IFRAME_EVENTS, TAVERN_EVENTS } from '../../utils/tavernRuntimeTypes';
import { MVU_INLINE_ENGINE_JS } from '../mvu-inline-engine';
import { TAVERN_COMPAT_SHIM_JS } from '../tavern-compat-shim';

const EXTRA_TAVERN_KEYS = Object.keys(TAVERN_EVENTS).filter((k) => k !== 'MESSAGE_SWIPED');
const TAVERN_OVERRIDES: Record<string, string> = {};
for (const [k, v] of Object.entries(TAVERN_EVENTS)) {
  if (k !== 'MESSAGE_SWIPED' && v !== k.toLowerCase()) TAVERN_OVERRIDES[k] = v;
}

export const MVU_TAVERN_SCRIPT = `// 6ccd4bda787e
const __kdUnwrap=function(v){
  if(Array.isArray(v)){
    if(v.length===2&&typeof v[1]==='string')return v[0];
    return v.map(__kdUnwrap);
  }
  if(v&&typeof v==='object'){const o={};for(const k of Object.keys(v))o[k]=__kdUnwrap(v[k]);return o;}
  return v;
};
let __kdVarsBare=false;
const __kdStatView=()=>__kdVarsBare?structuredClone(variables.stat_data||{}):__kdUnwrap(structuredClone(variables.stat_data||{}));
const __kdBootStatKeys=(function(){
  try{
    const s=variables&&variables.stat_data;
    return (s&&typeof s==='object'&&!Array.isArray(s))?Object.keys(s):[];
  }catch(_e){return [];}
})();
const __kdPushVars=function(){
  try{
    const raw=variables;
    const stat=(raw&&typeof raw.stat_data==='object'&&raw.stat_data!==null)?raw.stat_data:raw;
    if(__kdBootStatKeys.length>0){
      if(!stat||typeof stat!=='object'||Array.isArray(stat))return;
      for(let i=0;i<__kdBootStatKeys.length;i++){
        if(!(__kdBootStatKeys[i] in stat))return;
      }
      if(Object.keys(stat).length===0)return;
    }
    const disp=(raw&&typeof raw.display_data==='object'&&raw.display_data!==null)?raw.display_data:stat;
    const bareStat=__kdVarsBare?structuredClone(stat):__kdUnwrap(structuredClone(stat));
    const delta=(raw&&typeof raw.delta_data==='object'&&raw.delta_data!==null)?structuredClone(raw.delta_data):{};
    const schema=(raw&&typeof raw.schema==='object'&&raw.schema!==null)?structuredClone(raw.schema):{type:'object',properties:{}};
    const books=(raw&&typeof raw.initialized_lorebooks==='object'&&raw.initialized_lorebooks!==null)?structuredClone(raw.initialized_lorebooks):{};
    send('mvu-replace',{data:{stat_data:bareStat,display_data:structuredClone(disp),delta_data:delta,schema:schema,initialized_lorebooks:books}});
  }catch(e){
    try{warn('变量写回上送失败: '+(e&&e.message?e.message:e));}catch(_e){}
  }
};
const __kdEventBus=new Map();
const __kdFireEvent=function(ev,args){
  const list=__kdEventBus.get(String(ev));
  if(!list||list.length===0)return Promise.resolve();
  const arr=Array.isArray(args)?args:(args===undefined?[]:[args]);
  const snap=list.slice();
  const ps=[];
  for(let i=0;i<snap.length;i++){
    const rec=snap[i];
    if(rec.once)eventRemoveListener(ev,rec.fn);
    ps.push(Promise.resolve().then(function(){return rec.fn.apply(null,arr);}).catch(function(e){warn('事件回调出错: '+(e&&e.message?e.message:e));}));
  }
  return Promise.all(ps).then(function(){});
};
const __kdFireEventSync=function(ev,args){
  const list=__kdEventBus.get(String(ev));
  if(!list||list.length===0)return;
  const arr=Array.isArray(args)?args:(args===undefined?[]:[args]);
  const snap=list.slice();
  for(let i=0;i<snap.length;i++){
    const rec=snap[i];
    if(rec.once)eventRemoveListener(ev,rec.fn);
    try{rec.fn.apply(null,arr);}catch(e){warn('事件回调出错: '+(e&&e.message?e.message:e));}
  }
};
const eventRemoveListener=function(ev,cb){
  const l=__kdEventBus.get(String(ev));if(!l)return;
  for(let i=l.length-1;i>=0;i--){if(l[i].fn===cb)l.splice(i,1);}
  if(l.length===0)__kdEventBus.delete(String(ev));
};
const eventOff=eventRemoveListener;
const __kdAddEv=function(ev,cb,first,once){
  if(typeof cb!=='function'){const noop=function(){};noop.stop=noop;return noop;}
  const k=String(ev);
  let l=__kdEventBus.get(k);if(!l){l=[];__kdEventBus.set(k,l);}
  for(let i=l.length-1;i>=0;i--){if(l[i].fn===cb)l.splice(i,1);}
  const rec={fn:cb,once:!!once};
  if(first)l.unshift(rec);else l.push(rec);
  const unsub=function(){eventRemoveListener(k,cb);};unsub.stop=unsub;return unsub;
};
const eventOn=function(ev,cb){return __kdAddEv(ev,cb,false,false);};
const eventOnce=function(ev,cb){return __kdAddEv(ev,cb,false,true);};
const eventMakeFirst=function(ev,cb){return __kdAddEv(ev,cb,true,false);};
const eventMakeLast=function(ev,cb){return __kdAddEv(ev,cb,false,false);};
const eventEmit=function(ev,...args){
  try{send('cross-event',{name:String(ev),args:JSON.parse(JSON.stringify(args))});}catch(_e){send('cross-event',{name:String(ev),args:[]});}
  return __kdFireEvent(ev,args);
};
const eventEmitAndWait=function(ev,...args){
  try{send('cross-event',{name:String(ev),args:JSON.parse(JSON.stringify(args)),wait:true});}catch(_e){}
  __kdFireEventSync(ev,args);
  return Promise.resolve();
};
const eventClearEvent=function(ev){__kdEventBus.delete(String(ev));};
const eventClearListener=function(cb){__kdEventBus.forEach(function(_l,ev){eventRemoveListener(ev,cb);});};
const eventClearAll=function(){__kdEventBus.clear();};
globalThis.__kdOnHostCrossEvent=function(name,args){return __kdFireEvent(name,Array.isArray(args)?args:(args===undefined?[]:[args]));};
try{if(typeof addEventListener==='function')addEventListener('pagehide',eventClearAll);}catch(_e){}
${MVU_INLINE_ENGINE_JS}
const __kdMvuEvents=__kdMeEvents;
const __kdGetMvuData=(opts)=>{
  if(opts&&opts.type==='message'){
    const m=__kdResolveMsgVar(opts.message_id);
    if(m){
      const sw=typeof m.swipe_id==='number'?m.swipe_id:0;
      const md=(Array.isArray(m.swipes_data)&&__kdIsPlainObject(m.swipes_data[sw]))?m.swipes_data[sw]:(__kdIsPlainObject(m.data)?m.data:null);
      if(md&&__kdIsPlainObject(md.stat_data))return __kdMeNormMvu(md);
    }
  }
  return {
    stat_data:__kdStatView(),
    display_data:structuredClone(variables.display_data||{}),
    delta_data:structuredClone(variables.delta_data||{}),
    schema:structuredClone(variables.schema||{type:'object',properties:{}}),
    initialized_lorebooks:structuredClone(variables.initialized_lorebooks||{}),
  };
};
const __kdReplaceMvuData=(data,opts)=>{
  if(!data||typeof data!=='object')return Promise.resolve();
  const before=__kdGetMvuData(opts);
  const next=__kdMeNormMvu(data);
  if(__kdMeSchemas.length>0||__kdMeHasConstraints(next.schema)){
    next.stat_data=__kdMeApplySchemas(next.stat_data,before.stat_data,next.schema);
  }
  if(!__kdIsPlainObject(data.delta_data)||Object.keys(next.delta_data).length===0){
    next.delta_data=__kdMeDelta(before.stat_data,next.stat_data,next.display_data);
  }
  if(opts&&opts.type==='message'){
    const m=__kdResolveMsgVar(opts.message_id);
    if(m){
      const sw=typeof m.swipe_id==='number'?m.swipe_id:0;
      if(!Array.isArray(m.swipes_data))m.swipes_data=[];
      m.swipes_data[sw]=structuredClone(next);
      m.data=structuredClone(next);
    }
  }
  if(!opts||opts.type!=='message'||!(__kdRuntimeSnap&&Array.isArray(__kdRuntimeSnap.messages)&&__kdRuntimeSnap.messages.length)){
    variables.stat_data=next.stat_data;
    variables.display_data=next.display_data;
    variables.delta_data=next.delta_data;
    variables.schema=next.schema;
    variables.initialized_lorebooks=next.initialized_lorebooks;
    __kdVarsBare=true;
    __kdPushVars();
  }
  return __kdFireEvent(__kdMvuEvents.VARIABLE_UPDATE_ENDED,[next,before]);
};
const Mvu=Object.freeze({
  getVariables:__kdGetMvuData,
  getMvuData:__kdGetMvuData,
  waitGlobalInitialized,
  replaceMvuData:__kdReplaceMvuData,
  parseMessage:(text,oldData)=>__kdMeParseMsg(text,oldData,__kdGetMvuData,__kdFireEvent,__kdFireEventSync),
  getMvuVariable:__kdMeGetVar,
  setMvuVariable:(mvuData,path,newValue,opts)=>__kdMeSetVar(mvuData,path,newValue,opts,__kdFireEvent),
  getRecordFromMvuData:__kdMeGetRecord,
  getCurrentMvuData:()=>__kdGetMvuData({type:'message',message_id:globalThis.getCurrentMessageId()}),
  replaceCurrentMvuData:(data)=>__kdReplaceMvuData(data,{type:'message',message_id:globalThis.getCurrentMessageId()}),
  reloadInitVar:async (mvuData)=>{
    const target=mvuData&&typeof mvuData==='object'?mvuData:__kdGetMvuData();
    try{
      const res=await rpc('mvu-reload-initvar');
      if(res&&__kdIsPlainObject(res.stat_data)){
        if(!__kdIsPlainObject(target.stat_data))target.stat_data={};
        __kdMergeArrReplace(target.stat_data,res.stat_data);
        await __kdFireEvent(__kdMvuEvents.VARIABLE_INITIALIZED,[target,0]);
        return true;
      }
    }catch(_e){}
    return false;
  },
  isDuringExtraAnalysis:()=>false,
  events:__kdMvuEvents,
  on:eventOn,
  off:eventOff,
  emit:eventEmit,
});
const __kdScopeStore={preset:{},character:{},script:{},extension:{}};
const __kdMergeArrReplace=function(dst,src){
  if(!__kdIsPlainObject(dst))dst={};
  if(!__kdIsPlainObject(src))return dst;
  for(const k of Object.keys(src)){
    if(FORBIDDEN.has(k))continue;
    const sv=src[k];if(sv===undefined)continue;
    if(Array.isArray(sv))dst[k]=__kdCloneDeep(sv);
    else if(__kdIsPlainObject(sv)&&__kdIsPlainObject(dst[k]))dst[k]=__kdMergeArrReplace(dst[k],sv);
    else if(__kdIsPlainObject(sv))dst[k]=__kdMergeArrReplace({},sv);
    else dst[k]=sv;
  }
  return dst;
};
const __kdResolveMsgVar=function(mid){
  const msgs=(__kdRuntimeSnap&&Array.isArray(__kdRuntimeSnap.messages))?__kdRuntimeSnap.messages:[];
  if(msgs.length===0)return null;
  if(mid===undefined||mid==='latest'){
    for(let i=msgs.length-1;i>=0;i--){if(!msgs[i].is_hidden)return msgs[i];}
    return msgs[msgs.length-1];
  }
  const n=Number(mid);if(!Number.isInteger(n))return null;
  const idx=n<0?msgs.length+n:n;
  return (idx>=0&&idx<msgs.length)?msgs[idx]:null;
};
const getVariables=function(opts){
  const t=(opts&&opts.type)||'chat';
  if(t==='global')return structuredClone(__kdGlobals);
  if(t==='preset')return structuredClone(__kdScopeStore.preset);
  if(t==='character')return structuredClone(__kdScopeStore.character);
  if(t==='script'){const sid=(opts&&opts.script_id)||globalThis.getScriptId();return structuredClone(__kdScopeStore.script[sid]||{});}
  if(t==='extension'){const eid=String((opts&&opts.extension_id)||'default');return structuredClone(__kdScopeStore.extension[eid]||{});}
  if(t==='message'){
    const m=__kdResolveMsgVar(opts&&opts.message_id);
    if(m){const sw=m.swipe_id||0;return structuredClone((Array.isArray(m.swipes_data)&&m.swipes_data[sw])||m.data||{});}
    return {stat_data:__kdStatView(),display_data:structuredClone(variables.display_data),delta_data:{}};
  }
  const extra={};
  for(const k of Object.keys(variables)){if(k!=='stat_data'&&k!=='display_data'&&k!=='delta_data')extra[k]=structuredClone(variables[k]);}
  return Object.assign(extra,{stat_data:__kdStatView(),display_data:structuredClone(variables.display_data),delta_data:{}});
};
const getAllVariables=function(){
  const out={};
  __kdMergeArrReplace(out,__kdGlobals);
  __kdMergeArrReplace(out,__kdScopeStore.preset);
  __kdMergeArrReplace(out,__kdScopeStore.character);
  __kdMergeArrReplace(out,getVariables({type:'chat'}));
  const sid=globalThis.getScriptId();
  if(__kdScopeStore.script[sid])__kdMergeArrReplace(out,__kdScopeStore.script[sid]);
  return out;
};
const replaceVariables=function(vars,opts){
  const t=(opts&&opts.type)||'chat';
  const next=(vars&&typeof vars==='object')?structuredClone(vars):{};
  if(t==='global'){
    for(const k of Object.keys(__kdGlobals))delete __kdGlobals[k];
    Object.assign(__kdGlobals,next);
    rpc('global-save',__kdGlobals).catch(function(){});
  }else if(t==='preset'){__kdScopeStore.preset=next;}
  else if(t==='character'){__kdScopeStore.character=next;}
  else if(t==='script'){__kdScopeStore.script[(opts&&opts.script_id)||globalThis.getScriptId()]=next;}
  else if(t==='extension'){__kdScopeStore.extension[String((opts&&opts.extension_id)||'default')]=next;}
  else if(t==='message'){
    const m=__kdResolveMsgVar(opts&&opts.message_id);
    if(m){const sw=m.swipe_id||0;if(!Array.isArray(m.swipes_data))m.swipes_data=[];m.swipes_data[sw]=next;m.data=next;}
    if(__kdIsPlainObject(next.stat_data)){variables.stat_data=next.stat_data;variables.display_data=__kdIsPlainObject(next.display_data)?next.display_data:next.stat_data;__kdPushVars();}
  }else{
    for(const k of Object.keys(variables))delete variables[k];
    Object.assign(variables,next);
    __kdVarsBare=true;
    __kdPushVars();
  }
  send('vars-sync',{scope:t,variables:next});
};
const insertOrAssignVariables=function(vars,opts){
  const t=(opts&&opts.type)||'chat';
  const patch=__kdIsPlainObject(vars)?vars:{};
  if(t==='chat'){
    if(__kdIsPlainObject(patch.stat_data)){__kdMergeArrReplace(variables.stat_data,patch.stat_data);}
    else{__kdMergeArrReplace(variables.stat_data,patch);__kdMergeArrReplace(variables,patch);}
    __kdPushVars();
    const out=getVariables({type:'chat'});
    send('vars-sync',{scope:'chat',variables:out});
    return out;
  }
  const cur=getVariables(opts);
  const merged=__kdMergeArrReplace(cur,patch);
  replaceVariables(merged,opts);
  return getVariables(opts);
};
const insertVariables=function(vars,opts){
  const defaults=__kdIsPlainObject(vars)?vars:{};
  const cur=getVariables(opts);
  const merged=__kdMergeArrReplace(__kdMergeArrReplace({},defaults),cur);
  replaceVariables(merged,opts);
  return getVariables(opts);
};
const deleteVariable=function(path,opts){
  const cur=getVariables(opts);
  const existed=__kdPathHas(cur,path);
  let occurred=false;
  if(existed){occurred=__kdPathUnset(cur,path);replaceVariables(cur,opts);}
  return {variables:getVariables(opts),delete_occurred:occurred};
};
globalThis.$=$;globalThis.jQuery=$;globalThis._=_;globalThis.z=z;globalThis.registerMvuSchema=registerMvuSchema;
globalThis.Mvu=Mvu;globalThis.getAllVariables=getAllVariables;
globalThis.getVariables=getVariables;globalThis.replaceVariables=replaceVariables;globalThis.insertOrAssignVariables=insertOrAssignVariables;
globalThis.insertVariables=insertVariables;globalThis.deleteVariable=deleteVariable;
globalThis.eventOn=eventOn;globalThis.eventOnce=eventOnce;globalThis.eventOff=eventOff;globalThis.eventRemoveListener=eventRemoveListener;
globalThis.eventMakeFirst=eventMakeFirst;globalThis.eventMakeLast=eventMakeLast;
globalThis.eventEmit=eventEmit;globalThis.eventEmitAndWait=eventEmitAndWait;
globalThis.eventClearEvent=eventClearEvent;globalThis.eventClearListener=eventClearListener;globalThis.eventClearAll=eventClearAll;
globalThis.waitGlobalInitialized=waitGlobalInitialized;globalThis.errorCatched=errorCatched;globalThis.toastr=toastr;
globalThis.__kdScriptId='kedai-script';
globalThis.__kdScriptName='';
globalThis.__kdScriptInfo='';
globalThis.getScriptId=function(){return globalThis.__kdScriptId||'kedai-script';};
globalThis.getScriptName=function(){return globalThis.__kdScriptName||'';};
globalThis.getScriptInfo=function(){return globalThis.__kdScriptInfo||'';};
globalThis.getCurrentMessageId=function(){return (__kdRuntimeSnap&&typeof __kdRuntimeSnap.currentMessageId==='number')?__kdRuntimeSnap.currentMessageId:-1;};
globalThis.getChatMessages=function(id,opts){
  return typeof TavernHelper==='object'&&TavernHelper&&typeof TavernHelper.getChatMessages==='function'
    ? TavernHelper.getChatMessages(id,opts)
    : [];
};
const __kdSubstituteMacros=function(text){
  const raw=typeof text==='string'?text:String(text??'');
  if(!raw||raw.indexOf('{{')===-1)return raw;
  return raw.replace(/\\{\\{\\s*([^}]+?)\\s*\\}\\}/g,function(m,expr){
    const k=String(expr||'').trim();
    const kl=k.toLowerCase();
    if(kl==='lastmessageid')return String(typeof getLastMessageId==='function'?getLastMessageId():-1);
    if(kl==='user'||kl==='user_name')return (typeof __kdStCtxCache==='object'&&__kdStCtxCache&&__kdStCtxCache.name1)||'用户';
    if(kl==='char'||kl==='char_name')return (typeof __kdStCtxCache==='object'&&__kdStCtxCache&&__kdStCtxCache.name2)||'';
    if(kl==='useravatarpath')return (__kdRuntimeSnap&&__kdRuntimeSnap.userAvatarPath)||'';
    if(kl==='charavatarpath')return (__kdRuntimeSnap&&__kdRuntimeSnap.charAvatarPath)||'';
    if(kl.startsWith('getvar::')){
      const path=k.slice(8).trim();
      const v=_.get(__kdStatView(),path);
      return v===undefined||v===null?'':(typeof v==='object'?JSON.stringify(v):String(v));
    }
    if(kl.startsWith('getglobalvar::')){
      const path=k.slice(14).trim();
      const v=_.get(__kdGlobals,path);
      return v===undefined||v===null?'':(typeof v==='object'?JSON.stringify(v):String(v));
    }
    const vm=/^(get|format)_(message|chat|character|preset|global|script)_variable::([\\s\\S]+)$/i.exec(k);
    if(vm){
      const v=_.get(getVariables({type:vm[2].toLowerCase()}),vm[3].trim());
      return v===undefined||v===null?'':(typeof v==='object'?JSON.stringify(v,null,vm[1].toLowerCase()==='format'?2:0):String(v));
    }
    return m;
  });
};
globalThis.substitudeMacros=__kdSubstituteMacros;
globalThis.substituteMacros=__kdSubstituteMacros;
const Dom=Object.freeze({setText:(selector,text)=>rpc('setText',selector,text),setHtml:(selector,html)=>rpc('setHtml',selector,html),setAttribute:(selector,name,value)=>rpc('setAttribute',selector,name,value)});
const fetch=undefined,XMLHttpRequest=undefined,WebSocket=undefined,EventSource=undefined,indexedDB=undefined,caches=undefined,localStorage=__kdMemoryStorage,sessionStorage=__kdSessionStorage;
const tavern_events=(function(){
  const o={MESSAGE_SWIPED:'message_swiped'};
  const ks=${JSON.stringify(EXTRA_TAVERN_KEYS.join(','))}.split(','),ov=${JSON.stringify(TAVERN_OVERRIDES)};
  for(let i=0;i<ks.length;i++){const k=ks[i];o[k]=ov[k]||k.toLowerCase();}
  return Object.freeze(o);
})();
const iframe_events=Object.freeze(${JSON.stringify(IFRAME_EVENTS)});
const __kdAudioDefaults={bgm:{enabled:true,mode:'repeat_all',muted:false,volume:50},ambient:{enabled:true,mode:'play_one_and_stop',muted:false,volume:50}};
const __kdAudioEmpty=function(){return {src:'',title:'',playing:false,progress:0};};
const __kdAudioCache={list:{bgm:[],ambient:[]},settings:{bgm:__kdAudioDefaults.bgm,ambient:__kdAudioDefaults.ambient},current:{bgm:__kdAudioEmpty(),ambient:__kdAudioEmpty()}};
rpc('audio-snapshot').then(function(v){
  if(!v||typeof v!=='object')return;
  const L=v.list||{},S=v.settings||{},C=v.current||{};
  __kdAudioCache.list={bgm:Array.isArray(L.bgm)?L.bgm:[],ambient:Array.isArray(L.ambient)?L.ambient:[]};
  __kdAudioCache.settings={
    bgm:S.bgm&&typeof S.bgm==='object'?Object.assign({},__kdAudioDefaults.bgm,S.bgm):__kdAudioDefaults.bgm,
    ambient:S.ambient&&typeof S.ambient==='object'?Object.assign({},__kdAudioDefaults.ambient,S.ambient):__kdAudioDefaults.ambient
  };
  __kdAudioCache.current={
    bgm:C.bgm&&typeof C.bgm==='object'?C.bgm:__kdAudioEmpty(),
    ambient:C.ambient&&typeof C.ambient==='object'?C.ambient:__kdAudioEmpty()
  };
}).catch(function(){});
${TAVERN_COMPAT_SHIM_JS}
const __kdSyncChatMessages=function(range,opts){
  const msgs=__kdRuntimeSnap.messages;
  if(!msgs||msgs.length===0)return [];
  const o=opts&&typeof opts==='object'?opts:{};
  const max=msgs.length-1;
  const clamp=function(v){const r=v<0?max+v+1:v;return r<0?0:(r>max?max:r);};
  let start=0,end=max;
  if(typeof range==='number'){if(!Number.isInteger(range))return [];start=end=clamp(range);}
  else{
    const s=__kdSubstituteMacros(String(range==null?'0-{{lastMessageId}}':range)).trim();
    if(s.toLowerCase()==='all'){start=0;end=max;}
    else if(s.toLowerCase()==='latest'){start=end=max;}
    else if(/^-?\\d+$/.test(s)){start=end=clamp(Number(s));}
    else{const m=/^(-?\\d+)\\s*-\\s*(-?\\d+)$/.exec(s);if(!m)return [];const a=clamp(Number(m[1])),b=clamp(Number(m[2]));start=Math.min(a,b);end=Math.max(a,b);}
  }
  const out=[];
  for(let i=start;i<=end;i++){
    const m=msgs[i];if(!m)continue;
    if(o.role&&o.role!=='all'&&m.role!==o.role)continue;
    const hid=Boolean(m.is_hidden||m.role==='system');
    if(o.hide_state==='hidden'&&!hid)continue;
    if(o.hide_state==='unhidden'&&hid)continue;
    const sw=typeof m.swipe_id==='number'?m.swipe_id:0;
    const sws=Array.isArray(m.swipes)&&m.swipes.length?m.swipes.slice():[String(m.message??'')];
    const swd=Array.isArray(m.swipes_data)?structuredClone(m.swipes_data):sws.map(()=>({}));
    const swi=Array.isArray(m.swipes_info)?structuredClone(m.swipes_info):sws.map(()=>({}));
    if(o.include_swipes===true){out.push({message_id:i,name:m.name||'',role:m.role,is_hidden:hid,swipe_id:sw,swipes:sws,swipes_data:swd,swipes_info:swi});}
    else{out.push({message_id:i,name:m.name||'',role:m.role,is_hidden:hid,message:String(m.message??''),data:structuredClone(m.data||{}),extra:structuredClone(m.extra||{}),swipe_id:sw,swipes:sws,swipes_data:swd});}
  }
  return out;
};
const __kdPosN2S={0:'before_character_definition',1:'after_character_definition',2:'before_author_note',3:'after_author_note',4:'at_depth',5:'before_example_messages',6:'after_example_messages',7:'outlet'};
const __kdToV3WbEntry=function(e,idx){
  const rs=e&&typeof e.strategy==='object'?e.strategy:null;
  const rp=e&&typeof e.position==='object'?e.position:null;
  const ks=Array.isArray(rs&&rs.keys)?rs.keys:(Array.isArray(e.keys)?e.keys:(Array.isArray(e.key)?e.key:[]));
  const sks=Array.isArray(rs&&rs.keys_secondary&&rs.keys_secondary.keys)?rs.keys_secondary.keys:(Array.isArray(e.keys_secondary)?e.keys_secondary:(Array.isArray(e.keysecondary)?e.keysecondary:[]));
  return {
    uid:Number.isInteger(Number(e.uid))?Number(e.uid):(idx||0),
    name:typeof e.name==='string'&&e.name?e.name:String(e.comment||''),
    enabled:typeof e.enabled==='boolean'?e.enabled:(e.disable!==true),
    strategy:{type:(rs&&rs.type)||(e.constant?'constant':'selective'),keys:ks.map(function(k){return __kdParseRegexStr(k)||String(k);}),keys_secondary:{logic:(rs&&rs.keys_secondary&&rs.keys_secondary.logic)||'and_any',keys:sks.map(function(k){return __kdParseRegexStr(k)||String(k);})},scan_depth:(rs&&rs.scan_depth)||'same_as_global'},
    position:{type:(rp&&rp.type)||__kdPosN2S[Number(e.position||0)]||'before_character_definition',role:(rp&&rp.role)||'system',depth:Number((rp?rp.depth:e.depth)??4),order:Number((rp?rp.order:e.order)??100)},
    content:String(e.content||''),
    probability:typeof e.probability==='number'?e.probability:100,
    recursion:{prevent_incoming:Boolean(e.recursion&&e.recursion.prevent_incoming),prevent_outgoing:Boolean(e.recursion&&e.recursion.prevent_outgoing),delay_until:(e.recursion&&e.recursion.delay_until)||null},
    effect:{sticky:(e.effect&&e.effect.sticky)||null,cooldown:(e.effect&&e.effect.cooldown)||null,delay:(e.effect&&e.effect.delay)||null},
  };
};
const TavernHelper=Object.freeze({
  playAudio:function(type,audio){send('audio',{op:'playAudio',args:[type,audio&&typeof audio==='object'?audio:null]});},
  pauseAudio:function(type){send('audio',{op:'pauseAudio',args:[type]});},
  getAudioList:function(type){const t=type==='ambient'?'ambient':'bgm';return (__kdAudioCache.list[t]||[]).map(function(x){return {title:(x&&x.title)||'',url:(x&&x.url)||''};});},
  replaceAudioList:function(type,audioList){send('audio',{op:'replaceAudioList',args:[type,Array.isArray(audioList)?audioList:[]]});},
  appendAudioList:function(type,audioList){send('audio',{op:'appendAudioList',args:[type,Array.isArray(audioList)?audioList:[]]});},
  getAudioSettings:function(type){const t=type==='ambient'?'ambient':'bgm';return Object.assign({},__kdAudioCache.settings[t]||__kdAudioDefaults[t]);},
  setAudioSettings:function(type,settings){send('audio',{op:'setAudioSettings',args:[type,settings&&typeof settings==='object'?settings:{}]});},
  getCurrentAudio:function(type){const t=type==='ambient'?'ambient':'bgm';const c=__kdAudioCache.current[t]||__kdAudioEmpty();return {src:c.src||'',title:c.title||'',playing:!!c.playing,progress:typeof c.progress==='number'?c.progress:0};},
  errorCatched:errorCatched,
  eventOn:eventOn,
  eventOnce:eventOnce,
  eventOff:eventOff,
  eventRemoveListener:eventRemoveListener,
  eventMakeFirst:eventMakeFirst,
  eventMakeLast:eventMakeLast,
  eventEmit:eventEmit,
  eventEmitAndWait:eventEmitAndWait,
  eventClearEvent:eventClearEvent,
  eventClearListener:eventClearListener,
  eventClearAll:eventClearAll,
  tavern_events:tavern_events,
  iframe_events:iframe_events,
  getVariables:getVariables,
  getAllVariables:getAllVariables,
  getVariable:function(key,opts){return _.get(getVariables(opts),key);},
  replaceVariables:replaceVariables,
  insertOrAssignVariables:insertOrAssignVariables,
  insertVariables:insertVariables,
  deleteVariable:deleteVariable,
  updateVariablesWith:updateVariablesWith,
  getScriptId:globalThis.getScriptId,
  getScriptName:globalThis.getScriptName,
  getScriptInfo:globalThis.getScriptInfo,
  getCurrentMessageId:globalThis.getCurrentMessageId,
  triggerSlash:triggerSlash,
  triggerSlashWithResult:triggerSlashWithResult,
  substitudeMacros:__kdSubstituteMacros,
  substituteMacros:__kdSubstituteMacros,
  getButtonEvent:getButtonEvent,
  eventOnButton:function(name,cb){return eventOn(getButtonEvent(name),cb);},
  getScriptButtons:getScriptButtons,
  appendInexistentScriptButtons:appendInexistentScriptButtons,
  replaceScriptButtons:replaceScriptButtons,
  injectPrompts:function(prompts){return Promise.resolve(Array.isArray(prompts)?prompts:[]);},
  uninjectPrompts:function(){return Promise.resolve();},
  getPreset:function(){return {prompts:[],prompt_order:[]};},
  getWorldbookNames:function(){const a=__kdRuntimeSnap&&__kdRuntimeSnap.worldbooks&&__kdRuntimeSnap.worldbooks.all;return Array.isArray(a)&&a.length?a.slice():(__KD_LOREBOOK__?[__KD_LOREBOOK__]:[]);},
  getGlobalWorldbookNames:function(){const g=__kdRuntimeSnap&&__kdRuntimeSnap.worldbooks&&__kdRuntimeSnap.worldbooks.global;return Array.isArray(g)?g.slice():[];},
  getAllEnabledWorldbookNames:function(){return this.getWorldbookNames();},
  getChatWorldbookName:function(){return (__kdRuntimeSnap&&__kdRuntimeSnap.worldbooks&&__kdRuntimeSnap.worldbooks.chat)||null;},
  getLastMessageId:getLastMessageId,
  setChatMessages:setChatMessages,
  setChatMessage:setChatMessage,
  createChatMessages:createChatMessages,
  deleteChatMessages:deleteChatMessages,
  getTokenCountAsync:getTokenCountAsync,
  generateRaw:generateRaw,
  getCurrentCharPrimaryLorebook:function(){return getCharLorebooks().primary;},
  getCharWorldbookNames:getCharLorebooks,
  getCharLorebooks:getCharLorebooks,
  getLorebookEntries:function(name){if(!__KD_LOREBOOK__||String(name)!==__KD_LOREBOOK__)return Promise.resolve(null);return rpc('lorebook-entries',String(name));},
  getWorldbook:function(name){return this.getLorebookEntries(name).then(function(l){return Array.isArray(l)?l.map(__kdToV3WbEntry):[];});},
  setLorebookEntries:function(name,list){if(!__KD_LOREBOOK__||String(name)!==__KD_LOREBOOK__)return Promise.resolve(false);return rpc('lorebook-set',String(name),Array.isArray(list)?list:[]);},
  replaceWorldbook:function(name,entries){return this.setLorebookEntries(name,entries).then(function(){});},
  createLorebookEntries:createLorebookEntries,
  createWorldbookEntries:function(name,entries){return createLorebookEntries(name,entries).then(function(r){const list=Array.isArray(r&&r.entries)?r.entries.map(__kdToV3WbEntry):[];return {worldbook:list,new_entries:list.slice(-(Array.isArray(entries)?entries.length:0))};});},
  deleteWorldbookEntries:function(name,pred){const self=this;return self.getWorldbook(name).then(function(cur){const del=[],kept=[];for(let i=0;i<cur.length;i++){if(typeof pred==='function'&&pred(cur[i]))del.push(cur[i]);else kept.push(cur[i]);}return self.replaceWorldbook(name,kept).then(function(){return {worldbook:kept,deleted_entries:del};});});},
  updateWorldbookWith:function(name,fn){const self=this;return self.getWorldbook(name).then(function(entries){if(typeof fn!=='function')return entries;return Promise.resolve(fn(entries)).then(function(next){return Array.isArray(next)?self.replaceWorldbook(name,next).then(function(){return next;}):entries;});});},
  initializeGlobal:initializeGlobal,
  waitGlobalInitialized:waitGlobalInitialized,
  getTavernHelperVersion:getTavernHelperVersion,
  getFrontendVersion:getFrontendVersion,
  getTavernVersion:getTavernVersion,
  getIframeName:getIframeName,
  getMessageId:getMessageId,
  reloadIframe:reloadIframe,
  isInstalledExtension:isInstalledExtension,
  builtin:__kdBuiltin,
  getChatMessages:function(range,opts){if(__kdRuntimeSnap&&Array.isArray(__kdRuntimeSnap.messages))return __kdSyncChatMessages(range,opts);return rpc('chat-messages',range===undefined?0:range,opts&&typeof opts==='object'?opts:{});},
});
globalThis.TavernHelper=TavernHelper;
globalThis.eventOnButton=TavernHelper.eventOnButton;
globalThis.injectPrompts=TavernHelper.injectPrompts;
globalThis.uninjectPrompts=TavernHelper.uninjectPrompts;
globalThis.getWorldbookNames=TavernHelper.getWorldbookNames;
globalThis.getGlobalWorldbookNames=TavernHelper.getGlobalWorldbookNames;
globalThis.getAllEnabledWorldbookNames=TavernHelper.getAllEnabledWorldbookNames;
globalThis.getCharWorldbookNames=TavernHelper.getCharWorldbookNames;
globalThis.getChatWorldbookName=TavernHelper.getChatWorldbookName;
globalThis.getWorldbook=TavernHelper.getWorldbook.bind(TavernHelper);
globalThis.replaceWorldbook=TavernHelper.replaceWorldbook.bind(TavernHelper);
globalThis.updateWorldbookWith=TavernHelper.updateWorldbookWith.bind(TavernHelper);
globalThis.createWorldbookEntries=TavernHelper.createWorldbookEntries.bind(TavernHelper);
globalThis.deleteWorldbookEntries=TavernHelper.deleteWorldbookEntries.bind(TavernHelper);
globalThis.getPreset=TavernHelper.getPreset;
globalThis.iframe_events=iframe_events;
const Kedai=Object.freeze({
  capabilities:Object.freeze({floors:true,chatWrite:false,network:false,generate:false}),
  getFloors:function(){return rpc('floors-get');},
  setFloorEnabled:function(id,enabled){return rpc('floors-set-enabled',String(id??''),!!enabled);},
});
globalThis.Kedai=Kedai;
try{
  const __kdWriteItems=function(items){
    try{
      const arr=Array.isArray(items)?items:[];
      const jobs=[];
      for(const it of arr){
        if(it&&typeof it.getType==='function'){
          jobs.push(Promise.resolve(it.getType('text/plain')).then(function(blob){
            return blob&&typeof blob.text==='function'?blob.text():String(blob??'');
          }));
        }
      }
      if(jobs.length===0)return Promise.resolve(true);
      return Promise.all(jobs).then(function(texts){return rpc('clipboard-write',texts.filter(Boolean).join('\\n'));});
    }catch(e){return Promise.resolve(false);}
  };
  const __kdClipboard={writeText:function(text){return rpc('clipboard-write',String(text??''));},write:__kdWriteItems};
  Object.defineProperty(navigator,'clipboard',{configurable:true,enumerable:true,get:function(){return __kdClipboard;}});
}catch(e){warn('剪贴板桥安装失败(不影响主流程): '+(e&&e.message?e.message:e));}
try{
  const __kdExec=document.execCommand?document.execCommand.bind(document):null;
  document.execCommand=function(cmd){
    if(String(cmd)==='copy'){
      let text='';try{text=String(globalThis.getSelection?globalThis.getSelection():'')||'';}catch(_e){}
      if(!text)return false;
      void rpc('clipboard-write',text).catch(function(){});
      return true;
    }
    return __kdExec?__kdExec.apply(document,arguments):false;
  };
}catch(_e){}
globalThis.tavern_events=tavern_events;`;
