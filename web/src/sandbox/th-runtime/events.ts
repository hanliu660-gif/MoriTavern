// events.ts — JSR v4.13.0 事件常量（9 iframe_events + 82 tavern_events）与跨帧变长事件总线代码生成
import { IFRAME_EVENTS, TAVERN_EVENTS } from '../../utils/tavernRuntimeTypes';

export { IFRAME_EVENTS, TAVERN_EVENTS };

/**
 * 紧凑构建 82 条 tavern_events（77 条值 === key.toLowerCase()，仅 5 条特例覆盖），
 * 运行时生成的对象与 upstream js-slash-runner/src/function/event.ts:185-268 逐键逐值完全一致。
 */
const TAVERN_EVENT_KEYS = Object.keys(TAVERN_EVENTS);
const TAVERN_EVENT_OVERRIDES: Record<string, string> = {};
for (const [k, v] of Object.entries(TAVERN_EVENTS)) {
  if (v !== k.toLowerCase()) TAVERN_EVENT_OVERRIDES[k] = v;
}

const NUMERIC_MSG_EVENTS = [
  TAVERN_EVENTS.MESSAGE_SWIPED,
  TAVERN_EVENTS.MESSAGE_SENT,
  TAVERN_EVENTS.MESSAGE_RECEIVED,
  TAVERN_EVENTS.MESSAGE_EDITED,
  TAVERN_EVENTS.MESSAGE_UPDATED,
  TAVERN_EVENTS.USER_MESSAGE_RENDERED,
  TAVERN_EVENTS.CHARACTER_MESSAGE_RENDERED,
];

/** 生成事件总线与 9+82 常量 JS 源码段（依赖外层 __kdThPost, __kdThWarn, __kdThGetButtonEvent） */
export function buildEventsRuntimeJs(): string {
  const keysStr = JSON.stringify(TAVERN_EVENT_KEYS.join(','));
  const overridesJson = JSON.stringify(TAVERN_EVENT_OVERRIDES);
  const iframeJson = JSON.stringify(IFRAME_EVENTS);
  const numEventsJson = JSON.stringify(NUMERIC_MSG_EVENTS);

  return `
var iframe_events=Object.freeze(${iframeJson});
var tavern_events=(function(){
  var ks=${keysStr}.split(','),ov=${overridesJson},o={};
  for(var i=0;i<ks.length;i++){var k=ks[i];o[k]=ov[k]||k.toLowerCase();}
  return Object.freeze(o);
})();
var __kdNumEv=new Set(${numEventsJson});
var __kdBus=new Map();
function __kdNormalizeArgs(ev,args){
  if(__kdNumEv.has(ev)&&args.length>0){
    var a0=args[0];
    if(typeof a0==='number'&&Number.isFinite(a0)){args=args.slice();args[0]=Math.trunc(a0);}
    else if(typeof a0==='string'&&/^-?\\d+$/.test(a0.trim())){args=args.slice();args[0]=parseInt(a0,10);}
  }
  return args;
}
function __kdListFor(ev,create){
  var l=__kdBus.get(ev);
  if(!l&&create){l=[];__kdBus.set(ev,l);}
  return l;
}
function __kdRemoveEntry(ev,fn){
  var l=__kdBus.get(ev);
  if(!l)return;
  for(var i=l.length-1;i>=0;i--){if(l[i].fn===fn)l.splice(i,1);}
  if(l.length===0)__kdBus.delete(ev);
}
function __kdAddListener(ev,fn,pos,once){
  if(typeof fn!=='function'){var noop=function(){};noop.stop=noop;return noop;}
  var k=String(ev);
  var l=__kdListFor(k,true);
  for(var i=l.length-1;i>=0;i--){if(l[i].fn===fn)l.splice(i,1);}
  var rec={fn:fn,once:!!once};
  if(pos==='first')l.unshift(rec);else l.push(rec);
  var stop=function(){__kdRemoveEntry(k,fn);};
  stop.stop=stop;
  return stop;
}
function eventOn(ev,fn){return __kdAddListener(ev,fn,'last',false);}
function eventOnce(ev,fn){return __kdAddListener(ev,fn,'last',true);}
function eventMakeFirst(ev,fn){return __kdAddListener(ev,fn,'first',false);}
function eventMakeLast(ev,fn){return __kdAddListener(ev,fn,'last',false);}
function eventRemoveListener(ev,fn){__kdRemoveEntry(String(ev),fn);}
var eventOff=eventRemoveListener;
function eventClearEvent(ev){__kdBus.delete(String(ev));}
function eventClearListener(fn){
  __kdBus.forEach(function(_l,ev){__kdRemoveEntry(ev,fn);});
}
function eventClearAll(){__kdBus.clear();}
function __kdDispatchLocal(ev,rawArgs,awaitAll){
  var k=String(ev);
  var l=__kdBus.get(k);
  if(!l||l.length===0)return Promise.resolve();
  var args=__kdNormalizeArgs(k,rawArgs);
  var snap=l.slice();
  var ps=[];
  for(var i=0;i<snap.length;i++){
    var rec=snap[i];
    if(rec.once)__kdRemoveEntry(k,rec.fn);
    if(awaitAll){
      ps.push(Promise.resolve().then((function(f){return function(){return f.apply(null,args);};})(rec.fn)).catch(function(e){__kdThWarn('事件回调出错: '+(e&&e.message?e.message:e));}));
    }else{
      Promise.resolve().then((function(f){return function(){return f.apply(null,args);};})(rec.fn)).catch(function(e){__kdThWarn('事件回调出错: '+(e&&e.message?e.message:e));});
    }
  }
  return awaitAll?Promise.all(ps).then(function(){}):Promise.resolve();
}
function eventEmit(ev){
  var args=Array.prototype.slice.call(arguments,1);
  var k=String(ev);
  __kdThPost('cross-event',{name:k,args:__kdThSafeClone(args)});
  return __kdDispatchLocal(k,args,true);
}
function eventEmitAndWait(ev){
  var args=Array.prototype.slice.call(arguments,1);
  var k=String(ev);
  __kdThPost('cross-event',{name:k,args:__kdThSafeClone(args),wait:true});
  return __kdDispatchLocal(k,args,true);
}
function getButtonEvent(name){
  return 'script_button_'+String(name==null?'':name);
}
function eventOnButton(name,fn){
  var ev=typeof globalThis.getButtonEvent==='function'?globalThis.getButtonEvent(name):getButtonEvent(name);
  return eventOn(ev,fn);
}
globalThis.__kdOnHostCrossEvent=function(name,args){
  var arr=Array.isArray(args)?args:(args===undefined?[]:[args]);
  return __kdDispatchLocal(String(name||''),arr,true);
};
try{if(typeof addEventListener==='function')addEventListener('pagehide',eventClearAll);}catch(_e){}
`;
}
