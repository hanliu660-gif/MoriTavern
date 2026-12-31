// globals-util.ts — SillyTavern Proxy、全局初始化闩锁、版本/扩展探测、errorCatched、宏展开、builtin 与 triggerSlash

/** 生成全局工具、SillyTavern Proxy、builtin 与 triggerSlash JS 源码段 */
export function buildGlobalsUtilRuntimeJs(): string {
  return `
function __kdParseRegex(str){
  if(str instanceof RegExp)return str;
  if(typeof str!=='string')return null;
  var m=/^\\/([\\s\\S]+)\\/([dgimsuvy]*)$/.exec(str.trim());
  if(!m)return null;
  try{return new RegExp(m[1],m[2]);}catch(_e){return null;}
}
function __kdUuidV4(){
  try{if(typeof crypto!=='undefined'&&typeof crypto.randomUUID==='function')return crypto.randomUUID();}catch(_e){}
  return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g,function(c){
    var r=Math.random()*16|0;return (c==='x'?r:(r&3|8)).toString(16);
  });
}
function __kdEscHtml(s){
  return String(s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;');
}
function __kdRenderMarkdown(md){
  var t=__kdEscHtml(md==null?'':md);
  t=t.replace(/^###\\s+(.+)$/gm,'<h3>$1</h3>').replace(/^##\\s+(.+)$/gm,'<h2>$1</h2>').replace(/^#\\s+(.+)$/gm,'<h1>$1</h1>');
  t=t.replace(/\\*\\*([^*]+)\\*\\*/g,'<strong>$1</strong>').replace(/\\*([^*]+)\\*/g,'<em>$1</em>').replace(/\\x60([^\\x60]+)\\x60/g,'<code>$1</code>');
  t=t.replace(/\\[([^\\]]+)\\]\\((https?:\\/\\/[^\\s)]+)\\)/g,'<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>');
  return t.replace(/\\r?\\n/g,'<br>');
}
var __kdSlashSeq=0;
var __kdSlashPending=new Map();
function triggerSlash(cmd){
  var command=String(cmd==null?'':cmd);
  if(!command.trim())return Promise.resolve('');
  var id='sl_'+(++__kdSlashSeq)+'_'+Date.now();
  return new Promise(function(resolve,reject){
    var timer=setTimeout(function(){
      if(__kdSlashPending.has(id)){__kdSlashPending.delete(id);resolve('');}
    },30000);
    __kdSlashPending.set(id,{resolve:function(v){clearTimeout(timer);resolve(v);},reject:function(e){clearTimeout(timer);reject(e);}});
    __kdThPost('tavern-slash',{id:id,command:command});
  });
}
var triggerSlashWithResult=triggerSlash;
globalThis.__kdOnSlashResult=function(msg){
  if(!msg||!msg.id)return;
  var p=__kdSlashPending.get(msg.id);
  if(!p)return;
  __kdSlashPending.delete(msg.id);
  if(msg.ok===false)p.reject(new Error(String(msg.error||'Slash 命令执行失败')));
  else p.resolve(String(msg.pipe==null?'':msg.pipe));
};
var __kdGlobalWaiters=new Map();
var __kdGlobalReady=new Set();
function __kdResolveGlobalWaiters(name,val){
  __kdGlobalReady.add(name);
  var list=__kdGlobalWaiters.get(name);
  if(!list)return;
  __kdGlobalWaiters.delete(name);
  for(var i=0;i<list.length;i++){try{list[i](val);}catch(_e){}}
}
function initializeGlobal(name,value){
  var k=String(name||'');
  if(!k)return;
  try{globalThis[k]=value;if(typeof window!=='undefined')window[k]=value;}catch(_e){}
  __kdResolveGlobalWaiters(k,value);
  __kdThPost('global-init',{name:k,value:__kdThSafeClone(value)});
  eventEmit('global_'+k+'_initialized',value);
}
function waitGlobalInitialized(name){
  var k=String(name||'');
  if(!k)return Promise.resolve(undefined);
  if(k==='Mvu'&&globalThis.Mvu)return Promise.resolve(globalThis.Mvu);
  if(__kdGlobalReady.has(k)||(Object.prototype.hasOwnProperty.call(globalThis,k)&&globalThis[k]!==undefined)){
    return Promise.resolve(globalThis[k]);
  }
  return new Promise(function(resolve){
    var list=__kdGlobalWaiters.get(k);
    if(!list){list=[];__kdGlobalWaiters.set(k,list);}
    list.push(resolve);
  });
}
globalThis.__kdOnHostGlobalInit=function(name,value){
  var k=String(name||'');
  if(!k)return;
  if(!Object.prototype.hasOwnProperty.call(globalThis,k)||globalThis[k]===undefined){
    try{globalThis[k]=value;if(typeof window!=='undefined')window[k]=value;}catch(_e){}
  }
  __kdResolveGlobalWaiters(k,globalThis[k]!==undefined?globalThis[k]:value);
  __kdDispatchLocal('global_'+k+'_initialized',[globalThis[k]!==undefined?globalThis[k]:value],true);
};
function errorCatched(fn){
  if(typeof fn!=='function')return fn;
  var report=function(err){
    var msg=err&&err.stack?err.stack:(err&&err.message?err.message:String(err));
    try{if(globalThis.toastr&&typeof globalThis.toastr.error==='function')globalThis.toastr.error(msg,err&&err.name||'Error');}catch(_e){}
    __kdThWarn('['+getIframeName()+'] '+msg);
  };
  return function(){
    try{
      var res=fn.apply(this,arguments);
      if(res&&typeof res.then==='function'){
        return res.then(undefined,function(err){report(err);throw err;});
      }
      return res;
    }catch(err){
      report(err);
      throw err;
    }
  };
}
function getTavernHelperVersion(){return '4.13.0';}
var getFrontendVersion=getTavernHelperVersion;
function getTavernVersion(){return __kdState.version||'1.13.0';}
function getIframeName(){return __kdState.iframeName||(typeof window!=='undefined'&&window.name)||'TH-frame';}
function getMessageId(iframeName){
  var nm=iframeName!==undefined?String(iframeName):getIframeName();
  var m=/^TH-message--(\\d+)--\\d+(?:_\\d+)?$/.exec(nm);
  if(m)return parseInt(m[1],10);
  return getCurrentMessageId();
}
function reloadIframe(){try{if(typeof location!=='undefined'&&typeof location.reload==='function')location.reload();}catch(_e){}}
var __kdInstalledExts=['js-slash-runner','tavernhelper','mvu','magvarupdate','st-prompt-template'];
function isInstalledExtension(id){
  var s=String(id||'').trim().toLowerCase();
  if(!s)return false;
  for(var i=0;i<__kdInstalledExts.length;i++){
    if(s===__kdInstalledExts[i]||s.endsWith('/'+__kdInstalledExts[i])||s.endsWith( __kdInstalledExts[i]))return true;
  }
  return false;
}
function getTavernHelperExtensionId(){return 'JS-Slash-Runner';}
function getExtensionType(id){return isInstalledExtension(id)?'global':null;}
function __kdFormatMacroVal(v,pretty){
  if(v===undefined||v===null)return '';
  if(typeof v==='object'){try{return pretty?JSON.stringify(v,null,2):JSON.stringify(v);}catch(_e){return '';}}
  return String(v);
}
function substitudeMacros(text){
  var raw=typeof text==='string'?text:String(text==null?'':text);
  var out=(!raw||raw.indexOf('{{')===-1)?raw:raw.replace(/\\{\\{\\s*([^}]+?)\\s*\\}\\}/g,function(m,expr){
    var k=String(expr||'').trim();
    var kl=k.toLowerCase();
    if(kl==='lastmessageid')return String(getLastMessageId());
    if(kl==='user'||kl==='user_name')return __kdState.userName||'用户';
    if(kl==='char'||kl==='char_name')return __kdState.characterName||'';
    if(kl==='useravatarpath')return __kdState.userAvatarPath||'';
    if(kl==='charavatarpath')return __kdState.charAvatarPath||'';
    if(kl.indexOf('getvar::')===0){
      var p1=k.slice(8).trim();
      var v1=__kdVarGetPath(getVariables({type:'chat'}),p1);
      if(v1===undefined&&__kdIsPlain(__kdState.mvu&&__kdState.mvu.stat_data))v1=__kdVarGetPath(__kdState.mvu.stat_data,p1);
      return __kdFormatMacroVal(v1,false);
    }
    if(kl.indexOf('getglobalvar::')===0){
      return __kdFormatMacroVal(__kdVarGetPath(getVariables({type:'global'}),k.slice(14).trim()),false);
    }
    var vm=/^(get|format)_(message|chat|character|preset|global|script)_variable::([\\s\\S]+)$/i.exec(k);
    if(vm){
      var scope=vm[2].toLowerCase();
      var val=__kdVarGetPath(getVariables({type:scope}),vm[3].trim());
      return __kdFormatMacroVal(val,vm[1].toLowerCase()==='format');
    }
    return m;
  });
  return typeof __kdApplyMacroLikes==='function'?__kdApplyMacroLikes(out):out;
}
var substituteMacros=substitudeMacros;
var __kdBuiltin=Object.freeze({
  uuidv4:__kdUuidV4,
  parseRegexFromString:__kdParseRegex,
  copyText:function(text){
    var s=String(text==null?'':text);
    try{if(typeof navigator!=='undefined'&&navigator.clipboard&&typeof navigator.clipboard.writeText==='function')return navigator.clipboard.writeText(s);}catch(_e){}
    return __kdThCallHost('clipboard-write',[s]);
  },
  duringGenerating:function(){return Boolean(__kdState.generating);},
  renderMarkdown:__kdRenderMarkdown,
});
function __kdBuildStChat(){
  return (__kdState.messages||[]).map(function(m){
    return {
      name:m.name||(m.role==='user'?(__kdState.userName||'用户'):(__kdState.characterName||'')),
      is_user:m.role==='user',
      is_system:Boolean(m.is_hidden||m.role==='system'),
      mes:String(m.message==null?'':m.message),
      message:String(m.message==null?'':m.message),
      swipe_id:typeof m.swipe_id==='number'?m.swipe_id:0,
      swipes:Array.isArray(m.swipes)?m.swipes.slice():[String(m.message==null?'':m.message)],
      variables:Array.isArray(m.swipes_data)?__kdClone(m.swipes_data):[__kdClone(m.data||{})],
      extra:__kdClone(m.extra||{}),
    };
  });
}
var __kdEventSource=Object.freeze({
  on:eventOn,
  once:eventOnce,
  off:eventRemoveListener,
  removeListener:eventRemoveListener,
  makeFirst:eventMakeFirst,
  makeLast:eventMakeLast,
  emit:eventEmit,
  emitAndWait:eventEmitAndWait,
});
// 只在可见脚本面板的真实点击期间捕获设置副本。后台、读操作及普通全局保存均不改预设。
var __kdPanelClick=null, __kdSwitchPending=false;
if(String(__kdState.iframeName||'').indexOf('TH-script-panel--')===0&&typeof globalThis.addEventListener==='function'){
  globalThis.addEventListener('click',function(ev){
    if(!ev.isTrusted||__kdSwitchPending)return;
    var turn={};
    __kdPanelClick=turn;
    setTimeout(function(){if(__kdPanelClick===turn)__kdPanelClick=null;},0);
  },true);
}
function __kdSavePanelSettings(){
  __kdThPersistGlobal(__kdState.variables.global||{});
  var turn=__kdPanelClick;
  __kdPanelClick=null;
  if(!turn||!turn.draft||__kdSwitchPending)return;
  var source=turn.source;
  if(!source||source!==__kdState.presets.in_use||!source.libraryId||!Array.isArray(source.prompt_order))return;
  var changes=[];
  for(var i=0;i<source.prompt_order.length;i++){
    var original=source.prompt_order[i], item=turn.draft[i];
    if(!item||item.identifier!==original.identifier||typeof item.enabled!=='boolean')return;
    if(item.enabled!==original.enabled)changes.push({identifier:original.identifier,enabled:item.enabled});
  }
  if(!changes.length)return;
  __kdSwitchPending=true;
  var req={presetId:source.libraryId,characterId:__kdState.characterId||'',changes:changes};
  return __kdThCallHost('preset-switches',[req]).then(function(res){
    if(!res||res.ok!==true||source!==__kdState.presets.in_use)return;
    var flags=new Map(changes.map(function(c){return [c.identifier,c.enabled];}));
    source.prompt_order.concat(source.prompts||[]).forEach(function(p){
      var key=p.identifier||p.id;
      if(flags.has(key))p.enabled=flags.get(key);
    });
  }).catch(function(){__kdThWarn('预设开关未确认，请重新打开菜单核对');}).finally(function(){
    __kdSwitchPending=false;
    __kdDispatchLocal(tavern_events.OAI_PRESET_CHANGED_AFTER,[],false);
  });
}
var __kdStCtx={
  get chat(){return __kdBuildStChat();},
  get characters(){return Array.isArray(__kdState.characters)&&__kdState.characters.length>0?__kdState.characters:(__kdState.characterName?[{id:__kdState.characterId,name:__kdState.characterName}]:[]);},
  get characterId(){return __kdState.characterId||'';},
  get this_chid(){return __kdState.characterId||'';},
  get name1(){return __kdState.userName||'用户';},
  get name2(){return __kdState.characterName||'';},
  get chatMetadata(){return __kdState.chatMetadata||(__kdState.chatMetadata={});},
  get extensionSettings(){return __kdState.variables.global||(__kdState.variables.global={});},
  get chatCompletionSettings(){
    var pname=typeof getLoadedPresetName==='function'?getLoadedPresetName():(__kdState.presetName||'');
    var inUse=__kdState.presets&&__kdState.presets.in_use?__kdState.presets.in_use:null;
    var rawP=inUse&&Array.isArray(inUse.prompts)?inUse.prompts:[];
    var rawU=inUse&&Array.isArray(inUse.prompts_unused)?inUse.prompts_unused:[];
    var mapP=function(p){
      var ident=String((p&&p.id)||(p&&p.identifier)||'');
      return {
        identifier:ident,id:ident,name:String((p&&p.name)||ident),role:String((p&&p.role)||'system'),
        content:String((p&&p.content)||''),enabled:Boolean(p&&p.enabled!==false),
        system_prompt:Boolean(p&&p.system_prompt),marker:Boolean(p&&p.marker),
        injection_position:(p&&p.position&&p.position.type==='in_chat')?1:0,
        injection_depth:(p&&p.position&&typeof p.position.depth==='number')?p.position.depth:4,
        injection_order:(p&&p.position&&typeof p.position.order==='number')?p.position.order:100,
      };
    };
    var order=(inUse&&Array.isArray(inUse.prompt_order)?inUse.prompt_order:rawP).map(function(p){
      return {identifier:String((p&&p.id)||(p&&p.identifier)||''),enabled:Boolean(p&&p.enabled!==false)};
    });
    if(__kdPanelClick){
      __kdPanelClick.source=inUse;
      __kdPanelClick.draft=order;
    }
    var activeModel=String(__kdState.modelName||'');
    return {
      chat_completion_source:'custom',
      custom_model:activeModel,
      openai_model:activeModel,
      google_model:activeModel,
      preset_name:pname,
      preset_settings_openai:pname,
      prompts:rawP.concat(rawU).map(mapP),
      prompt_order:[{character_id:100001,order:order}],
    };
  },
  get oai_settings(){return this.chatCompletionSettings;},
  get eventTypes(){return tavern_events;},
  getPresetManager:function(_type){
    return {
      getSelectedPresetName:function(){return typeof getLoadedPresetName==='function'?getLoadedPresetName():(__kdState.presetName||'');},
      getPresetList:function(){
        var names=typeof getPresetNames==='function'?getPresetNames().filter(function(n){return n&&n!=='in_use';}):[];
        var map={};
        for(var i=0;i<names.length;i++)map[names[i]]=i;
        return {presets:names.map(function(n){try{return typeof getPreset==='function'?getPreset(n):{name:n};}catch(_e){return {name:n};}}),preset_names:map};
      },
      getCompletionPresetByName:function(name){try{return typeof getPreset==='function'?getPreset(name||'in_use'):null;}catch(_e){return null;}},
      savePreset:function(name,settings){return typeof replacePreset==='function'?replacePreset(name||'in_use',settings):Promise.resolve();},
      selectPreset:function(name){return typeof loadPreset==='function'?loadPreset(name):false;},
    };
  },
  event_types:tavern_events,
  eventSource:__kdEventSource,
  getContext:function(){return __kdStCtx;},
  saveSettingsDebounced:__kdSavePanelSettings,
  saveMetadata:function(){__kdThPost('vars-sync',{scope:'chat',variables:__kdThSafeClone(__kdState.variables.chat||{})});return Promise.resolve();},
  saveChat:function(){return Promise.resolve();},
  substituteParams:substitudeMacros,
  substituteParamsExtended:substitudeMacros,
  executeSlashCommands:triggerSlash,
  executeSlashCommandsWithOptions:triggerSlash,
  callPopup:function(html){try{return Promise.resolve(typeof confirm==='function'?confirm(String(html==null?'':html)):false);}catch(_e){return Promise.resolve(false);}},
  registerMacro:function(){return undefined;},
  getTokenCountAsync:function(text){return Promise.resolve(Math.ceil(String(text==null?'':text).length/3));},
  swipe:{
    left:function(){return triggerSlash('/swipes-go left');},
    right:function(){return triggerSlash('/swipes-go right');},
    to:function(idx){return triggerSlash('/swipes-go '+String(idx));},
  },
};
var __kdStProxy=new Proxy(__kdStCtx,{
  get:function(target,prop,receiver){
    if(prop==='getContext')return function(){return __kdStCtx;};
    if(prop==='getContextAsync'){
      return function(){
        return __kdThCallHost('st-context',[]).then(function(res){
          if(res&&typeof res==='object'){
            if(typeof res.name1==='string'&&res.name1)__kdState.userName=res.name1;
            if(typeof res.name2==='string')__kdState.characterName=res.name2;
            if(typeof res.characterId==='string')__kdState.characterId=res.characterId;
            if(Array.isArray(res.characters))__kdState.characters=res.characters;
            if(res.chatMetadata&&typeof res.chatMetadata==='object')__kdState.chatMetadata=res.chatMetadata;
            if(Array.isArray(res.chat)&&res.chat.length>0&&(!__kdState.messages||__kdState.messages.length===0)){
              __kdState.messages=res.chat.map(function(c,idx){
                return {message_id:idx,name:String(c.name||''),role:c.is_user?'user':(c.is_system?'system':'assistant'),is_hidden:Boolean(c.is_system),message:String(c.mes!=null?c.mes:(c.message||'')),data:{},extra:{},swipe_id:0,swipes:[String(c.mes!=null?c.mes:(c.message||''))],swipes_data:[{}],swipes_info:[{}]};
              });
            }
          }
          return __kdStCtx;
        }).catch(function(){return __kdStCtx;});
      };
    }
    return Reflect.get(target,prop,receiver);
  },
});
globalThis.__kdOnHostSyncDelta=function(delta){
  if(!delta||typeof delta!=='object')return;
  if(delta.sessionId!==undefined)__kdState.sessionId=delta.sessionId;
  if(typeof delta.characterId==='string')__kdState.characterId=delta.characterId;
  if(typeof delta.characterName==='string')__kdState.characterName=delta.characterName;
  if(typeof delta.charAvatarPath==='string')__kdState.charAvatarPath=delta.charAvatarPath;
  if(typeof delta.userName==='string'&&delta.userName)__kdState.userName=delta.userName;
  if(typeof delta.userAvatarPath==='string')__kdState.userAvatarPath=delta.userAvatarPath;
  if(typeof delta.generating==='boolean')__kdState.generating=delta.generating;
  if(typeof delta.modelName==='string')__kdState.modelName=delta.modelName;
  if(typeof delta.currentMessageId==='number')__kdState.currentMessageId=delta.currentMessageId;
  if(typeof delta.lastMessageId==='number')__kdState.lastMessageId=delta.lastMessageId;
  if(Array.isArray(delta.messages))__kdState.messages=__kdClone(delta.messages);
  if(delta.chatMetadata&&typeof delta.chatMetadata==='object')__kdState.chatMetadata=__kdClone(delta.chatMetadata);
  if(delta.worldbooks&&typeof delta.worldbooks==='object')__kdState.worldbooks=Object.assign({},__kdState.worldbooks,__kdClone(delta.worldbooks));
  if(delta.variables&&typeof delta.variables==='object'){
    var dv=delta.variables;
    if(__kdIsPlain(dv.global))__kdState.variables.global=__kdClone(dv.global);
    if(__kdIsPlain(dv.preset))__kdState.variables.preset=__kdClone(dv.preset);
    if(__kdIsPlain(dv.character))__kdState.variables.character=__kdClone(dv.character);
    if(__kdIsPlain(dv.chat))__kdState.variables.chat=__kdClone(dv.chat);
    if(__kdIsPlain(dv.script))__kdState.variables.script=__kdClone(dv.script);
    if(__kdIsPlain(dv.extension))__kdState.variables.extension=__kdClone(dv.extension);
  }
  if(delta.mvu&&typeof delta.mvu==='object'){
    var alreadyBare=Boolean(delta.mvu.mvuUnwrapped);
    var st=__kdIsPlain(delta.mvu.stat_data)?(alreadyBare?__kdClone(delta.mvu.stat_data):__kdUnwrapStat(__kdClone(delta.mvu.stat_data))):{};
    var dp=__kdIsPlain(delta.mvu.display_data)?(alreadyBare?__kdClone(delta.mvu.display_data):__kdUnwrapStat(__kdClone(delta.mvu.display_data))):__kdClone(st);
    var dl=__kdIsPlain(delta.mvu.delta_data)?__kdClone(delta.mvu.delta_data):{};
    var sc=__kdIsPlain(delta.mvu.schema)?__kdClone(delta.mvu.schema):{type:'object',properties:{}};
    var bk=__kdIsPlain(delta.mvu.initialized_lorebooks)?__kdClone(delta.mvu.initialized_lorebooks):{};
    __kdState.mvu={stat_data:st,display_data:dp,delta_data:dl,schema:sc,initialized_lorebooks:bk,mvuUnwrapped:true};
    if(__kdIsPlain(__kdState.variables.chat)&&(__kdIsPlain(__kdState.variables.chat.stat_data)||Object.keys(st).length>0)){
      __kdState.variables.chat.stat_data=__kdClone(st);
      __kdState.variables.chat.display_data=__kdClone(dp);
      __kdState.variables.chat.delta_data=__kdClone(dl);
      __kdState.variables.chat.schema=__kdClone(sc);
      __kdState.variables.chat.initialized_lorebooks=__kdClone(bk);
    }
  }
  if(typeof __kdEcoSyncDelta==='function')__kdEcoSyncDelta(delta);
  if(typeof __kdUpdateAvatarCss==='function')__kdUpdateAvatarCss();
};
`;
}
