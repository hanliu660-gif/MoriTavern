// index.ts — 统一 JSR v4.13.0 运行时组装器（服务 /sandbox.html、/resource-frame.html、/render-frame.html 三类沙箱）
import { buildEventsRuntimeJs, IFRAME_EVENTS, TAVERN_EVENTS } from './events';
import { buildVariablesRuntimeJs } from './variables';
import { buildChatWorldbookRuntimeJs } from './chat-worldbook';
import { buildGlobalsUtilRuntimeJs } from './globals-util';
import { buildDomViewportRuntimeJs } from './dom-viewport';
import type { TavernRuntimeSnapshot, UnifiedCompatOptions } from './types';

export * from './types';
export {
  buildChatWorldbookRuntimeJs,
  buildDomViewportRuntimeJs,
  buildEventsRuntimeJs,
  buildGlobalsUtilRuntimeJs,
  buildVariablesRuntimeJs,
  IFRAME_EVENTS,
  TAVERN_EVENTS,
};

function defaultSnapshot(): TavernRuntimeSnapshot {
  return {
    version: '1.13.0',
    sessionId: null,
    characterId: '',
    characterName: '',
    charAvatarPath: '',
    userName: '用户',
    userAvatarPath: '',
    generating: false,
    currentMessageId: -1,
    lastMessageId: -1,
    iframeName: 'TH-frame',
    scriptId: 'kedai-script',
    messages: [],
    variables: {
      global: {},
      preset: {},
      character: {},
      chat: {},
      script: {},
      extension: {},
    },
    mvu: { stat_data: {}, display_data: {} },
    worldbooks: {
      all: [],
      global: [],
      char: { primary: null, additional: [] },
      chat: null,
    },
    characters: [],
    chatMetadata: {},
  };
}

/**
 * 构建可注入到三类隔离 iframe（sandbox / resource-frame / render-frame）的统一 JSR v4.13.0 兼容层脚本。
 * - 自动读取 `window.__KD_RUNTIME_SNAPSHOT__`（由模板在 boot 时写入）并与 `opts.snapshot` 合并；
 * - 暴露统一的 `window.*`、`window.TavernHelper.*`、`window.Mvu`、`window.SillyTavern` Proxy；
 * - 注册 `window.__kdOnHostSyncDelta`、`window.__kdOnHostCrossEvent`、`window.__kdOnHostGlobalInit`、`window.__kdOnSlashResult`。
 */
export function buildUnifiedCompatScript(opts: UnifiedCompatOptions): string {
  const mode = opts.mode;
  const channel = JSON.stringify(opts.channel);
  const nonceExpr = opts.nonce !== undefined ? JSON.stringify(opts.nonce) : `(typeof bootNonce==='string'?bootNonce:'')`;
  const seedJson = JSON.stringify(opts.snapshot ?? defaultSnapshot()).replace(/</g, '\\u003c');
  const installDom = opts.installDomViewport ?? (mode !== 'sandbox');

  return `(function(){
'use strict';
var __KD_MODE=${JSON.stringify(mode)};
var __KD_CH=${channel};
var __kdGetNonce=function(){return ${nonceExpr};};
var __kdParentRef=typeof globalThis.__kdSendTarget!=='undefined'?globalThis.__kdSendTarget:(typeof REAL_PARENT!=='undefined'?REAL_PARENT:(typeof globalThis.__kdRealParent!=='undefined'?globalThis.__kdRealParent:parent));
function __kdThSafeClone(v){
  if(v===null||v===undefined||typeof v!=='object')return v;
  try{return JSON.parse(JSON.stringify(v));}catch(_e){return Array.isArray(v)?[]:{};}
}
function __kdThPost(type,extra){
  try{
    var msg=Object.assign({channel:__KD_CH,nonce:__kdGetNonce(),type:type},extra||{});
    if(__kdParentRef&&typeof __kdParentRef.postMessage==='function')__kdParentRef.postMessage(msg,'*');
  }catch(_e){}
}
function __kdThWarn(m){
  if(typeof globalThis.__kdSandboxWarn==='function'){try{globalThis.__kdSandboxWarn(String(m));return;}catch(_e){}}
  __kdThPost('warn',{message:String(m)});
}
function __kdThCallHost(op,args){
  if(typeof globalThis.__kdSandboxRpc==='function'){
    return globalThis.__kdSandboxRpc.apply(null,[op].concat(args||[]));
  }
  if(typeof globalThis.__kdResourceTavernCall==='function'){
    return globalThis.__kdResourceTavernCall(op,args);
  }
  return Promise.resolve(null);
}
function __kdThPersistGlobal(obj){
  if(typeof globalThis.__kdSandboxRpc==='function'){
    globalThis.__kdSandboxRpc('global-save',obj).catch(function(){});
  }
}
var __kdSeed=JSON.parse(${JSON.stringify(seedJson)});
var __kdIncoming=(typeof globalThis.__KD_RUNTIME_SNAPSHOT__==='object'&&globalThis.__KD_RUNTIME_SNAPSHOT__)?globalThis.__KD_RUNTIME_SNAPSHOT__:null;
var __kdState=Object.assign({},__kdSeed,__kdIncoming||{});
if(!__kdState.variables||typeof __kdState.variables!=='object')__kdState.variables={global:{},preset:{},character:{},chat:{},script:{},extension:{}};
if(!__kdState.mvu||typeof __kdState.mvu!=='object')__kdState.mvu={stat_data:{},display_data:{}};
if(!__kdState.worldbooks||typeof __kdState.worldbooks!=='object')__kdState.worldbooks={all:[],global:[],char:{primary:null,additional:[]},chat:null};
if(!Array.isArray(__kdState.messages))__kdState.messages=[];
var __kdPrevTh=(globalThis.TavernHelper&&typeof globalThis.TavernHelper==='object')?globalThis.TavernHelper:{};
${buildEventsRuntimeJs()}
${buildVariablesRuntimeJs()}
${buildChatWorldbookRuntimeJs()}
${buildGlobalsUtilRuntimeJs()}
${buildDomViewportRuntimeJs()}
if(__kdState.mvu&&__kdIsPlain(__kdState.mvu.stat_data)&&Object.keys(__kdState.mvu.stat_data).length>0){
  var __kdPreUnwrapped=Boolean(__kdState.mvu.mvuUnwrapped);
  __kdState.mvu.stat_data=__kdPreUnwrapped?__kdClone(__kdState.mvu.stat_data):__kdUnwrapStat(__kdClone(__kdState.mvu.stat_data));
  __kdState.mvu.display_data=__kdPreUnwrapped?__kdClone(__kdIsPlain(__kdState.mvu.display_data)?__kdState.mvu.display_data:__kdState.mvu.stat_data):__kdUnwrapStat(__kdClone(__kdIsPlain(__kdState.mvu.display_data)?__kdState.mvu.display_data:__kdState.mvu.stat_data));
  if(!__kdIsPlain(__kdState.mvu.delta_data))__kdState.mvu.delta_data={};
  if(!__kdIsPlain(__kdState.mvu.schema))__kdState.mvu.schema={type:'object',properties:{}};
  if(!__kdIsPlain(__kdState.mvu.initialized_lorebooks))__kdState.mvu.initialized_lorebooks={};
  if(!__kdIsPlain(__kdState.variables.chat.stat_data)){
    __kdState.variables.chat.stat_data=__kdClone(__kdState.mvu.stat_data);
    __kdState.variables.chat.display_data=__kdClone(__kdState.mvu.display_data);
    __kdState.variables.chat.delta_data=__kdClone(__kdState.mvu.delta_data);
    __kdState.variables.chat.schema=__kdClone(__kdState.mvu.schema);
    __kdState.variables.chat.initialized_lorebooks=__kdClone(__kdState.mvu.initialized_lorebooks);
  }
}
var __kdUnifiedTh=Object.assign({},__kdPrevTh,{
  iframe_events:iframe_events,
  tavern_events:tavern_events,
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
  eventOnButton:eventOnButton,
  getVariables:getVariables,
  getVariable:getVariable,
  getAllVariables:getAllVariables,
  replaceVariables:replaceVariables,
  updateVariablesWith:updateVariablesWith,
  insertOrAssignVariables:insertOrAssignVariables,
  insertVariables:insertVariables,
  deleteVariable:deleteVariable,
  registerVariableSchema:registerVariableSchema,
  registerMvuSchema:registerMvuSchema,
  getChatMessages:getChatMessages,
  setChatMessages:setChatMessages,
  setChatMessage:setChatMessage,
  createChatMessages:createChatMessages,
  deleteChatMessages:deleteChatMessages,
  updateChatMessagesWith:updateChatMessagesWith,
  getLastMessageId:getLastMessageId,
  getCurrentMessageId:getCurrentMessageId,
  getWorldbookNames:getWorldbookNames,
  getGlobalWorldbookNames:getGlobalWorldbookNames,
  getAllEnabledWorldbookNames:getAllEnabledWorldbookNames,
  getCharWorldbookNames:getCharWorldbookNames,
  getChatWorldbookName:getChatWorldbookName,
  getWorldbook:getWorldbook,
  replaceWorldbook:replaceWorldbook,
  updateWorldbookWith:updateWorldbookWith,
  createWorldbookEntries:createWorldbookEntries,
  deleteWorldbookEntries:deleteWorldbookEntries,
  getLorebooks:getLorebooks,
  getCharLorebooks:getCharLorebooks,
  getCurrentCharPrimaryLorebook:getCurrentCharPrimaryLorebook,
  getChatLorebook:getChatLorebook,
  getLorebookEntries:getLorebookEntries,
  setLorebookEntries:setLorebookEntries,
  createLorebookEntries:createLorebookEntries,
  replaceLorebookEntries:replaceLorebookEntries,
  updateLorebookEntriesWith:updateLorebookEntriesWith,
  initializeGlobal:initializeGlobal,
  waitGlobalInitialized:waitGlobalInitialized,
  errorCatched:errorCatched,
  getTavernHelperVersion:getTavernHelperVersion,
  getFrontendVersion:getFrontendVersion,
  getTavernVersion:getTavernVersion,
  getIframeName:getIframeName,
  getMessageId:getMessageId,
  reloadIframe:reloadIframe,
  isInstalledExtension:isInstalledExtension,
  getTavernHelperExtensionId:getTavernHelperExtensionId,
  getExtensionType:getExtensionType,
  substitudeMacros:substitudeMacros,
  substituteMacros:substituteMacros,
  triggerSlash:triggerSlash,
  triggerSlashWithResult:triggerSlashWithResult,
  builtin:__kdBuiltin,
});
var __kdExports={
  iframe_events:iframe_events,
  tavern_events:tavern_events,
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
  eventOnButton:eventOnButton,
  getVariables:getVariables,
  getVariable:getVariable,
  getAllVariables:getAllVariables,
  replaceVariables:replaceVariables,
  updateVariablesWith:updateVariablesWith,
  insertOrAssignVariables:insertOrAssignVariables,
  insertVariables:insertVariables,
  deleteVariable:deleteVariable,
  registerVariableSchema:registerVariableSchema,
  registerMvuSchema:registerMvuSchema,
  getChatMessages:getChatMessages,
  setChatMessages:setChatMessages,
  setChatMessage:setChatMessage,
  createChatMessages:createChatMessages,
  deleteChatMessages:deleteChatMessages,
  updateChatMessagesWith:updateChatMessagesWith,
  getLastMessageId:getLastMessageId,
  getCurrentMessageId:getCurrentMessageId,
  getWorldbookNames:getWorldbookNames,
  getGlobalWorldbookNames:getGlobalWorldbookNames,
  getAllEnabledWorldbookNames:getAllEnabledWorldbookNames,
  getCharWorldbookNames:getCharWorldbookNames,
  getChatWorldbookName:getChatWorldbookName,
  getWorldbook:getWorldbook,
  replaceWorldbook:replaceWorldbook,
  updateWorldbookWith:updateWorldbookWith,
  createWorldbookEntries:createWorldbookEntries,
  deleteWorldbookEntries:deleteWorldbookEntries,
  getLorebooks:getLorebooks,
  getCharLorebooks:getCharLorebooks,
  getCurrentCharPrimaryLorebook:getCurrentCharPrimaryLorebook,
  getChatLorebook:getChatLorebook,
  getLorebookEntries:getLorebookEntries,
  setLorebookEntries:setLorebookEntries,
  createLorebookEntries:createLorebookEntries,
  replaceLorebookEntries:replaceLorebookEntries,
  updateLorebookEntriesWith:updateLorebookEntriesWith,
  initializeGlobal:initializeGlobal,
  waitGlobalInitialized:waitGlobalInitialized,
  errorCatched:errorCatched,
  getTavernHelperVersion:getTavernHelperVersion,
  getFrontendVersion:getFrontendVersion,
  getTavernVersion:getTavernVersion,
  getIframeName:getIframeName,
  getMessageId:getMessageId,
  reloadIframe:reloadIframe,
  isInstalledExtension:isInstalledExtension,
  getTavernHelperExtensionId:getTavernHelperExtensionId,
  getExtensionType:getExtensionType,
  substitudeMacros:substitudeMacros,
  substituteMacros:substituteMacros,
  triggerSlash:triggerSlash,
  triggerSlashWithResult:triggerSlashWithResult,
  Mvu:Mvu,
  TavernHelper:__kdUnifiedTh,
};
var __kdExpKeys=Object.keys(__kdExports);
for(var __ei=0;__ei<__kdExpKeys.length;__ei++){
  var __ek=__kdExpKeys[__ei];
  globalThis[__ek]=__kdExports[__ek];
}
Object.defineProperty(globalThis,'SillyTavern',{configurable:true,enumerable:true,get:function(){return __kdStProxy;}});
if(__kdState.sharedGlobals&&__kdIsPlain(__kdState.sharedGlobals)){
  var __sgk=Object.keys(__kdState.sharedGlobals);
  for(var __si=0;__si<__sgk.length;__si++){
    var __sn=__sgk[__si];
    if(!Object.prototype.hasOwnProperty.call(globalThis,__sn))globalThis[__sn]=__kdState.sharedGlobals[__sn];
  }
}
${installDom ? '__kdInstallUnifiedDomViewport();' : '__kdUpdateAvatarCss();'}
})();`;
}
