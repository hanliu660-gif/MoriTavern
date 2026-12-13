// tavern-compat-shim.ts — C9 & Phase 2 扩展 TavernHelper / SillyTavern 沙箱兼容桥源码片段。
// 由 boot/mvu-tavern.ts 内联拼接进沙箱 boot 脚本。
// 依赖作用域内的: variables, __kdGlobals, __KD_LOREBOOK__, __kdRuntimeSnap, __kdStatView,
// __kdFireEvent, getVariables, replaceVariables, insertOrAssignVariables, insertVariables,
// deleteVariable, eventOn, eventOff, eventRemoveListener, eventMakeFirst, eventMakeLast,
// eventEmit, eventEmitAndWait, tavern_events, iframe_events, send, rpc, warn, Mvu, _

export const TAVERN_COMPAT_SHIM_JS = `
const __kdScriptBtnMap=new Map();
const __kdMakeBtnEvent=function(sid,name){
  const s=typeof sid==='string'&&sid&&sid!=='kedai-script'?sid+'_':'';
  return 'script_button_'+s+String(name??'');
};
const __kdGetBtnsFor=function(sid){
  const list=__kdScriptBtnMap.get(sid)||[];
  return list.map(function(b){return {name:b.name,visible:b.visible!==false};});
};
const __kdAppendBtnsFor=function(sid,param1,param2){
  const arr=Array.isArray(param1)?param1:(Array.isArray(param2)?param2:[]);
  let list=__kdScriptBtnMap.get(sid);
  if(!list){list=[];__kdScriptBtnMap.set(sid,list);}
  const added=[];
  for(let i=0;i<arr.length;i++){
    const it=arr[i];if(!it||typeof it!=='object')continue;
    const name=typeof it.name==='string'?it.name.trim():'';if(!name)continue;
    if(list.some(function(b){return b.name===name;}))continue;
    const entry=sid&&sid!=='kedai-script'?{name:name,visible:it.visible!==false,scriptId:sid}:{name:name,visible:it.visible!==false};
    list.push(entry);added.push(entry);
  }
  if(added.length>0)send('script-buttons',{op:'append',buttons:added});
  return __kdGetBtnsFor(sid);
};
const __kdReplaceBtnsFor=function(sid,param1,param2){
  const arr=Array.isArray(param1)?param1:(Array.isArray(param2)?param2:[]);
  const list=[];
  for(let i=0;i<arr.length;i++){
    const it=arr[i];if(!it||typeof it!=='object')continue;
    const name=typeof it.name==='string'?it.name.trim():'';if(!name)continue;
    list.push(sid&&sid!=='kedai-script'?{name:name,visible:it.visible!==false,scriptId:sid}:{name:name,visible:it.visible!==false});
  }
  __kdScriptBtnMap.set(sid,list);
  send('script-buttons',{op:'replace',buttons:list});
  return __kdGetBtnsFor(sid);
};
const getButtonEvent=function(name){return __kdMakeBtnEvent(globalThis.__kdScriptId||'',name);};
const getScriptButtons=function(id){return __kdGetBtnsFor(id||globalThis.__kdScriptId||'kedai-script');};
const appendInexistentScriptButtons=function(param1,param2){return __kdAppendBtnsFor(globalThis.__kdScriptId||'kedai-script',param1,param2);};
const replaceScriptButtons=function(param1,param2){return __kdReplaceBtnsFor(globalThis.__kdScriptId||'kedai-script',param1,param2);};
const updateVariablesWith=function(updater,opts){
  const cur=getVariables(opts);
  if(typeof updater!=='function')return cur;
  const beforeSnap=Mvu.getMvuData(opts);
  const finish=function(next){
    const finalVars=(next&&typeof next==='object')?next:cur;
    replaceVariables(finalVars,opts);
    if(!(opts&&opts.type==='global')){
      const snap=Mvu.getMvuData(opts);
      __kdFireEvent('mag_variable_updated',[snap]);
      __kdFireEvent('mag_variable_update_ended',[snap,beforeSnap]);
    }
    return getVariables(opts);
  };
  const res=updater(cur);
  if(res&&typeof res.then==='function')return res.then(finish);
  return finish(res);
};
let __kdLastMsgIdCache=(__kdRuntimeSnap&&typeof __kdRuntimeSnap.lastMessageId==='number')?__kdRuntimeSnap.lastMessageId:-1;
const __kdSyncLastMsgId=function(){rpc('chat-last-id').then(function(n){if(typeof n==='number'&&Number.isInteger(n))__kdLastMsgIdCache=n;}).catch(function(){});};
__kdSyncLastMsgId();
eventOn('message_received',__kdSyncLastMsgId);
eventOn('message_sent',__kdSyncLastMsgId);
eventOn('message_deleted',__kdSyncLastMsgId);
eventOn('chat_id_changed',__kdSyncLastMsgId);
const getLastMessageId=function(){
  if(__kdRuntimeSnap&&Array.isArray(__kdRuntimeSnap.messages)&&__kdRuntimeSnap.messages.length>0)return __kdRuntimeSnap.messages.length-1;
  return __kdLastMsgIdCache;
};
const setChatMessages=function(messages,opts){
  const arr=Array.isArray(messages)?messages:[messages];
  return rpc('chat-messages-set',arr,opts&&typeof opts==='object'?opts:{});
};
const setChatMessage=function(fieldValues,messageId,opts){
  const rec=typeof fieldValues==='string'?{message_id:messageId,message:fieldValues}:Object.assign({message_id:messageId},fieldValues||{});
  return setChatMessages([rec],opts);
};
const createChatMessages=function(messages,opts){
  const arr=Array.isArray(messages)?messages:[messages];
  return rpc('chat-messages-create',arr,opts&&typeof opts==='object'?opts:{});
};
const deleteChatMessages=function(ids,opts){
  const arr=Array.isArray(ids)?ids:[ids];
  return rpc('chat-messages-delete',arr,opts&&typeof opts==='object'?opts:{});
};
const getTokenCountAsync=function(text){
  return Promise.resolve(Math.ceil(String(text??'').length/3));
};
let __kdSlashSeq=0;
const __kdSlashPending=new Map();
const triggerSlash=function(cmd){
  const command=String(cmd??'');
  if(!command.trim())return Promise.resolve('');
  const id='sl_'+(++__kdSlashSeq)+'_'+Date.now();
  return new Promise(function(resolve,reject){
    const t=setTimeout(function(){if(__kdSlashPending.has(id)){__kdSlashPending.delete(id);resolve('');}},30000);
    __kdSlashPending.set(id,{resolve:function(v){clearTimeout(t);resolve(v);},reject:function(e){clearTimeout(t);reject(e);}});
    send('tavern-slash',{id:id,command:command});
  });
};
const triggerSlashWithResult=triggerSlash;
globalThis.__kdOnSlashResult=function(msg){
  if(!msg||!msg.id)return;
  const p=__kdSlashPending.get(msg.id);if(!p)return;
  __kdSlashPending.delete(msg.id);
  if(msg.ok===false)p.reject(new Error(String(msg.error||'Slash 失败')));
  else p.resolve(String(msg.pipe??''));
};
const __kdParseRegexStr=function(str){
  if(str instanceof RegExp)return str;
  if(typeof str!=='string')return null;
  const m=/^\\/([\\s\\S]+)\\/([dgimsuvy]*)$/.exec(str.trim());
  if(!m)return null;
  try{return new RegExp(m[1],m[2]);}catch(_e){return null;}
};
const __kdBuiltin=Object.freeze({
  uuidv4:function(){try{if(typeof crypto!=='undefined'&&crypto.randomUUID)return crypto.randomUUID();}catch(_e){}return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g,function(c){const r=Math.random()*16|0;return (c==='x'?r:(r&3|8)).toString(16);});},
  parseRegexFromString:__kdParseRegexStr,
  copyText:function(text){return rpc('clipboard-write',String(text??''));},
  duringGenerating:function(){return Boolean(__kdRuntimeSnap&&__kdRuntimeSnap.generating);},
  renderMarkdown:function(md){const s=String(md??'').replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;');return s.replace(/\\*\\*([^*]+)\\*\\*/g,'<strong>$1</strong>').replace(/\\*([^*]+)\\*/g,'<em>$1</em>').replace(/\\r?\\n/g,'<br>');},
});
const getTavernHelperVersion=function(){return '4.13.0';};
const getFrontendVersion=getTavernHelperVersion;
const getTavernVersion=function(){return (__kdRuntimeSnap&&__kdRuntimeSnap.version)||'1.13.0';};
const getIframeName=function(){return (__kdRuntimeSnap&&__kdRuntimeSnap.iframeName)||'TH-script--'+(globalThis.__kdScriptId||'kedai-script');};
const getMessageId=function(iframeName){
  const nm=iframeName!==undefined?String(iframeName):getIframeName();
  const m=/^TH-message--(\\d+)--\\d+(?:_\\d+)?$/.exec(nm);
  return m?parseInt(m[1],10):globalThis.getCurrentMessageId();
};
const reloadIframe=function(){try{if(typeof location!=='undefined'&&location.reload)location.reload();}catch(_e){}};
const isInstalledExtension=function(id){
  const s=String(id||'').trim().toLowerCase();
  return ['js-slash-runner','tavernhelper','mvu','magvarupdate','st-prompt-template'].some(function(x){return s===x||s.endsWith('/'+x)||s.endsWith(x);});
};
let __kdStCtxCache={
  chat:(__kdRuntimeSnap&&Array.isArray(__kdRuntimeSnap.messages))?__kdRuntimeSnap.messages.map(function(m){return {name:m.name||'',role:m.role,is_user:m.role==='user',is_system:Boolean(m.is_hidden||m.role==='system'),mes:m.message||'',message:m.message||''};}):[],
  characters:(__kdRuntimeSnap&&Array.isArray(__kdRuntimeSnap.characters))?__kdRuntimeSnap.characters:[],
  characterId:(__kdRuntimeSnap&&__kdRuntimeSnap.characterId)||'',
  chatId:(__kdRuntimeSnap&&__kdRuntimeSnap.sessionId)||'',
  name1:(__kdRuntimeSnap&&__kdRuntimeSnap.userName)||'用户',
  name2:(__kdRuntimeSnap&&__kdRuntimeSnap.characterName)||'',
  chatMetadata:(__kdRuntimeSnap&&__kdRuntimeSnap.chatMetadata)||{},
};
const __kdBuildChatCompletionSettings=function(){
  const inUse=__kdRuntimeSnap&&__kdRuntimeSnap.presets&&__kdRuntimeSnap.presets.in_use?__kdRuntimeSnap.presets.in_use:null;
  const rawPrompts=inUse&&Array.isArray(inUse.prompts)?inUse.prompts:[];
  const rawUnused=inUse&&Array.isArray(inUse.prompts_unused)?inUse.prompts_unused:[];
  const mapPrompt=function(p){
    const ident=String((p&&p.id)||(p&&p.identifier)||'');
    return {
      identifier:ident,
      id:ident,
      name:String((p&&p.name)||ident),
      role:String((p&&p.role)||'system'),
      content:String((p&&p.content)||''),
      enabled:Boolean(p&&p.enabled!==false),
      system_prompt:Boolean(p&&p.system_prompt),
      marker:Boolean(p&&p.marker),
      injection_position:(p&&p.position&&p.position.type==='in_chat')?1:0,
      injection_depth:(p&&p.position&&typeof p.position.depth==='number')?p.position.depth:4,
      injection_order:(p&&p.position&&typeof p.position.order==='number')?p.position.order:100,
    };
  };
  const allPrompts=rawPrompts.concat(rawUnused).map(mapPrompt);
  const orderEntries=rawPrompts.map(function(p){
    return {identifier:String((p&&p.id)||(p&&p.identifier)||''),enabled:Boolean(p&&p.enabled!==false)};
  });
  const meta=(typeof __kdOutboundMeta==='object'&&__kdOutboundMeta)?__kdOutboundMeta:{};
  const presetName=meta.presetName||(__kdRuntimeSnap&&__kdRuntimeSnap.presetName)||'';
  return {
    chat_completion_source:meta.chatCompletionSource||'custom',
    custom_model:meta.model||'',
    openai_model:meta.model||'',
    preset_name:presetName,
    preset_settings_openai:presetName,
    temperature:typeof meta.temperature==='number'?meta.temperature:0.9,
    top_p:typeof meta.topP==='number'?meta.topP:1.0,
    openai_max_tokens:typeof meta.maxTokens==='number'?meta.maxTokens:32768,
    stream_openai:true,
    prompts:allPrompts,
    prompt_order:[{character_id:100001,order:orderEntries}],
  };
};
let __kdStCtxFetched=false;
const __kdRefreshStContext=function(){
  return rpc('st-context').then(function(res){
    if(res&&typeof res==='object'){
      if(Array.isArray(res.chat))__kdStCtxCache.chat=res.chat;
      if(Array.isArray(res.characters))__kdStCtxCache.characters=res.characters;
      if(typeof res.characterId==='string')__kdStCtxCache.characterId=res.characterId;
      if(typeof res.name1==='string'&&res.name1)__kdStCtxCache.name1=res.name1;
      if(typeof res.name2==='string')__kdStCtxCache.name2=res.name2;
      if(res.chatMetadata&&typeof res.chatMetadata==='object')__kdStCtxCache.chatMetadata=res.chatMetadata;
    }
    return __kdSillyTavernCtx;
  }).catch(function(){return __kdSillyTavernCtx;});
};
const __kdGetStContext=function(){
  if(!__kdStCtxFetched){__kdStCtxFetched=true;__kdRefreshStContext();}
  return __kdSillyTavernCtx;
};
const __kdSillyTavernCtx={
  get chat(){return __kdStCtxCache.chat;},
  get characters(){return __kdStCtxCache.characters;},
  get characterId(){return __kdStCtxCache.characterId;},
  get this_chid(){return __kdStCtxCache.characterId;},
  get chatId(){return __kdStCtxCache.chatId;},
  getCurrentChatId:function(){return __kdStCtxCache.chatId||'';},
  get groupId(){return null;},
  get mainApi(){return 'openai';},
  get name1(){return __kdStCtxCache.name1;},
  get name2(){return __kdStCtxCache.name2;},
  get chatMetadata(){return __kdStCtxCache.chatMetadata;},
  get chat_metadata(){return __kdStCtxCache.chatMetadata;},
  get chatCompletionSettings(){return __kdBuildChatCompletionSettings();},
  get oai_settings(){return __kdBuildChatCompletionSettings();},
  get powerUserSettings(){return {};},
  get extensionSettings(){return __kdGlobals;},
  getContext:__kdGetStContext,
  getPresetManager:function(){return typeof globalThis.getPresetManager==='function'?globalThis.getPresetManager():null;},
  getRequestHeaders:function(){return {'Content-Type':'application/json','X-CSRF-Token':'mori-sandbox-csrf'};},
  event_types:tavern_events,
  eventTypes:tavern_events,
  eventSource:Object.freeze({on:eventOn,off:eventOff,removeListener:eventRemoveListener,makeFirst:eventMakeFirst,makeLast:eventMakeLast,emit:eventEmit,emitAndWait:eventEmitAndWait,once:eventOnce}),
  saveSettingsDebounced:function(){rpc('global-save',__kdGlobals).catch(function(){});},
  saveMetadata:function(){return Promise.resolve();},
  saveChat:function(){return Promise.resolve();},
  saveChatDebounced:function(){return Promise.resolve();},
  substituteParams:function(text){return typeof globalThis.substitudeMacros==='function'?globalThis.substitudeMacros(text):String(text??'');},
  substituteParamsExtended:function(text){return typeof globalThis.substitudeMacros==='function'?globalThis.substitudeMacros(text):String(text??'');},
  executeSlashCommands:triggerSlash,
  executeSlashCommandsWithOptions:triggerSlash,
  callPopup:function(html){try{return Promise.resolve(confirm(String(html??'')));}catch(_e){return Promise.resolve(false);}},
  registerMacro:function(){return undefined;},
  getTokenCountAsync:getTokenCountAsync,
};
try{Object.defineProperty(globalThis,'oai_settings',{configurable:true,enumerable:true,get:function(){return __kdBuildChatCompletionSettings();}});}catch(_e){}
const __kdSillyTavernApi=new Proxy(__kdSillyTavernCtx,{
  get:function(target,prop,receiver){
    if(prop==='getContext')return __kdGetStContext;
    if(prop==='getContextAsync')return function(){__kdStCtxFetched=true;return __kdRefreshStContext();};
    return Reflect.get(target,prop,receiver);
  },
});
eventOn('chat_id_changed',function(){__kdStCtxFetched=false;});
Object.defineProperty(globalThis,'SillyTavern',{configurable:true,enumerable:true,get:function(){return __kdSillyTavernApi;}});
const SillyTavern=__kdSillyTavernApi;
globalThis.__kdOnHostSyncDelta=function(delta){
  if(!delta||typeof delta!=='object')return;
  if(!__kdRuntimeSnap)__kdRuntimeSnap={messages:[],variables:{global:__kdGlobals,preset:{},character:{},chat:{},script:{},extension:{}},worldbooks:{all:[],global:[],char:{primary:__KD_LOREBOOK__,additional:[]},chat:null}};
  if(Array.isArray(delta.messages)){
    __kdRuntimeSnap.messages=delta.messages;
    __kdLastMsgIdCache=delta.messages.length-1;
    __kdStCtxCache.chat=delta.messages.map(function(m){return {name:m.name||'',role:m.role,is_user:m.role==='user',is_system:Boolean(m.is_hidden||m.role==='system'),mes:m.message||'',message:m.message||''};});
  }
  if(typeof delta.lastMessageId==='number')__kdLastMsgIdCache=delta.lastMessageId;
  if(typeof delta.generating==='boolean')__kdRuntimeSnap.generating=delta.generating;
  if(typeof delta.userName==='string'&&delta.userName){__kdRuntimeSnap.userName=delta.userName;__kdStCtxCache.name1=delta.userName;}
  if(typeof delta.characterName==='string'){__kdRuntimeSnap.characterName=delta.characterName;__kdStCtxCache.name2=delta.characterName;}
  if(typeof delta.characterId==='string'){__kdRuntimeSnap.characterId=delta.characterId;__kdStCtxCache.characterId=delta.characterId;}
  if(delta.worldbooks&&typeof delta.worldbooks==='object')__kdRuntimeSnap.worldbooks=Object.assign({},__kdRuntimeSnap.worldbooks,delta.worldbooks);
  if(delta.mvu&&typeof delta.mvu==='object'){
    if(delta.mvu.stat_data&&typeof delta.mvu.stat_data==='object')variables.stat_data=delta.mvu.stat_data;
    if(delta.mvu.display_data&&typeof delta.mvu.display_data==='object')variables.display_data=delta.mvu.display_data;
    if(delta.mvu.delta_data&&typeof delta.mvu.delta_data==='object')variables.delta_data=delta.mvu.delta_data;
    if(delta.mvu.schema&&typeof delta.mvu.schema==='object')variables.schema=delta.mvu.schema;
    if(delta.mvu.initialized_lorebooks&&typeof delta.mvu.initialized_lorebooks==='object')variables.initialized_lorebooks=delta.mvu.initialized_lorebooks;
    if(delta.mvu.mvuUnwrapped)__kdVarsBare=true;
  }
  if(delta.variables&&typeof delta.variables==='object'&&delta.variables.global&&typeof delta.variables.global==='object'){
    for(const k of Object.keys(__kdGlobals))delete __kdGlobals[k];
    Object.assign(__kdGlobals,delta.variables.global);
  }
  if(typeof __kdEcoSyncDelta==='function')__kdEcoSyncDelta(delta);
};
globalThis.getButtonEvent=getButtonEvent;
globalThis.getScriptButtons=getScriptButtons;
globalThis.appendInexistentScriptButtons=appendInexistentScriptButtons;
globalThis.replaceScriptButtons=replaceScriptButtons;
globalThis.updateVariablesWith=updateVariablesWith;
globalThis.getLastMessageId=getLastMessageId;
globalThis.setChatMessages=setChatMessages;
globalThis.setChatMessage=setChatMessage;
globalThis.createChatMessages=createChatMessages;
globalThis.deleteChatMessages=deleteChatMessages;
globalThis.getTokenCountAsync=getTokenCountAsync;
globalThis.triggerSlash=triggerSlash;
globalThis.triggerSlashWithResult=triggerSlashWithResult;
globalThis.getTavernHelperVersion=getTavernHelperVersion;
globalThis.getFrontendVersion=getFrontendVersion;
globalThis.getTavernVersion=getTavernVersion;
globalThis.getIframeName=getIframeName;
globalThis.getMessageId=getMessageId;
globalThis.reloadIframe=reloadIframe;
globalThis.isInstalledExtension=isInstalledExtension;
globalThis.initializeGlobal=initializeGlobal;
`;
