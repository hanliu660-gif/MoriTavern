// variables.ts — JSR v4.13.0 同步 7 作用域变量镜像与完整 MVU 兼容层代码生成
import { MVU_INLINE_ENGINE_JS, MVU_SCHEMA_ENGINE_JS } from '../mvu-inline-engine';

/**
 * 生成 7 作用域同步变量 API JS 源码段：
 * - getVariables(option?) 同步深拷贝
 * - getAllVariables() 同步按 global < preset < character < chat < message < script 合并（兼容 MVU）
 * - replaceVariables(vars, option?) 同步替换 + 异步落盘（保留 __kdBootStatKeys 根键守卫）
 * - updateVariablesWith(updater, option?) 同步返回或按 thenable 返回 Promise
 * - insertOrAssignVariables(vars, option?) 同步深合并（数组覆盖语义）
 * - insertVariables(vars, option?) 同步非覆盖深合并（已有键优先）
 * - deleteVariable(path, option?) 同步点/括号路径删除并返回 { variables, delete_occurred }
 */
export function buildVariablesRuntimeJs(): string {
  return `
var __kdVarForbid=new Set(['__proto__','constructor','prototype']);
function __kdIsPlain(v){
  if(!v||typeof v!=='object'||Array.isArray(v))return false;
  if(Object.prototype.toString.call(v)!=='[object Object]')return false;
  var p=Object.getPrototypeOf(v);
  return p===null||Object.getPrototypeOf(p)===null;
}
function __kdClone(v){
  if(v===null||v===undefined||typeof v!=='object')return v;
  try{if(typeof structuredClone==='function')return structuredClone(v);}catch(_e){}
  try{return JSON.parse(JSON.stringify(v));}catch(_e){return Array.isArray(v)?v.slice():Object.assign({},v);}
}
function __kdUnwrapStat(v){
  if(Array.isArray(v)){
    if(v.length===2&&typeof v[1]==='string')return v[0];
    return v.map(__kdUnwrapStat);
  }
  if(__kdIsPlain(v)){var o={};var ks=Object.keys(v);for(var i=0;i<ks.length;i++)o[ks[i]]=__kdUnwrapStat(v[ks[i]]);return o;}
  return v;
}
function __kdMergeReplace(dst,src){
  if(!__kdIsPlain(dst))dst={};
  if(!__kdIsPlain(src))return dst;
  var ks=Object.keys(src);
  for(var i=0;i<ks.length;i++){
    var k=ks[i];
    if(__kdVarForbid.has(k))continue;
    var sv=src[k];
    if(sv===undefined)continue;
    if(Array.isArray(sv)){dst[k]=__kdClone(sv);}
    else if(__kdIsPlain(sv)&&__kdIsPlain(dst[k])){dst[k]=__kdMergeReplace(dst[k],sv);}
    else if(__kdIsPlain(sv)){dst[k]=__kdMergeReplace({},sv);}
    else{dst[k]=sv;}
  }
  return dst;
}
function __kdToVarPath(p){
  if(Array.isArray(p))return p.map(String).filter(Boolean);
  if(typeof p==='number')return [String(p)];
  if(typeof p!=='string'||!p)return [];
  var out=[],re=/[^.[\\]]+|\\[(?:'([^']*)'|"([^"]*)"|([^\\]]*))\\]/g,m;
  while((m=re.exec(p))!==null){var s=m[1]!=null?m[1]:(m[2]!=null?m[2]:(m[3]!=null?m[3]:m[0]));if(s!=='')out.push(s);}
  return out;
}
function __kdVarGetPath(obj,path){
  var segs=__kdToVarPath(path);
  if(segs.length===0)return path===''?obj:undefined;
  var cur=obj;
  for(var i=0;i<segs.length;i++){
    if(__kdVarForbid.has(segs[i])||cur===null||cur===undefined||typeof cur!=='object')return undefined;
    cur=cur[segs[i]];
  }
  return cur;
}
function __kdVarUnsetPath(obj,path){
  var segs=__kdToVarPath(path);
  if(segs.length===0||!obj||typeof obj!=='object')return false;
  for(var i=0;i<segs.length;i++){if(__kdVarForbid.has(segs[i]))return false;}
  var cur=obj;
  for(var j=0;j<segs.length-1;j++){
    if(cur===null||cur===undefined||typeof cur!=='object')return false;
    if(!Object.prototype.hasOwnProperty.call(cur,segs[j]))return false;
    cur=cur[segs[j]];
  }
  if(cur===null||cur===undefined||typeof cur!=='object')return false;
  var last=segs[segs.length-1];
  if(!Object.prototype.hasOwnProperty.call(cur,last))return false;
  return delete cur[last];
}
var __kdVarSchemas={};
function registerVariableSchema(schema,opt){
  if(opt&&opt.type)__kdVarSchemas[opt.type]=schema;
}
${MVU_SCHEMA_ENGINE_JS}
function __kdResolveMsgForVar(mid){
  var msgs=__kdState.messages||[];
  if(msgs.length===0)return null;
  if(mid===undefined||mid==='latest'){
    for(var i=msgs.length-1;i>=0;i--){if(!msgs[i].is_hidden)return msgs[i];}
    return msgs[msgs.length-1];
  }
  var n=Number(mid);
  if(!Number.isInteger(n))return null;
  var idx=n<0?msgs.length+n:n;
  if(idx<0||idx>=msgs.length)return null;
  return msgs[idx];
}
function __kdActiveScriptId(opt){
  if(opt&&typeof opt.script_id==='string'&&opt.script_id)return opt.script_id;
  return typeof globalThis.getScriptId==='function'?String(globalThis.getScriptId()||'kedai-script'):(__kdState.scriptId||'kedai-script');
}
function __kdReadScopeRef(opt){
  var o=opt&&typeof opt==='object'?opt:{type:'chat'};
  var t=o.type||'chat';
  var v=__kdState.variables;
  if(t==='global')return v.global||(v.global={});
  if(t==='preset')return v.preset||(v.preset={});
  if(t==='character')return v.character||(v.character={});
  if(t==='script'){
    var sid=__kdActiveScriptId(o);
    if(!v.script)v.script={};
    if(!v.script[sid])v.script[sid]={};
    return v.script[sid];
  }
  if(t==='extension'){
    var eid=String(o.extension_id||'default');
    if(!v.extension)v.extension={};
    if(!v.extension[eid])v.extension[eid]={};
    return v.extension[eid];
  }
  if(t==='message'){
    var msg=__kdResolveMsgForVar(o.message_id);
    if(!msg)return {};
    var sw=typeof msg.swipe_id==='number'?msg.swipe_id:0;
    if(!Array.isArray(msg.swipes_data))msg.swipes_data=[msg.data&&__kdIsPlain(msg.data)?msg.data:{}];
    if(!msg.swipes_data[sw]||typeof msg.swipes_data[sw]!=='object')msg.swipes_data[sw]={};
    return msg.swipes_data[sw];
  }
  return v.chat||(v.chat={});
}
var __kdBootMvuKeys=(function(){
  try{
    var s=__kdState.mvu&&__kdState.mvu.stat_data;
    return __kdIsPlain(s)?Object.keys(s):[];
  }catch(_e){return [];}
})();
function __kdCanPushMvu(stat){
  if(__kdBootMvuKeys.length===0)return true;
  if(!__kdIsPlain(stat))return false;
  var ks=Object.keys(stat);
  if(ks.length===0)return false;
  for(var i=0;i<__kdBootMvuKeys.length;i++){if(!(__kdBootMvuKeys[i] in stat))return false;}
  return true;
}
function __kdPushMvuToHost(stat,disp,delta,schema,books){
  if(!__kdCanPushMvu(stat))return;
  var cleanStat=__kdClone(stat);
  var cleanDisp=__kdClone(__kdIsPlain(disp)?disp:stat);
  var cleanDelta=__kdIsPlain(delta)?__kdClone(delta):{};
  var cleanSchema=__kdIsPlain(schema)?__kdClone(schema):(__kdState.mvu.schema||{type:'object',properties:{}});
  var cleanBooks=__kdIsPlain(books)?__kdClone(books):(__kdState.mvu.initialized_lorebooks||{});
  __kdState.mvu.stat_data=cleanStat;
  __kdState.mvu.display_data=cleanDisp;
  __kdState.mvu.delta_data=cleanDelta;
  __kdState.mvu.schema=cleanSchema;
  __kdState.mvu.initialized_lorebooks=cleanBooks;
  __kdThPost('mvu-replace',{data:{stat_data:cleanStat,display_data:cleanDisp,delta_data:cleanDelta,schema:cleanSchema,initialized_lorebooks:cleanBooks}});
}
function __kdPersistScope(opt,nextObj){
  var o=opt&&typeof opt==='object'?opt:{type:'chat'};
  var t=o.type||'chat';
  var payload={scope:t,variables:__kdThSafeClone(nextObj)};
  if(t==='message')payload.message_id=o.message_id===undefined?'latest':o.message_id;
  if(t==='script')payload.script_id=__kdActiveScriptId(o);
  if(t==='extension')payload.extension_id=String(o.extension_id||'default');
  __kdThPost('vars-sync',payload);
  if(t==='global'){
    __kdThPersistGlobal(nextObj);
  }else if(t==='chat'||t==='message'){
    if(__kdIsPlain(nextObj)&&__kdIsPlain(nextObj.stat_data)){
      __kdPushMvuToHost(nextObj.stat_data,__kdIsPlain(nextObj.display_data)?nextObj.display_data:nextObj.stat_data);
    }else if(t==='chat'&&__kdBootMvuKeys.length>0&&__kdCanPushMvu(nextObj)){
      __kdPushMvuToHost(nextObj,nextObj);
    }
  }
}
function getVariables(opt){
  return __kdClone(__kdReadScopeRef(opt));
}
function getVariable(path,opt){
  return __kdVarGetPath(getVariables(opt),path);
}
function getAllVariables(){
  var v=__kdState.variables;
  var out={};
  __kdMergeReplace(out,v.global||{});
  __kdMergeReplace(out,v.preset||{});
  __kdMergeReplace(out,v.character||{});
  __kdMergeReplace(out,v.chat||{});
  var msgs=__kdState.messages||[];
  var maxIdx=typeof __kdState.currentMessageId==='number'&&__kdState.currentMessageId>=0
    ?Math.min(__kdState.currentMessageId,msgs.length-1)
    :msgs.length-1;
  for(var i=0;i<=maxIdx;i++){
    var m=msgs[i];
    if(!m)continue;
    var sw=typeof m.swipe_id==='number'?m.swipe_id:0;
    var mv=(Array.isArray(m.swipes_data)&&m.swipes_data[sw])||m.data;
    if(__kdIsPlain(mv))__kdMergeReplace(out,mv);
  }
  var sid=__kdActiveScriptId();
  if(v.script&&__kdIsPlain(v.script[sid]))__kdMergeReplace(out,v.script[sid]);
  if(__kdIsPlain(__kdState.mvu&&__kdState.mvu.stat_data)&&(Object.keys(__kdState.mvu.stat_data).length>0||__kdIsPlain(out.stat_data))){
    if(!__kdIsPlain(out.stat_data))out.stat_data=__kdClone(__kdState.mvu.stat_data);
    if(!__kdIsPlain(out.display_data))out.display_data=__kdClone(__kdState.mvu.display_data||__kdState.mvu.stat_data);
    if(!__kdIsPlain(out.delta_data))out.delta_data={};
  }
  return out;
}
function replaceVariables(vars,opt){
  var o=opt&&typeof opt==='object'?opt:{type:'chat'};
  var t=o.type||'chat';
  var next=__kdIsPlain(vars)?__kdClone(vars):{};
  var v=__kdState.variables;
  if(t==='global')v.global=next;
  else if(t==='preset')v.preset=next;
  else if(t==='character')v.character=next;
  else if(t==='script'){if(!v.script)v.script={};v.script[__kdActiveScriptId(o)]=next;}
  else if(t==='extension'){if(!v.extension)v.extension={};v.extension[String(o.extension_id||'default')]=next;}
  else if(t==='message'){
    var msg=__kdResolveMsgForVar(o.message_id);
    if(msg){
      var sw=typeof msg.swipe_id==='number'?msg.swipe_id:0;
      if(!Array.isArray(msg.swipes_data))msg.swipes_data=[];
      msg.swipes_data[sw]=next;
      msg.data=next;
    }
  }else{
    v.chat=next;
  }
  __kdPersistScope(o,next);
}
function updateVariablesWith(updater,opt){
  var o=opt&&typeof opt==='object'?opt:{type:'chat'};
  var cur=getVariables(o);
  if(typeof updater!=='function')return cur;
  var res=updater(cur);
  if(res&&typeof res.then==='function'){
    return res.then(function(resolved){
      var finalVars=__kdIsPlain(resolved)?resolved:cur;
      replaceVariables(finalVars,o);
      return getVariables(o);
    });
  }
  var finalVars=__kdIsPlain(res)?res:cur;
  replaceVariables(finalVars,o);
  return getVariables(o);
}
function insertOrAssignVariables(vars,opt){
  var o=opt&&typeof opt==='object'?opt:{type:'chat'};
  var patch=__kdIsPlain(vars)?vars:{};
  return updateVariablesWith(function(oldVars){
    var merged=__kdMergeReplace(oldVars,patch);
    if((o.type||'chat')==='chat'&&!__kdIsPlain(patch.stat_data)&&__kdIsPlain(merged.stat_data)&&__kdBootMvuKeys.length>0){
      __kdMergeReplace(merged.stat_data,patch);
    }
    return merged;
  },o);
}
function insertVariables(vars,opt){
  var o=opt&&typeof opt==='object'?opt:{type:'chat'};
  var defaults=__kdIsPlain(vars)?vars:{};
  return updateVariablesWith(function(oldVars){
    return __kdMergeReplace(__kdMergeReplace({},defaults),oldVars);
  },o);
}
function deleteVariable(path,opt){
  var o=opt&&typeof opt==='object'?opt:{type:'chat'};
  var occurred=false;
  var vars=updateVariablesWith(function(oldVars){
    occurred=__kdVarUnsetPath(oldVars,path);
    return oldVars;
  },o);
  return {variables:vars,delete_occurred:occurred};
}
${MVU_INLINE_ENGINE_JS}
var __kdMvuEvents=__kdMeEvents;
function __kdMvuSnapshotView(opt){
  if(opt&&opt.type==='message'){
    var msg=__kdResolveMsgForVar(opt.message_id);
    if(msg){
      var sw=typeof msg.swipe_id==='number'?msg.swipe_id:0;
      var md=(Array.isArray(msg.swipes_data)&&__kdIsPlain(msg.swipes_data[sw]))?msg.swipes_data[sw]:(__kdIsPlain(msg.data)?msg.data:null);
      if(md&&__kdIsPlain(md.stat_data))return __kdMeNormMvu(md,__kdState.mvu);
    }
  }
  var c=getVariables({type:'chat'});
  var st=__kdIsPlain(c.stat_data)?c.stat_data:__kdClone(__kdState.mvu.stat_data||{});
  var dp=__kdIsPlain(c.display_data)?c.display_data:__kdClone(__kdState.mvu.display_data||st);
  var dl=__kdIsPlain(c.delta_data)?c.delta_data:__kdClone(__kdState.mvu.delta_data||{});
  var sc=__kdIsPlain(c.schema)?c.schema:__kdClone(__kdState.mvu.schema||{type:'object',properties:{}});
  var bk=__kdIsPlain(c.initialized_lorebooks)?c.initialized_lorebooks:__kdClone(__kdState.mvu.initialized_lorebooks||{});
  return Object.assign({},c,{stat_data:st,display_data:dp,delta_data:dl,schema:sc,initialized_lorebooks:bk});
}
function __kdReplaceMvu(data,opt){
  if(!data||typeof data!=='object')return Promise.resolve();
  var before=__kdMvuSnapshotView(opt);
  var next=__kdMeNormMvu(data);
  if(__kdMeSchemas.length>0||__kdMeHasConstraints(next.schema)){
    next.stat_data=__kdMeApplySchemas(next.stat_data,before.stat_data,next.schema);
  }
  if(!__kdIsPlain(data.delta_data)||Object.keys(next.delta_data).length===0){
    next.delta_data=__kdMeDelta(before.stat_data,next.stat_data,next.display_data);
  }
  if(opt&&opt.type==='message'){
    var msg=__kdResolveMsgForVar(opt.message_id);
    if(msg){
      var sw=typeof msg.swipe_id==='number'?msg.swipe_id:0;
      if(!Array.isArray(msg.swipes_data))msg.swipes_data=[];
      msg.swipes_data[sw]=__kdClone(next);
      msg.data=__kdClone(next);
    }
  }else{
    var c=getVariables({type:'chat'});
    c.stat_data=next.stat_data;c.display_data=next.display_data;c.delta_data=next.delta_data;
    c.schema=next.schema;c.initialized_lorebooks=next.initialized_lorebooks;
    __kdState.variables.chat=c;
    __kdPushMvuToHost(next.stat_data,next.display_data,next.delta_data,next.schema,next.initialized_lorebooks);
  }
  eventEmit(__kdMvuEvents.VARIABLE_UPDATE_ENDED,next,before);
  return Promise.resolve();
}
function __kdThFire(ev,args){eventEmit.apply(null,[ev].concat(args));}
var Mvu=Object.freeze({
  getVariables:__kdMvuSnapshotView,
  getMvuData:__kdMvuSnapshotView,
  replaceMvuData:__kdReplaceMvu,
  parseMessage:function(text,oldData){return __kdMeParseMsg(text,oldData,__kdMvuSnapshotView,__kdThFire,__kdThFire);},
  getMvuVariable:__kdMeGetVar,
  setMvuVariable:function(mvuData,path,newValue,opts){return __kdMeSetVar(mvuData,path,newValue,opts,__kdThFire);},
  getRecordFromMvuData:__kdMeGetRecord,
  getCurrentMvuData:function(){return __kdMvuSnapshotView({type:'message',message_id:getCurrentMessageId()});},
  replaceCurrentMvuData:function(data){return __kdReplaceMvu(data,{type:'message',message_id:getCurrentMessageId()});},
  reloadInitVar:function(mvuData){
    var target=mvuData&&typeof mvuData==='object'?mvuData:__kdMvuSnapshotView();
    return __kdThCallHost('mvu-reload-initvar',[]).then(function(res){
      if(res&&__kdIsPlain(res.stat_data)){
        if(!__kdIsPlain(target.stat_data))target.stat_data={};
        __kdMergeReplace(target.stat_data,res.stat_data);
        eventEmit(__kdMvuEvents.VARIABLE_INITIALIZED,target,0);
        return true;
      }
      return false;
    }).catch(function(){return false;});
  },
  isDuringExtraAnalysis:function(){return false;},
  events:__kdMvuEvents,
  on:eventOn,
  off:eventRemoveListener,
  emit:eventEmit,
  updateVariablesWith:updateVariablesWith,
  replaceVariables:replaceVariables,
  insertOrAssignVariables:insertOrAssignVariables,
  waitGlobalInitialized:function(name){return waitGlobalInitialized(name);},
});
`;
}
