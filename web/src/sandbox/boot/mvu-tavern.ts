// mvu-tavern.ts — MVU 变量视图、事件总线与酒馆 API（从 boot-script.ts 拆出）
import { TAVERN_COMPAT_SHIM_JS } from '../tavern-compat-shim';

export const MVU_TAVERN_SCRIPT = `// ---- stat_data 裸值视图:kedai 存储叶子为 [值,原因] 成对数组,但 MVU 生态脚本
//      (wuwa 浪潮状态栏等)按裸值直接属性读(String(u.是否是漂泊者)==='true'、
//      u.性别||'男')。门面对外返回解包视图:叶子 [x,原因字符串] 取 x,嵌套递归;
//      裸值与真实数组(长度≠2 或第二元素非字符串)原样保留。_.get 对裸值兼容。 ----
// 镜像:__kdUnwrap 是 mvu/unwrap.ts 的 unwrapStatTree 的沙箱内联副本(字符串注入无法 import),
// 语义同步,改动必须双侧同改。源函数 SHA-256 短哈希:6ccd4bda787e(口径见 unwrap.ts,
// 两侧哈希不一致即漂移)。
const __kdUnwrap=function(v){
  if(Array.isArray(v)){
    if(v.length===2&&typeof v[1]==='string')return v[0];
    return v.map(__kdUnwrap);
  }
  if(v&&typeof v==='object'){const o={};for(const k of Object.keys(v))o[k]=__kdUnwrap(v[k]);return o;}
  return v;
};
const __kdStatView=()=>__kdUnwrap(structuredClone(variables.stat_data));
// ---- 消息级变量写回宿主(2026-10-30 变量落库批;2026-10-30 修:根键守卫) ----
// 此前 replaceVariables / insertOrAssignVariables / Mvu.replaceMvuData 只改沙箱内存副本,
// 刷新即丢(「悬浮球里买东西刷新就没了」)。现经 mvu-replace 上送宿主落库,上送**裸值树**,
// 宿主侧 store.replaceMvuVariables 用 wrapStatTree 按旧树同路径包回 [值,原因]。
//
// ⚠️ 为什么必须有 __kdBootStatKeys 守卫(实机回归,勿删):
//   wrapStatTree 只遍历**新树**的键(for(const k of Object.keys(src))),**不保留旧树
//   其它键** —— 它按「整树替换」设计(帧模板链路每次发的就是完整快照)。
//   而酒馆 replaceVariables 的语义是「整树替换」:卡脚本 boot 时调
//   replaceVariables({...}) 后 variables.stat_data 这层结构本身就没了(见下方归一化),
//   若把这种残缺树直接上送,宿主那棵**完整变量树会被整棵覆盖成残缺内容** ——
//   实测后果:整页卡的「行为选项」全部变空、按钮点不动(露出日记等多张卡同时中招)。
//   守卫规则(有原则,不是补丁):MVU 的 stat_data **根键=变量组,正常玩法不会消失**,
//   故「本次上送会丢掉 boot 快照里的任一根键」即判定为不该同步的整树替换,直接跳过。
//   根键集合在模板求值处捕获(boot 快照下发时就是完整树)。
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
    // 守卫:上送后会让宿主丢根键 ⇒ 这是「整树替换」而非增量,跳过(否则会冲毁宿主变量树)
    if(__kdBootStatKeys.length>0){
      if(!stat||typeof stat!=='object'||Array.isArray(stat))return;
      for(let i=0;i<__kdBootStatKeys.length;i++){
        if(!( __kdBootStatKeys[i] in stat )) return;
      }
      // 再守一道:空树同样会清空宿主,跳过
      if(Object.keys(stat).length===0)return;
    }
    const disp=(raw&&typeof raw.display_data==='object'&&raw.display_data!==null)?raw.display_data:stat;
    send('mvu-replace',{data:{stat_data:__kdUnwrap(structuredClone(stat)),display_data:structuredClone(disp)}});
  }catch(e){/* 宿主未就绪时丢弃,下次读取自会补;调试时经 warn 上报真实原因 */
    try{warn('变量写回上送失败: '+(e&&e.message?e.message:e));}catch(_e){}
  }
};
// ---- 事件总线(状态栏经 eventOn(Mvu.events.VARIABLE_UPDATE_ENDED,…) 订阅变量更新;
//      宿主在应用 UpdateVariable 后广播 mvu-event,此处合并变量树并触发订阅) ----
const __kdEventBus=new Map();
const __kdFireEvent=function(ev,payload){const set=__kdEventBus.get(ev);if(!set)return;set.forEach(function(cb){Promise.resolve().then(function(){cb(payload);}).catch(function(e){warn('事件回调出错: '+(e&&e.message?e.message:e));});});};
const __kdFireEventSync=function(ev,payload){const set=__kdEventBus.get(ev);if(!set)return;set.forEach(function(cb){try{cb(payload);}catch(e){warn('事件回调出错: '+(e&&e.message?e.message:e));}});};
const eventOff=function(ev,cb){const s=__kdEventBus.get(ev);if(s)s.delete(cb);};
const eventOn=function(ev,cb){if(typeof cb!=='function'){const noop=function(){};noop.stop=noop;return noop;}if(!__kdEventBus.has(ev))__kdEventBus.set(ev,new Set());__kdEventBus.get(ev).add(cb);const unsub=function(){eventOff(ev,cb);};unsub.stop=unsub;return unsub;};
const eventOnce=function(ev,cb){if(typeof cb!=='function'){const noop=function(){};noop.stop=noop;return noop;}const w=function(p){eventOff(ev,w);return cb(p);};return eventOn(ev,w);};
const eventEmit=function(ev,payload){__kdFireEvent(ev,payload);return Promise.resolve(true);};
const eventEmitAndWait=function(ev,payload){__kdFireEventSync(ev,payload);return Promise.resolve(true);};
const eventClearEvent=function(ev){__kdEventBus.delete(ev);};
const eventClearAll=function(){__kdEventBus.clear();};
try{if(typeof addEventListener==='function')addEventListener('pagehide',eventClearAll);}catch(_e){}
const __kdMvuEvents=Object.freeze({
  VARIABLE_INITIALIZED:'mag_variable_initialized',
  VARIABLE_UPDATE_STARTED:'mag_variable_update_started',
  COMMAND_PARSED:'mag_command_parsed',
  VARIABLE_UPDATE_ENDED:'mag_variable_update_ended',
  BEFORE_MESSAGE_UPDATE:'mag_before_message_update',
  SINGLE_VARIABLE_UPDATED:'mag_variable_updated',
});
const Mvu=Object.freeze({
  getVariables:()=>({stat_data:__kdStatView(),display_data:structuredClone(variables.display_data),delta_data:{}}),
  getMvuData:()=>({stat_data:__kdStatView(),display_data:structuredClone(variables.display_data),delta_data:{}}),
  waitGlobalInitialized,
  replaceMvuData:(data)=>{if(!data||typeof data!=='object')return;const stat=data.stat_data&&typeof data.stat_data==='object'?data.stat_data:{};variables.stat_data=stat;variables.display_data=(data.display_data&&typeof data.display_data==='object')?data.display_data:stat;__kdPushVars();},
  parseMessage:(text)=>{try{const raw=String(text??'');let cleaned=raw;const m=/<(?:UpdateVariable|VariableUpdate)\\b[^>]*>[\\s\\S]*?<\\/(?:UpdateVariable|VariableUpdate)>/gi.exec(cleaned);if(m)cleaned=cleaned.slice(0,m.index)+cleaned.slice(m.index+m[0].length);return{cleaned,commands:[]};}catch{return{cleaned:String(text??''),commands:[]};}},
  isDuringExtraAnalysis:()=>false,
  // 全部 6 个公共事件名常量(对齐 MagVarUpdate 生态)+ 订阅 API
  events:__kdMvuEvents,
  on:eventOn,
  off:eventOff,
  emit:eventEmit,
});
const getAllVariables=()=>({stat_data:__kdStatView(),display_data:structuredClone(variables.display_data),delta_data:{}});
// ---- 酒馆变量 API(全局/消息两级):全局级持久化到宿主 localStorage(按角色),状态栏设置跨渲染保留 ----
const getVariables=function(opts){if(opts&&opts.type==='global')return structuredClone(__kdGlobals);return {stat_data:__kdStatView(),display_data:structuredClone(variables.display_data),delta_data:{}};};
const replaceVariables=function(vars,opts){
  const isGlobal=!!(opts&&opts.type==='global');
  const t=isGlobal?__kdGlobals:variables;
  if(vars&&typeof vars==='object'){
    for(const k of Object.keys(t))delete t[k];
    for(const k of Object.keys(vars))t[k]=vars[k];
  }
  if(isGlobal)rpc('global-save',__kdGlobals).catch(function(){});
  else __kdPushVars();
  return Promise.resolve();
};
const insertOrAssignVariables=function(vars,opts){
  const isGlobal=!!(opts&&opts.type==='global');
  const t=isGlobal?__kdGlobals:variables.stat_data;
  if(vars&&typeof vars==='object')for(const k of Object.keys(vars))t[k]=vars[k];
  if(isGlobal)rpc('global-save',__kdGlobals).catch(function(){});
  else __kdPushVars();
  return Promise.resolve();
};
// 挂到 window:作者脚本大量检查 window.eventOn / window.Mvu / typeof getVariables(const 不产生 window 属性)
globalThis.$=$;globalThis.jQuery=$;globalThis._=_;globalThis.z=z;globalThis.registerMvuSchema=registerMvuSchema;
globalThis.Mvu=Mvu;globalThis.getAllVariables=getAllVariables;
globalThis.getVariables=getVariables;globalThis.replaceVariables=replaceVariables;globalThis.insertOrAssignVariables=insertOrAssignVariables;
globalThis.eventOn=eventOn;globalThis.eventOnce=eventOnce;globalThis.eventOff=eventOff;globalThis.eventEmit=eventEmit;globalThis.eventEmitAndWait=eventEmitAndWait;globalThis.eventClearEvent=eventClearEvent;globalThis.eventClearAll=eventClearAll;
globalThis.waitGlobalInitialized=waitGlobalInitialized;globalThis.errorCatched=errorCatched;globalThis.toastr=toastr;
// 酒馆运行期裸全局(实测缺口:露出日记-0615 的卡级脚本「悬浮球-0613」「额外请求-0615」
// 一进函数体就调 getScriptId(),缺失即 ReferenceError,整批卡级脚本判失败并显示红字)。
// getScriptId():酒馆里返回当前脚本 id,卡用它做正则绑定/设置面板的键;kedai 无脚本 id
// 概念,给稳定占位值即可(同一会话内一致,卡片按等值判等)。
globalThis.getScriptId=function(){return 'kedai-script';};
// 楼层写操作:经高权限安全开关控权的宿主 RPC 转发(默认关闭,需用户在脚本管理里显式开启);
let __kdChatWriteWarned=false;
const __kdChatWriteStub=function(name){return function(){
  if(!__kdChatWriteWarned){__kdChatWriteWarned=true;warn(name+' 在 kedai 沙箱里不可写(仅占位,不落库)');}
  return Promise.resolve([]);
};};
globalThis.triggerSlash=__kdChatWriteStub('triggerSlash');
globalThis.getCurrentMessageId=function(){return -1;};
globalThis.getChatMessages=function(id,opts){
  return typeof TavernHelper==='object'&&TavernHelper&&typeof TavernHelper.getChatMessages==='function'
    ? TavernHelper.getChatMessages(id,opts)
    : Promise.resolve([]);
};
const __kdSubstituteMacros=function(text){
  const raw=typeof text==='string'?text:String(text??'');
  if(!raw||raw.indexOf('{{')===-1)return raw;
  return raw.replace(/\\{\\{\\s*([^}]+?)\\s*\\}\\}/g,function(m,expr){
    const k=String(expr||'').trim();
    const kl=k.toLowerCase();
    if(kl==='lastmessageid')return String(typeof getLastMessageId==='function'?getLastMessageId():-1);
    if(kl==='user')return (typeof __kdStCtxCache==='object'&&__kdStCtxCache&&__kdStCtxCache.name1)||'用户';
    if(kl==='char')return (typeof __kdStCtxCache==='object'&&__kdStCtxCache&&__kdStCtxCache.name2)||'';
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
    return m;
  });
};
globalThis.substitudeMacros=__kdSubstituteMacros;
globalThis.substituteMacros=__kdSubstituteMacros;
const Dom=Object.freeze({setText:(selector,text)=>rpc('setText',selector,text),setHtml:(selector,html)=>rpc('setHtml',selector,html),setAttribute:(selector,name,value)=>rpc('setAttribute',selector,name,value)});
const fetch=undefined,XMLHttpRequest=undefined,WebSocket=undefined,EventSource=undefined,indexedDB=undefined,caches=undefined,localStorage=__kdMemoryStorage,sessionStorage=__kdSessionStorage;
// ---- 酒馆事件常量(对齐酒馆助手 tavern_events + iframe_events;值即事件总线键) ----
const tavern_events=Object.freeze({
  MESSAGE_SWIPED:'message_swiped',
  MESSAGE_SENT:'message_sent',
  MESSAGE_RECEIVED:'message_received',
  MESSAGE_EDITED:'message_edited',
  MESSAGE_UPDATED:'message_updated',
  MESSAGE_DELETED:'message_deleted',
  USER_MESSAGE_RENDERED:'user_message_rendered',
  CHARACTER_MESSAGE_RENDERED:'character_message_rendered',
  GENERATION_STARTED:'generation_started',
  GENERATION_STOPPED:'generation_stopped',
  GENERATION_ENDED:'generation_ended',
  GENERATION_AFTER_COMMANDS:'GENERATION_AFTER_COMMANDS',
  CHAT_COMPLETION_PROMPT_READY:'chat_completion_prompt_ready',
  WORLDINFO_SETTINGS_UPDATED:'worldinfo_settings_updated',
  SETTINGS_UPDATED:'settings_updated',
  CHAT_CHANGED:'chat_id_changed',
});
const iframe_events=Object.freeze({
  IFRAME_RENDER_STARTED:'iframe_render_started',
  IFRAME_RENDER_ENDED:'iframe_render_ended',
  GENERATION_STARTED:'generation_started',
  GENERATION_ENDED:'generation_ended',
  STREAM_TOKEN_RECEIVED_FULLY:'stream_token_received_fully',
  STREAM_TOKEN_RECEIVED_INCREMENTALLY:'stream_token_received_incrementally',
  REASONING_TOKEN_RECEIVED_FULLY:'reasoning_token_received_fully',
  REASONING_TOKEN_RECEIVED_INCREMENTALLY:'reasoning_token_received_incrementally',
});
// ---- TavernHelper 音频 API(阶段五 5a):8 个方法对齐酒馆 @types/function/audio.d.ts ----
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
const __kdAudioTitle=function(url){try{return decodeURIComponent(new URL(url).pathname.split('/').pop()||'')||url;}catch(e){return url;}};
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
  eventEmit:eventEmit,
  eventEmitAndWait:eventEmitAndWait,
  eventClearEvent:eventClearEvent,
  eventClearAll:eventClearAll,
  getVariables:getVariables,
  getVariable:function(key,opts){return _.get(getVariables(opts),key);},
  replaceVariables:replaceVariables,
  insertOrAssignVariables:insertOrAssignVariables,
  insertVariables:insertOrAssignVariables,
  deleteVariable:function(key,opts){
    const isGlobal=!!(opts&&opts.type==='global');
    const t=isGlobal?__kdGlobals:variables.stat_data;
    if(t&&typeof t==='object'&&typeof key==='string')delete t[key];
    if(isGlobal)rpc('global-save',__kdGlobals).catch(function(){});
    else __kdPushVars();
    return Promise.resolve();
  },
  updateVariablesWith:updateVariablesWith,
  getScriptId:globalThis.getScriptId,
  getCurrentMessageId:globalThis.getCurrentMessageId,
  triggerSlash:globalThis.triggerSlash,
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
  getWorldbookNames:function(){return __KD_LOREBOOK__?[__KD_LOREBOOK__]:[];},
  getGlobalWorldbookNames:function(){return [];},
  getAllEnabledWorldbookNames:function(){return __KD_LOREBOOK__?[__KD_LOREBOOK__]:[];},
  getLastMessageId:getLastMessageId,
  setChatMessages:setChatMessages,
  createChatMessages:createChatMessages,
  deleteChatMessages:deleteChatMessages,
  getTokenCountAsync:getTokenCountAsync,
  generateRaw:generateRaw,
  getCurrentCharPrimaryLorebook:function(){return __KD_LOREBOOK__;},
  getCharWorldbookNames:function(){return __KD_LOREBOOK__?{primary:__KD_LOREBOOK__,additional:[]}:null;},
  getCharLorebooks:getCharLorebooks,
  getLorebookEntries:function(name){if(!__KD_LOREBOOK__||String(name)!==__KD_LOREBOOK__)return Promise.resolve(null);return rpc('lorebook-entries',String(name));},
  getWorldbook:function(name){return this.getLorebookEntries(name);},
  setLorebookEntries:function(name,list){if(!__KD_LOREBOOK__||String(name)!==__KD_LOREBOOK__)return Promise.resolve(false);return rpc('lorebook-set',String(name),Array.isArray(list)?list:[]);},
  createLorebookEntries:createLorebookEntries,
  updateWorldbookWith:function(name,fn){const self=this;return self.getLorebookEntries(name).then(function(entries){if(!entries||typeof fn!=='function')return entries;const next=fn(entries.map(function(e){return e;}));return Array.isArray(next)?self.setLorebookEntries(name,next).then(function(){return next;}):entries;});},
  // ---- 聊天消息读取(支持单索引/负数深度/区间字符串如 "0-5"/"0-{{lastMessageId}}"/"all" 及 include_swipes) ----
  getChatMessages:function(range,opts){return rpc('chat-messages',range===undefined?0:range,opts&&typeof opts==='object'?opts:{});},
});
globalThis.TavernHelper=TavernHelper;
globalThis.eventOnButton=TavernHelper.eventOnButton;
globalThis.injectPrompts=TavernHelper.injectPrompts;
globalThis.uninjectPrompts=TavernHelper.uninjectPrompts;
globalThis.getWorldbookNames=TavernHelper.getWorldbookNames;
globalThis.getGlobalWorldbookNames=TavernHelper.getGlobalWorldbookNames;
globalThis.getAllEnabledWorldbookNames=TavernHelper.getAllEnabledWorldbookNames;
globalThis.getPreset=TavernHelper.getPreset;
globalThis.iframe_events=iframe_events;
// ---- kedai 扩展能力(Kedai 命名空间;悬浮窗/面板类脚本的宿主管理桥) ----
// 酒馆悬浮窗的常见功能是管理「预设条目」;在 kedai 里对应物是**提示词注入楼层**。
// 该桥只暴露保守面:读楼层摘要(顺序/角色/启停/字数,**不含正文**)与单条启停写入;
// 能力清单 capabilities 供脚本先探测再降级(缺能力时显示「需平台支持」而不是静默失败)。
const Kedai=Object.freeze({
  capabilities:Object.freeze({floors:true,chatWrite:false,network:false,generate:false}),
  getFloors:function(){return rpc('floors-get');},
  setFloorEnabled:function(id,enabled){return rpc('floors-set-enabled',String(id??''),!!enabled);},
});
globalThis.Kedai=Kedai;
// ---- 剪贴板桥(实跑问题 7 R4)----
// 沙箱是不透明来源 + display:none 隐藏框架,无焦点/无用户激活,navigator.clipboard.writeText
// 与 document.execCommand('copy') 都不可能成功(权限与焦点双缺),「复制提示词」类按钮静默失效。
// 这里覆写 navigator.clipboard,把写入经 RPC 转给宿主页面执行(宿主页有真实用户手势与
// clipboard-write 权限);文本型写入放行,其余(读剪贴板等)不提供。
try{
  const __kdWriteItems=function(items){
    try{
      const arr=Array.isArray(items)?items:[];
      const jobs=[];
      for(const it of arr){
        // 仅支持纯文本 ClipboardItem(getType('text/plain') 返回 Blob/Promise)
        if(it&&typeof it.getType==='function'){
          jobs.push(Promise.resolve(it.getType('text/plain')).then(function(blob){
            return blob&&typeof blob.text==='function'?blob.text():String(blob??'');
          }));
        }
      }
      if(jobs.length===0)return Promise.resolve(true);
      return Promise.all(jobs).then(function(texts){
        return rpc('clipboard-write',texts.filter(Boolean).join('\\n'));
      });
    }catch(e){return Promise.resolve(false);}
  };
  const __kdClipboard={
    writeText:function(text){return rpc('clipboard-write',String(text??''));},
    write:__kdWriteItems,
  };
  Object.defineProperty(navigator,'clipboard',{configurable:true,enumerable:true,get:function(){return __kdClipboard;}});
}catch(e){warn('剪贴板桥安装失败(不影响主流程): '+(e&&e.message?e.message:e));}
// 降级路径:document.execCommand('copy') 转宿主剪贴板桥(旧卡脚本用)
try{
  const __kdExec=document.execCommand?document.execCommand.bind(document):null;
  document.execCommand=function(cmd){
    if(String(cmd)==='copy'){
      // 取当前选区文本(沙箱内选区);无选区时由调用方先 select(),此处尽力读取。
      // 返回值对齐原生语义:真的派发了文本才算成功。此前无条件 return true 会让
      // 作者脚本的 try 分支照常弹「已复制」,而剪贴板其实没有内容(与 clipboard-write
      // 桥同一类谎报问题);取不到文本时返回 false,落到作者脚本的 catch 分支。
      let text='';try{text=String(globalThis.getSelection?globalThis.getSelection():'')||'';}catch(_e){}
      if(!text)return false;
      void rpc('clipboard-write',text).catch(function(){});
      return true;
    }
    return __kdExec?__kdExec.apply(document,arguments):false;
  };
}catch(_e){}
// tavern_events 在 TavernHelper 同区定义(后于上方事件总线挂载区),此处挂载避开 TDZ
globalThis.tavern_events=tavern_events;`;
