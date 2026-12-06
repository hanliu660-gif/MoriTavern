// tavern-compat-shim.ts — C9 扩展 TavernHelper / SillyTavern 沙箱兼容桥源码片段。
//
// 从 boot-script.ts 抽离以守住 check-file-size 千行阈值,由 boot-script.ts 内联拼接进
// 沙箱 boot 脚本。依赖 boot-script 作用域内的:
//   variables, __kdGlobals, __KD_LOREBOOK__, __kdStatView, __kdFireEvent,
//   getVariables, replaceVariables, insertOrAssignVariables,
//   eventOn, eventOff, eventEmit, tavern_events, send, rpc, warn, Mvu

export const TAVERN_COMPAT_SHIM_JS = `
// ---- C9: TavernHelper 脚本按钮与扩展桥 ----
const __kdScriptButtons=[];
const getButtonEvent=function(name){return 'script_button_'+String(name??'');};
const getScriptButtons=function(){return __kdScriptButtons.map(function(b){return {name:b.name,visible:b.visible!==false};});};
const appendInexistentScriptButtons=function(param1,param2){
  const arr=Array.isArray(param1)?param1:(Array.isArray(param2)?param2:[]);
  const added=[];
  for(let i=0;i<arr.length;i++){
    const it=arr[i];if(!it||typeof it!=='object')continue;
    const name=typeof it.name==='string'?it.name.trim():'';if(!name)continue;
    if(__kdScriptButtons.some(function(b){return b.name===name;}))continue;
    const entry={name:name,visible:it.visible!==false};
    __kdScriptButtons.push(entry);added.push(entry);
  }
  if(added.length>0)send('script-buttons',{op:'append',buttons:added});
  return getScriptButtons();
};
const replaceScriptButtons=function(param1,param2){
  const arr=Array.isArray(param1)?param1:(Array.isArray(param2)?param2:[]);
  __kdScriptButtons.length=0;
  for(let i=0;i<arr.length;i++){
    const it=arr[i];if(!it||typeof it!=='object')continue;
    const name=typeof it.name==='string'?it.name.trim():'';if(!name)continue;
    __kdScriptButtons.push({name:name,visible:it.visible!==false});
  }
  send('script-buttons',{op:'replace',buttons:getScriptButtons()});
  return getScriptButtons();
};
const updateVariablesWith=function(updater,opts){
  const cur=getVariables(opts);
  if(typeof updater!=='function')return Promise.resolve(cur);
  return Promise.resolve().then(function(){return updater(cur);}).then(function(next){
    const finalVars=(next&&typeof next==='object')?next:cur;
    return replaceVariables(finalVars,opts).then(function(){
      if(!(opts&&opts.type==='global')){
        const snap=getVariables();
        __kdFireEvent('mag_variable_updated',snap);
        __kdFireEvent('mag_variable_update_ended',snap);
      }
      return finalVars;
    });
  });
};
let __kdLastMsgIdCache=-1;
const __kdSyncLastMsgId=function(){rpc('chat-last-id').then(function(n){if(typeof n==='number'&&Number.isInteger(n))__kdLastMsgIdCache=n;}).catch(function(){});};
__kdSyncLastMsgId();
eventOn('message_received',__kdSyncLastMsgId);
eventOn('message_sent',__kdSyncLastMsgId);
eventOn('message_deleted',__kdSyncLastMsgId);
eventOn('chat_id_changed',__kdSyncLastMsgId);
const getLastMessageId=function(){return __kdLastMsgIdCache;};
const setChatMessages=function(messages,opts){
  const arr=Array.isArray(messages)?messages:[];
  return rpc('chat-messages-set',arr,opts&&typeof opts==='object'?opts:{});
};
const createChatMessages=function(messages,opts){
  const arr=Array.isArray(messages)?messages:[];
  return rpc('chat-messages-create',arr,opts&&typeof opts==='object'?opts:{});
};
const deleteChatMessages=function(ids,opts){
  const arr=Array.isArray(ids)?ids:[ids];
  return rpc('chat-messages-delete',arr,opts&&typeof opts==='object'?opts:{});
};
const createLorebookEntries=function(name,list){
  if(!__KD_LOREBOOK__||String(name)!==__KD_LOREBOOK__)return Promise.resolve({created:0,entries:[]});
  return rpc('lorebook-create',String(name),Array.isArray(list)?list:[]);
};
const getCharLorebooks=function(){
  return __KD_LOREBOOK__?{primary:__KD_LOREBOOK__,additional:[]}:{primary:null,additional:[]};
};
const getTokenCountAsync=function(text){
  const s=String(text??'');
  return Promise.resolve(Math.ceil(s.length/3));
};
const generateRaw=function(opts){
  return rpc('generate-raw',opts&&typeof opts==='object'?opts:{});
};
let __kdStCtxCache={chat:[],characters:[],characterId:'',name1:'用户',name2:'',chatMetadata:{}};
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
  get name1(){return __kdStCtxCache.name1;},
  get name2(){return __kdStCtxCache.name2;},
  get chatMetadata(){return __kdStCtxCache.chatMetadata;},
  get extensionSettings(){return __kdGlobals;},
  getContext:__kdGetStContext,
  event_types:tavern_events,
  eventSource:Object.freeze({on:eventOn,off:eventOff,emit:eventEmit,once:function(ev,fn){const w=function(p){eventOff(ev,w);return fn(p);};return eventOn(ev,w);}}),
  saveSettingsDebounced:function(){rpc('global-save',__kdGlobals).catch(function(){});},
  saveMetadata:function(){return Promise.resolve();},
  substituteParams:function(text){return typeof globalThis.substitudeMacros==='function'?globalThis.substitudeMacros(text):String(text??'');},
  executeSlashCommands:function(cmd){return typeof globalThis.triggerSlash==='function'?globalThis.triggerSlash(cmd):Promise.resolve('');},
  callPopup:function(html){try{return Promise.resolve(confirm(String(html??'')));}catch(_e){return Promise.resolve(false);}},
  registerMacro:function(){return undefined;},
  getTokenCountAsync:getTokenCountAsync,
};
const __kdSillyTavernApi=Object.freeze({
  getContext:__kdGetStContext,
  getContextAsync:function(){__kdStCtxFetched=true;return __kdRefreshStContext();},
});
eventOn('chat_id_changed',function(){__kdStCtxFetched=false;});
Object.defineProperty(globalThis,'SillyTavern',{configurable:true,enumerable:true,get:function(){return __kdSillyTavernApi;}});
const SillyTavern=__kdSillyTavernApi;
globalThis.getButtonEvent=getButtonEvent;
globalThis.getScriptButtons=getScriptButtons;
globalThis.appendInexistentScriptButtons=appendInexistentScriptButtons;
globalThis.replaceScriptButtons=replaceScriptButtons;
globalThis.updateVariablesWith=updateVariablesWith;
globalThis.getLastMessageId=getLastMessageId;
globalThis.setChatMessages=setChatMessages;
globalThis.createChatMessages=createChatMessages;
globalThis.deleteChatMessages=deleteChatMessages;
globalThis.createLorebookEntries=createLorebookEntries;
globalThis.getCharLorebooks=getCharLorebooks;
globalThis.getTokenCountAsync=getTokenCountAsync;
globalThis.generateRaw=generateRaw;
`;
