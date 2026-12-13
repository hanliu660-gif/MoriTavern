// boot-script.ts — 沙箱 boot 文档字符串生成(sandboxScript:变量快照/兼容 API/jQuery 子集/事件总线等沙箱内代码的代码生成)
import type { MvuVariables } from '../mvu/variables';
import type { TavernRuntimeSnapshot } from '../utils/tavernRuntimeTypes';
import { stripEsmSyntax } from '../utils/htmlCompat';
import { CHANNEL, cloneData, type ContainerGeo, type ScriptSegment } from './protocol';
import { MESSAGE_BUS_SCRIPT } from './boot/message-bus';
import { getRuntimeCompatScript } from './boot/runtime-compat';
import { getJqueryCoreScript } from './boot/jquery-core';
import { JQUERY_WINDOW_SCRIPT } from './boot/jquery-window';
import { JQUERY_METHODS_SCRIPT } from './boot/jquery-methods';
import { getMvuTavernScript } from './boot/mvu-tavern';
import { getSharedBridgeScript } from './boot/shared-bridge';

/**
 * 沙箱 iframe 内容。除基本变量/通信外,内联补全 MagVarUpdate + JSR v4.13.0 兼容 API。
 *
 * code 两种形态:
 *   - string:单段(消息级),用户代码包在 async IIFE 里尾部执行;
 *   - ScriptSegment[]:多段(卡级合并单 realm),每段按独立 <script> 注入，
 *     并在每段 IIFE 内绑定独立词法作用域的 getScriptId / getScriptName / getScriptInfo /
 *     getButtonEvent / getScriptButtons / appendInexistentScriptButtons / replaceScriptButtons。
 */
export function sandboxScript(
  code: string | ScriptSegment[],
  nonce: string,
  variables: MvuVariables,
  globals: Record<string, unknown> = {},
  storage: Record<string, string> = {},
  geo: ContainerGeo | undefined = undefined,
  idMap: Record<string, unknown> = {},
  lorebookName: string | null = null,
  sharedGlobals: Record<string, unknown> = {},
  controls: Array<Record<string, unknown>> = [],
  runtimeSnapshot: TavernRuntimeSnapshot | null = null,
): string {
  const segments = typeof code === 'string' ? null : code;
  const escapedCode =
    segments === null ? stripEsmSyntax(code as string).replace(/<\/script/gi, '<\\/script') : '';
  const initialData = JSON.stringify(cloneData(variables)).replace(/</g, '\\u003c');
  const initialGlobals = JSON.stringify(cloneData(globals)).replace(/</g, '\\u003c');
  const initialStorage = JSON.stringify(cloneData(storage)).replace(/</g, '\\u003c');
  const initialGeo = JSON.stringify(geo ?? null).replace(/</g, '\\u003c');
  const initialMirror = JSON.stringify(cloneData(idMap)).replace(/</g, '\\u003c');
  const initialControls = JSON.stringify(cloneData(controls)).replace(/</g, '\\u003c');
  const initialLorebook = JSON.stringify(lorebookName ?? null);
  const initialNonce = JSON.stringify(nonce);
  const initialShared = JSON.stringify(cloneData(sharedGlobals)).replace(/</g, '\\u003c');
  const initialRuntimeSnap = JSON.stringify(runtimeSnapshot ? cloneData(runtimeSnapshot) : null).replace(/</g, '\\u003c');
  const segmentsJson = JSON.stringify(
    (segments ?? []).map((s, idx) => ({
      id: typeof s?.id === 'string' && s.id.trim() ? s.id.trim() : `script-${idx}`,
      name: String(s?.name ?? ''),
      info: typeof s?.info === 'string' ? s.info : '',
      buttons: Array.isArray(s?.buttons) ? s.buttons : [],
      code: stripEsmSyntax(String(s?.code ?? '')),
    })),
  ).replace(/</g, '\\u003c');
  const runUserCode = segments === null
    ? `(async()=>{try{
const __kdInlineEval=function(__c,__e){var event=__e;return eval(__c);};
window.__kdEvalInline=__kdInlineEval;globalThis.__kdEvalInline=__kdInlineEval;
${escapedCode}
;await flush();__kdSharedStart();send('done')}catch(error){send('error',{message:error instanceof Error?(error.stack||error.message):String(error)})}})();`
    : `window.__kdScriptName='';window.__kdScriptId='kedai-script';window.__kdScriptInfo='';
const __kdSegPrefix=function(){return window.__kdScriptName?'[卡脚本 '+window.__kdScriptName+'] ':'';};
addEventListener('error',function(e){
  const em=(e&&e.error&&(e.error.stack||e.error.message))||(e&&e.message)||'未知错误';
  send('warn',{message:__kdSegPrefix()+em});
});
addEventListener('unhandledrejection',function(e){
  const r=e?e.reason:null;
  send('warn',{message:__kdSegPrefix()+'未处理的 Promise 拒绝: '+(r&&r.message?r.message:String(r))});
});
const __kdSegments=JSON.parse(${JSON.stringify(segmentsJson)});
for(let __i=0;__i<__kdSegments.length;__i++){
  const __seg=__kdSegments[__i];
  const __segId=String(__seg.id||('script-'+__i));
  const __segName=String(__seg.name||'');
  const __segInfo=String(__seg.info||'');
  if(Array.isArray(__seg.buttons)&&__seg.buttons.length>0){
    __kdScriptBtnMap.set(__segId,__seg.buttons.map(function(b){return {name:String(b.name||''),visible:b.visible!==false,scriptId:__segId};}));
  }
  const __tag=document.createElement('script');
  __tag.textContent='window.__kdScriptId='+JSON.stringify(__segId)+';window.__kdScriptName='+JSON.stringify(__segName)+';window.__kdScriptInfo='+JSON.stringify(__segInfo)+';';
  document.head.appendChild(__tag);
  const __s=document.createElement('script');
  const __scopedHeader=
    'const window=globalThis.__kdScriptWin||globalThis,self=window,top=window,parent=globalThis.__kdParentProxy||window;'
    +'const getScriptId=function(){return '+JSON.stringify(__segId)+';};'
    +'const getScriptName=function(){return '+JSON.stringify(__segName)+';};'
    +'const getScriptInfo=function(){return '+JSON.stringify(__segInfo)+';};'
    +'const getButtonEvent=function(n){return __kdMakeBtnEvent('+JSON.stringify(__segId)+',n);};'
    +'const getScriptButtons=function(id){return __kdGetBtnsFor(id||'+JSON.stringify(__segId)+');};'
    +'const appendInexistentScriptButtons=function(a,b){return __kdAppendBtnsFor('+JSON.stringify(__segId)+',a,b);};'
    +'const replaceScriptButtons=function(a,b){return __kdReplaceBtnsFor('+JSON.stringify(__segId)+',a,b);};'
    +'const eventOnButton=function(n,fn){return eventOn(getButtonEvent(n),fn);};'
    +'const __kdInlineEval=function(__c,__e){var event=__e;return eval(__c);};window.__kdEvalInline=__kdInlineEval;\\n';
  __s.textContent='(async()=>{try{\\n'+__scopedHeader+__seg.code
    +'\\n}catch(__e){send(\\'warn\\',{message:'+JSON.stringify('[卡脚本 '+__segName+'] 执行失败: ')+'+(__e&&(__e.stack||__e.message)||String(__e))});}})();';
  document.head.appendChild(__s);
}
window.__kdScriptName='';window.__kdScriptId='kedai-script';window.__kdScriptInfo='';
(async()=>{try{await flush();__kdSharedStart();send('done')}catch(error){send('error',{message:__kdSegPrefix()+(error instanceof Error?(error.stack||error.message):String(error))})}})();`;
  const preamble = `'use strict';
const CHANNEL=${JSON.stringify(CHANNEL)}, NONCE=${initialNonce};
const variables=JSON.parse(${JSON.stringify(initialData)});
const __kdGlobals=JSON.parse(${JSON.stringify(initialGlobals)});
const __kdSavedLocal=JSON.parse(${JSON.stringify(initialStorage)});
let __kdRuntimeSnap=JSON.parse(${JSON.stringify(initialRuntimeSnap)});
const __KD_LOREBOOK__=${initialLorebook};
`;

  return [
    preamble,
    MESSAGE_BUS_SCRIPT,
    getRuntimeCompatScript(initialGeo),
    getJqueryCoreScript(initialMirror, initialControls),
    JQUERY_WINDOW_SCRIPT,
    JQUERY_METHODS_SCRIPT,
    getMvuTavernScript(segments !== null),
    getSharedBridgeScript(initialShared),
    runUserCode,
    '\n',
  ].join('');
}
