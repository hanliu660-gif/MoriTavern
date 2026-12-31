// ecosystem.ts — JSR v4.13.0 Phase 5 统一生态运行期（TavernRegex / MacroLike / injectPrompts /
// generate / Preset / Audio / ChatWorldbook / Avatar & Display），由 th-runtime 与 sandbox 共用，
// 经 vite.config.ts esbuild 压缩单次打包以严控体积预算。

export function buildEcosystemRuntimeJs(): string {
  return `
function __kdEcoState(){
  if(typeof __kdState!=='undefined'&&__kdState)return __kdState;
  if(typeof __kdRuntimeSnap==='undefined'||!__kdRuntimeSnap)__kdRuntimeSnap={};
  return __kdRuntimeSnap;
}
function __kdEcoPost(type,extra){
  if(typeof __kdThPost==='function'){__kdThPost(type,extra);return;}
  if(typeof send==='function')send(type,extra||{});
}
function __kdEcoCall(op,args){
  if(typeof __kdThCallHost==='function')return __kdThCallHost(op,args||[]);
  if(typeof rpc==='function')return rpc.apply(null,[op].concat(args||[]));
  return Promise.resolve(null);
}
function __kdEcoClone(v){
  if(typeof __kdClone==='function')return __kdClone(v);
  if(v==null||typeof v!=='object')return v;
  try{return JSON.parse(JSON.stringify(v));}catch(_e){return Array.isArray(v)?v.slice():Object.assign({},v);}
}
function __kdEcoUuid(){
  if(typeof __kdUuidV4==='function')return __kdUuidV4();
  if(typeof __kdBuiltin==='object'&&__kdBuiltin&&typeof __kdBuiltin.uuidv4==='function')return __kdBuiltin.uuidv4();
  return 'id_'+Date.now()+'_'+Math.random().toString(36).slice(2,8);
}
function __kdEcoParseRx(str){
  if(str instanceof RegExp)return str;
  if(typeof str!=='string')return null;
  var t=str.trim();
  if(!t)return null;
  var m=/^\\/([\\s\\S]+)\\/([dgimsuvy]*)$/.exec(t);
  try{return m?new RegExp(m[1],m[2]):new RegExp(t,'g');}catch(_e){return null;}
}
var __kdMacroLikes=[];
function __kdApplyMacroLikes(text,ctx){
  var out=typeof text==='string'?text:String(text==null?'':text);
  if(!out||!__kdMacroLikes.length)return out;
  var c=ctx&&typeof ctx==='object'?ctx:{};
  for(var i=0;i<__kdMacroLikes.length;i++){
    var item=__kdMacroLikes[i];
    try{
      item.regex.lastIndex=0;
      out=out.replace(item.regex,function(sub){
        if(typeof item.replace==='function'){
          var r=item.replace.apply(null,[c,sub].concat(Array.prototype.slice.call(arguments,1)));
          return r==null?'':String(r);
        }
        return String(item.replace==null?'':item.replace);
      });
    }catch(_e){}
  }
  return out;
}
function unregisterMacroLike(regex){
  var re=regex instanceof RegExp?regex:__kdEcoParseRx(regex);
  var src=re?re.source:String(regex||'');
  if(!src)return;
  for(var i=__kdMacroLikes.length-1;i>=0;i--)if(__kdMacroLikes[i].regex.source===src)__kdMacroLikes.splice(i,1);
  __kdEcoPost('macro-like-unregister',{source:src});
}
function registerMacroLike(regex,replace){
  var re=regex instanceof RegExp?regex:__kdEcoParseRx(regex);
  if(!re)return {unregister:function(){}};
  if(!__kdMacroLikes.some(function(x){return x.regex.source===re.source;}))__kdMacroLikes.push({regex:re,replace:replace});
  if(typeof replace==='string')__kdEcoPost('macro-like-register',{source:re.source,flags:re.flags,replacement:replace});
  var unreg=function(){unregisterMacroLike(re);};
  try{if(typeof addEventListener==='function')addEventListener('pagehide',unreg);}catch(_e){}
  return {unregister:unreg};
}
function isCharacterTavernRegexesEnabled(){return __kdEcoState().characterRegexEnabled!==false;}
function getTavernRegexes(option){
  var all=__kdEcoState().regexes;
  if(!Array.isArray(all))return [];
  var o=option&&typeof option==='object'?option:{};
  var scope=o.type||o.scope||'all',enSt=o.enable_state||'all',out=[];
  for(var i=0;i<all.length;i++){
    var r=all[i];
    if(!r||typeof r!=='object')continue;
    if(scope!=='all'&&(r.scope||'character')!==scope)continue;
    var en=r.enabled!==false;
    if((enSt==='enabled'&&!en)||(enSt==='disabled'&&en))continue;
    out.push(__kdEcoClone(r));
  }
  return out;
}
function __kdExpandRxReplace(tpl,mArgs,trims,charName,userName){
  var hasG=mArgs.length>=3&&mArgs[mArgs.length-1]&&typeof mArgs[mArgs.length-1]==='object';
  var groups=hasG?mArgs[mArgs.length-1]:null,gCnt=(hasG?mArgs.length-3:mArgs.length-2)-1;
  var trimVal=function(v){
    var s=String(v==null?'':v);
    if(Array.isArray(trims))for(var i=0;i<trims.length;i++){
      var nd=String(trims[i]||'').replace(/\\{\\{\\s*(?:char|char_name)\\s*\\}\\}/gi,charName).replace(/\\{\\{\\s*(?:user|user_name)\\s*\\}\\}/gi,userName);
      if(nd)s=s.split(nd).join('');
    }
    return s;
  };
  return String(tpl||'').replace(/\\{\\{match\\}\\}/gi,'$0').replace(/\\$(\\d+)|\\$<([^>]+)>/g,function(_m,num,name){
    if(name!==undefined)return trimVal(groups&&groups[name]!=null?groups[name]:'');
    var idx=Number(num);
    return trimVal(idx===0?mArgs[0]:(idx<=gCnt?mArgs[idx]:''));
  });
}
function formatAsTavernRegexedString(text,source,destination,option){
  var st=__kdEcoState(),o=option&&typeof option==='object'?option:{};
  var depth=typeof o.depth==='number'&&Number.isFinite(o.depth)?o.depth:undefined;
  var charName=typeof o.character_name==='string'?o.character_name:(st.characterName||'');
  var userName=st.userName||'用户',charOn=isCharacterTavernRegexesEnabled();
  var list=Array.isArray(st.regexes)?st.regexes:[],out=String(text==null?'':text);
  for(var i=0;i<list.length;i++){
    var r=list[i];
    if(!r||r.enabled===false||((r.scope||'character')==='character'&&!charOn)||!r.source||!r.source[source])continue;
    var dst=r.destination||{};
    if(destination==='display'?(!dst.display&&dst.prompt):(!dst.prompt&&dst.display))continue;
    if(depth!==undefined&&((typeof r.min_depth==='number'&&depth<r.min_depth)||(typeof r.max_depth==='number'&&depth>r.max_depth)))continue;
    var re=__kdEcoParseRx(r.find_regex);
    if(!re)continue;
    re.lastIndex=0;
    out=out.replace(re,function(){return r.replace_string?__kdExpandRxReplace(r.replace_string,arguments,r.trim_strings,charName,userName):'';});
  }
  var prevChar=st.characterName;
  if(typeof o.character_name==='string')st.characterName=o.character_name;
  try{if(typeof globalThis.substitudeMacros==='function')out=globalThis.substitudeMacros(out);}finally{if(typeof o.character_name==='string')st.characterName=prevChar;}
  var msgs=Array.isArray(st.messages)?st.messages:[];
  return __kdApplyMacroLikes(out,{role:source==='user_input'?'user':(source==='ai_output'?'assistant':'system'),message_id:depth!==undefined&&msgs.length?msgs.length-depth-1:undefined});
}
function replaceTavernRegexes(regexes,option){
  var arr=Array.isArray(regexes)?__kdEcoClone(regexes):[],opt=option&&typeof option==='object'?__kdEcoClone(option):{};
  return __kdEcoCall('replace-tavern-regexes',[arr,opt]).then(function(res){
    if(res&&res.ok===false)throw new Error(String(res.error||'更新正则失败'));
    var st=__kdEcoState(),sc=opt.type||opt.scope||'all';
    st.regexes=sc==='all'?arr:(Array.isArray(st.regexes)?st.regexes:[]).filter(function(r){return (r.scope||'character')!==sc;}).concat(arr.map(function(r){return Object.assign({},r,{scope:sc});}));
  });
}
function updateTavernRegexesWith(updater,option){
  var cur=getTavernRegexes(option);
  if(typeof updater!=='function')return Promise.resolve(cur);
  return Promise.resolve(updater(cur)).then(function(next){
    var arr=Array.isArray(next)?next:cur;
    return replaceTavernRegexes(arr,option).then(function(){return arr;});
  });
}
function uninjectPrompts(ids){
  var arr=Array.isArray(ids)?ids.map(String):(ids?[String(ids)]:[]);
  if(arr.length)__kdEcoPost('uninject-prompts',{ids:arr});
}
function injectPrompts(prompts,opts){
  var list=Array.isArray(prompts)?prompts:(prompts?[prompts]:[]),norm=[],ids=[];
  for(var i=0;i<list.length;i++){
    var p=list[i];
    if(!p||typeof p!=='object')continue;
    if(typeof p.filter==='function'){try{if(p.filter()===false)continue;}catch(_e){}}
    var id=typeof p.id==='string'&&p.id.trim()?p.id.trim():__kdEcoUuid();
    ids.push(id);
    norm.push({id:id,content:String(p.content==null?'':p.content),role:p.role==='user'||p.role==='assistant'?p.role:'system',position:typeof p.position==='string'&&p.position?p.position:'in_chat',depth:typeof p.depth==='number'&&Number.isFinite(p.depth)?p.depth:0,order:typeof p.order==='number'&&Number.isFinite(p.order)?p.order:100,should_scan:Boolean(p.should_scan)});
  }
  if(norm.length)__kdEcoPost('inject-prompts',{prompts:norm,once:Boolean(opts&&opts.once)});
  var done=false,uninject=function(){if(!done){done=true;uninjectPrompts(ids);}};
  try{if(typeof addEventListener==='function')addEventListener('pagehide',uninject);}catch(_e){}
  return {uninject:uninject};
}
function __kdPrepareGenArgs(config){
  var a=config&&typeof config==='object'?__kdEcoClone(config):{};
  var ca=a.custom_api;
  if(ca&&typeof ca==='object'){
    var bad=['apiurl','api_url','url','key','api_key','proxy_preset','custom_include_headers'];
    for(var i=0;i<bad.length;i++){
      var v=ca[bad[i]];
      if((typeof v==='string'&&v.trim())||(v&&typeof v==='object'&&Object.keys(v).length))throw new Error('安全策略禁止 custom_api.'+bad[i]);
    }
  }
  if(!a.generation_id)a.generation_id=__kdEcoUuid();
  return a;
}
function generate(config){
  try{
    var a=__kdPrepareGenArgs(config),inUse=getPreset('in_use');
    if(!a.__preset_prompts&&inUse&&Array.isArray(inUse.prompts)&&inUse.prompts.length){
      a.__preset_prompts=inUse.prompts.filter(function(p){return p&&p.enabled!==false&&typeof p.content==='string'&&p.content;}).slice(0,20).map(function(p){return {role:p.role==='assistant'?'assistant':(p.role==='user'?'user':'system'),content:String(p.content)};});
    }
    return __kdEcoCall('generate',[a]);
  }catch(e){return Promise.reject(e);}
}
function generateRaw(config){
  try{return __kdEcoCall('generate-raw',[__kdPrepareGenArgs(config)]);}catch(e){return Promise.reject(e);}
}
function stopGenerationById(id){return __kdEcoCall('stop-generation',[String(id||'')]);}
function stopAllGeneration(){return __kdEcoCall('stop-all-generation',[]);}
function __kdDefaultPresetObj(name){
  return {name:name||'default',settings:{max_context:200000,max_completion_tokens:2048,reply_count:1,should_stream:false,temperature:1,frequency_penalty:0,presence_penalty:0,repetition_penalty:1,top_p:1,min_p:0,top_k:0,top_a:0,seed:-1,squash_system_messages:false},prompts:[],prompts_unused:[],extensions:{tavern_helper:{scripts:[],variables:{}}}};
}
function __kdPresetMap(){
  var st=__kdEcoState();
  if(!st.presets||typeof st.presets!=='object')st.presets={};
  if(!st.presets.in_use)st.presets.in_use=__kdDefaultPresetObj(st.presetName);
  return st.presets;
}
function getPresetNames(){
  var st=__kdEcoState(),out=['in_use'],add=function(n){if(typeof n==='string'&&n&&out.indexOf(n)===-1)out.push(n);};
  if(Array.isArray(st.presetNames))st.presetNames.forEach(add);
  Object.keys(__kdPresetMap()).forEach(add);
  add(st.presetName);
  return out;
}
function getLoadedPresetName(){return String(__kdEcoState().presetName||'');}
function getPreset(name){
  var k=!name?'in_use':String(name),map=__kdPresetMap();
  if(map[k])return __kdEcoClone(map[k]);
  if(k===__kdEcoState().presetName&&map.in_use)return __kdEcoClone(map.in_use);
  if(k==='in_use')return __kdDefaultPresetObj(__kdEcoState().presetName);
  throw new Error("预设 '"+k+"' 不存在");
}
function replacePreset(name,preset,opts){
  var k=!name?'in_use':String(name),map=__kdPresetMap(),st=__kdEcoState();
  var next=__kdEcoClone(preset&&typeof preset==='object'?preset:__kdDefaultPresetObj(k));
  return __kdEcoCall('preset-replace',[k,next,opts&&typeof opts==='object'?opts:{}]).then(function(res){
    if(!res||!res.ok)throw new Error('未保存预设');
    map[k]=next;
    if(k==='in_use'&&st.presetName)map[st.presetName]=__kdEcoClone(next);
    if(k!=='in_use'&&k===st.presetName)map.in_use=__kdEcoClone(next);
  });
}
function updatePresetWith(name,updater,opts){
  var cur=getPreset(name);
  if(typeof updater!=='function')return Promise.resolve(cur);
  return Promise.resolve(updater(cur)).then(function(next){
    var fin=next&&typeof next==='object'?next:cur;
    return replacePreset(name,fin,opts).then(function(){return __kdEcoClone(fin);});
  });
}
function setPreset(name,patch,opts){
  var p=patch&&typeof patch==='object'?patch:{};
  return updatePresetWith(name,function(old){
    return {name:typeof p.name==='string'?p.name:old.name,settings:Object.assign({},old.settings||{},p.settings||{}),prompts:Array.isArray(p.prompts)?__kdEcoClone(p.prompts):(old.prompts||[]),prompts_unused:Array.isArray(p.prompts_unused)?__kdEcoClone(p.prompts_unused):(old.prompts_unused||[]),extensions:Object.assign({},old.extensions||{},p.extensions||{})};
  },opts);
}
function loadPreset(name){
  var k=String(name||'');
  if(!k||k==='in_use'||getPresetNames().indexOf(k)===-1)return false;
  var st=__kdEcoState(),map=__kdPresetMap();
  __kdEcoCall('preset-load',[k]).then(function(res){
    if(!res||!res.ok||!res.loaded)return;
    st.presetName=k;
    if(map[k])map.in_use=__kdEcoClone(map[k]);
  }).catch(function(){});
  return true;
}
function __kdEmptyCur(){return {src:'',title:'',playing:false,progress:0};}
function __kdAudioState(){
  if(typeof __kdAudioCache==='object'&&__kdAudioCache)return __kdAudioCache;
  var st=__kdEcoState();
  if(!st.audio||typeof st.audio!=='object'){
    st.audio={list:{bgm:[],ambient:[]},settings:{bgm:{enabled:true,mode:'repeat_all',muted:false,volume:50},ambient:{enabled:true,mode:'play_one_and_stop',muted:false,volume:50}},current:{bgm:__kdEmptyCur(),ambient:__kdEmptyCur()}};
  }
  return st.audio;
}
function __kdAudioType(t){return t==='ambient'?'ambient':'bgm';}
function __kdAudioTitle(url){var s=String(url||'');return (s.split('/').pop()||s).split('.')[0]||s;}
function __kdNormTracks(list){
  var raw=Array.isArray(list)?list:(typeof list==='string'?list.split(/[\\r\\n,]+/).map(function(u){return {url:u.trim()};}):(list&&typeof list==='object'?[list]:[])),out=[];
  for(var i=0;i<raw.length;i++){
    var it=raw[i],u=typeof it==='string'?it.trim():(it&&typeof it==='object'&&typeof it.url==='string'?it.url.trim():'');
    if(u)out.push({title:(it&&typeof it==='object'&&it.title)||__kdAudioTitle(u),url:u});
  }
  return out;
}
function playAudio(type,audio){
  var t=__kdAudioType(type),st=__kdAudioState(),a=audio&&typeof audio==='object'?audio:null;
  if(a&&typeof a.url==='string'&&a.url){
    var item={title:a.title||__kdAudioTitle(a.url),url:a.url},list=st.list[t]||(st.list[t]=[]);
    var hit=list.find(function(x){return x.url===item.url||x.title===item.title;});
    if(!hit)list.push(item);else Object.assign(hit,item);
    st.current[t]={src:item.url,title:item.title,playing:true,progress:0};
  }else st.current[t]=Object.assign(__kdEmptyCur(),st.current[t]||{},{playing:true});
  __kdEcoPost('audio',{op:'playAudio',args:[t,a]});
}
function pauseAudio(type){
  var t=__kdAudioType(type),st=__kdAudioState();
  st.current[t]=Object.assign(__kdEmptyCur(),st.current[t]||{},{playing:false});
  __kdEcoPost('audio',{op:'pauseAudio',args:[t]});
}
function getAudioList(type){return (__kdAudioState().list[__kdAudioType(type)]||[]).map(function(x){return {title:String(x.title||''),url:String(x.url||'')};});}
function replaceAudioList(type,audioList){
  var t=__kdAudioType(type),norm=__kdNormTracks(audioList);
  __kdAudioState().list[t]=norm;
  __kdEcoPost('audio',{op:'replaceAudioList',args:[t,norm]});
}
function appendAudioList(type,audioList){
  var t=__kdAudioType(type),norm=__kdNormTracks(audioList),cur=__kdAudioState().list[t]||(__kdAudioState().list[t]=[]);
  for(var i=0;i<norm.length;i++)if(!cur.some(function(x){return x.url===norm[i].url||x.title===norm[i].title;}))cur.push(norm[i]);
  __kdEcoPost('audio',{op:'appendAudioList',args:[t,norm]});
}
function getAudioSettings(type){return Object.assign({},__kdAudioState().settings[__kdAudioType(type)]);}
function setAudioSettings(type,settings){
  var t=__kdAudioType(type),p=settings&&typeof settings==='object'?settings:{},cur=__kdAudioState().settings[t];
  if(p.enabled!==undefined)cur.enabled=Boolean(p.enabled);
  if(typeof p.mode==='string')cur.mode=p.mode;
  if(p.muted!==undefined)cur.muted=Boolean(p.muted);
  if(typeof p.volume==='number'&&Number.isFinite(p.volume))cur.volume=Math.max(0,Math.min(100,p.volume));
  __kdEcoPost('audio',{op:'setAudioSettings',args:[t,p]});
}
function getCurrentAudio(type){
  var c=__kdAudioState().current[__kdAudioType(type)]||__kdEmptyCur();
  return {src:String(c.src||''),title:String(c.title||''),playing:Boolean(c.playing),progress:typeof c.progress==='number'?c.progress:0};
}
function audioPlay(type,arg){
  if(arg===false||arg==='pause'||arg==='stop'){pauseAudio(type);return;}
  if(arg&&typeof arg==='object'){playAudio(type,arg);return;}
  playAudio(type,typeof arg==='string'&&arg&&arg!=='play'&&arg!=='true'?{url:arg}:undefined);
}
function audioSelect(type,audio){playAudio(type,typeof audio==='string'?{url:audio}:audio);}
function audioImport(type,list,replace){if(replace)replaceAudioList(type,list);else appendAudioList(type,list);}
function audioMode(type,mode){setAudioSettings(type,{mode:String(mode||'repeat_all')});}
function audioEnable(type,enabled){setAudioSettings(type,{enabled:enabled!==false});}
function __kdSlashRx(s){
  if(s instanceof RegExp)return s;
  if(typeof s!=='string')return null;
  var m=/^\\/([\\s\\S]+)\\/([dgimsuvy]*)$/.exec(s.trim());
  if(!m)return null;
  try{return new RegExp(m[1],m[2]);}catch(_e){return null;}
}
var __kdPosN2S={0:'before_character_definition',1:'after_character_definition',2:'before_author_note',3:'after_author_note',4:'at_depth',5:'before_example_messages',6:'after_example_messages',7:'outlet'};
var __kdPosS2N={before_character_definition:0,after_character_definition:1,before_author_note:2,after_author_note:3,at_depth:4,before_example_messages:5,after_example_messages:6,outlet:7};
var __kdLogicN2S={0:'and_any',1:'not_all',2:'not_any',3:'and_all'};
var __kdRoleN2S={0:'system',1:'user',2:'assistant'};
function __kdWbAllowed(n){
  if(typeof __KD_LOREBOOK__==='undefined')return true;
  var chatWb=getChatWorldbookName();
  return (Boolean(__KD_LOREBOOK__)&&n===__KD_LOREBOOK__)||(Boolean(chatWb)&&n===chatWb);
}
function getWorldbookNames(){
  var wb=__kdEcoState().worldbooks||{};
  if(Array.isArray(wb.all)&&wb.all.length)return wb.all.slice();
  return typeof __KD_LOREBOOK__==='string'&&__KD_LOREBOOK__?[__KD_LOREBOOK__]:[];
}
function getGlobalWorldbookNames(){var wb=__kdEcoState().worldbooks||{};return Array.isArray(wb.global)?wb.global.slice():[];}
function getCharWorldbookNames(){
  var wb=__kdEcoState().worldbooks||{},ch=wb.char&&typeof wb.char==='object'?wb.char:{};
  var fb=typeof __KD_LOREBOOK__==='string'&&__KD_LOREBOOK__?__KD_LOREBOOK__:null;
  return {primary:typeof ch.primary==='string'&&ch.primary?ch.primary:fb,additional:Array.isArray(ch.additional)?ch.additional.slice():[]};
}
function getChatWorldbookName(){var wb=__kdEcoState().worldbooks||{};return typeof wb.chat==='string'&&wb.chat?wb.chat:null;}
function getAllEnabledWorldbookNames(){
  var seen=new Set(),out=[],push=function(n){if(typeof n==='string'&&n&&!seen.has(n)){seen.add(n);out.push(n);}};
  getGlobalWorldbookNames().forEach(push);
  var ch=getCharWorldbookNames();
  if(ch.primary)push(ch.primary);
  ch.additional.forEach(push);
  push(getChatWorldbookName());
  return out;
}
function __kdToV3Wb(raw,fbUid){
  if(!raw||typeof raw!=='object')raw={};
  var uid=Number.isInteger(Number(raw.uid))?Number(raw.uid):(Number.isInteger(Number(raw.id))?Number(raw.id):(fbUid||0));
  var rs=raw.strategy&&typeof raw.strategy==='object'?raw.strategy:null;
  var rks=Array.isArray(rs&&rs.keys)?rs.keys:(Array.isArray(raw.keys)?raw.keys:(Array.isArray(raw.key)?raw.key:[]));
  var rsec=rs&&rs.keys_secondary&&typeof rs.keys_secondary==='object'?rs.keys_secondary:null;
  var rseck=Array.isArray(rsec&&rsec.keys)?rsec.keys:(Array.isArray(raw.keys_secondary)?raw.keys_secondary:(Array.isArray(raw.keysecondary)?raw.keysecondary:[]));
  var rp=raw.position&&typeof raw.position==='object'?raw.position:null;
  var rec=raw.recursion&&typeof raw.recursion==='object'?raw.recursion:{};
  var eff=raw.effect&&typeof raw.effect==='object'?raw.effect:{};
  var posN=function(x){return typeof x==='number'&&x>0?x:null;};
  var mkK=function(k){return k instanceof RegExp?k:(__kdSlashRx(k)||String(k));};
  var out={
    uid:uid,
    name:typeof raw.name==='string'&&raw.name?raw.name:(typeof raw.comment==='string'?raw.comment:''),
    enabled:typeof raw.enabled==='boolean'?raw.enabled:(raw.disable!==true),
    strategy:{type:(rs&&rs.type)||(raw.constant?'constant':(raw.vectorized?'vectorized':'selective')),keys:rks.map(mkK),keys_secondary:{logic:(rsec&&rsec.logic)||__kdLogicN2S[Number(raw.selectiveLogic||0)]||'and_any',keys:rseck.map(mkK)},scan_depth:rs&&rs.scan_depth!==undefined?rs.scan_depth:(typeof raw.scanDepth==='number'?raw.scanDepth:'same_as_global')},
    position:{type:(rp&&rp.type)||__kdPosN2S[Number(raw.position||0)]||'before_character_definition',role:(rp&&rp.role)||__kdRoleN2S[Number(raw.role||0)]||'system',depth:Number.isFinite(Number(rp?rp.depth:raw.depth))?Number(rp?rp.depth:raw.depth):4,order:Number.isFinite(Number(rp?rp.order:raw.order))?Number(rp?rp.order:raw.order):100},
    content:typeof raw.content==='string'?raw.content:'',
    probability:raw.useProbability===false?100:(typeof raw.probability==='number'?raw.probability:100),
    recursion:{prevent_incoming:Boolean(rec.prevent_incoming!=null?rec.prevent_incoming:raw.excludeRecursion),prevent_outgoing:Boolean(rec.prevent_outgoing!=null?rec.prevent_outgoing:raw.preventRecursion),delay_until:posN(rec.delay_until!=null?rec.delay_until:raw.delayUntilRecursion)},
    effect:{sticky:posN(eff.sticky!=null?eff.sticky:raw.sticky),cooldown:posN(eff.cooldown!=null?eff.cooldown:raw.cooldown),delay:posN(eff.delay!=null?eff.delay:raw.delay)},
  };
  if(raw.extra&&typeof raw.extra==='object')out.extra=__kdEcoClone(raw.extra);
  return out;
}
function __kdToV2Lore(e){
  var v3=__kdToV3Wb(e,0),ks=v3.strategy.keys.map(String),sk=v3.strategy.keys_secondary.keys.map(String);
  return {uid:v3.uid,comment:v3.name,enabled:v3.enabled,content:v3.content,key:ks,keys:ks,keysecondary:sk,keys_secondary:sk,constant:v3.strategy.type==='constant',position:__kdPosS2N[v3.position.type]||0,depth:v3.position.depth,order:v3.position.order,probability:v3.probability};
}
// 写入只走一次宿主调用。读失败可显示旧快照，不能拿旧快照发起删除或整书覆盖。
var __kdWbCache=new Map(),__kdWbPending=new Map(),__kdWbUncertain=new Map();
function __kdWbKey(n){
  var st=__kdEcoState();
  return JSON.stringify([st.characterId,st.sessionId,n]);
}
function __kdWbCached(n){return __kdEcoClone(__kdWbCache.get(__kdWbKey(n))||[]);}
function __kdWbRemember(n,entries){
  var list=entries.map(function(e,i){return __kdToV3Wb(e,i);});
  __kdWbCache.set(__kdWbKey(n),list);
  return __kdEcoClone(list);
}
function __kdWbFailure(err){
  var msg=String(err&&(err.message||err.reason||err.code)||'');
  var code=err&&(err.name==='AbortError'||err.cancelled===true||err.canceled===true)||/cancel|abort|取消/i.test(msg)?'cancelled':
    /timeout|timed out|超时/i.test(msg)?'timeout':
    err==null||/unsupported|unknown (op|method)|不支持/i.test(msg)?'unavailable':
    err===false||err.ok===false?'rejected':'error';
  var reason={cancelled:'已取消世界书操作',timeout:'世界书操作超时',unavailable:'世界书接口不可用',rejected:'宿主拒绝世界书操作',error:'世界书操作失败'};
  return {ok:false,code:code,reason:code==='rejected'&&typeof err.reason==='string'&&err.reason?err.reason:reason[code]};
}
async function __kdWbCall(op,args){
  var timer;
  try{
    var call=__kdEcoCall(op,args);
    var res=typeof clearTimeout==='function'?await Promise.race([call,new Promise(function(_,reject){
      timer=setTimeout(function(){reject(new Error('世界书操作超时'));},15000);
    })]):await call;
    if(res==null||res===false||res.ok===false||res.cancelled===true||res.canceled===true)throw res;
    return res;
  }finally{if(timer!==undefined)clearTimeout(timer);}
}
async function __kdWbRead(n){
  if(!__kdWbAllowed(n))throw false;
  // 资源帧的旧接口只持有启动时副本，已接入 RPC 的帧应以宿主重读为准。
  var legacy=typeof __kdPrevTh==='object'&&__kdPrevTh&&typeof __kdPrevTh.getWorldbook==='function'
    &&typeof globalThis.__kdSandboxRpc!=='function'&&typeof globalThis.__kdResourceTavernCall!=='function'&&typeof globalThis.__kdTavernCall!=='function';
  var key=__kdWbKey(n);
  var list=legacy?await __kdPrevTh.getWorldbook(n):await __kdWbCall('lorebook-entries',[n]);
  if(key!==__kdWbKey(n))throw false;
  if(!Array.isArray(list))throw null;
  return __kdWbRemember(n,list);
}
async function getWorldbook(name){
  var n=String(name||'');
  if(!__kdWbAllowed(n))return [];
  try{return await __kdWbRead(n);}catch(_e){return __kdWbCached(n);}
}
async function replaceWorldbook(name,entries){
  var arr=Array.isArray(entries)?entries.map(function(e,i){return __kdToV3Wb(e,i);}):[];
  return setLorebookEntries(name,arr);
}
async function updateWorldbookWith(name,updater){
  var n=String(name||''),scope=__kdWbKey(n),cur;
  try{cur=await __kdWbRead(n);}catch(_e){return __kdWbAllowed(n)?__kdWbCached(n):[];}
  if(typeof updater!=='function')return cur;
  var next=await updater(cur);
  if(scope!==__kdWbKey(n))return [];
  await replaceWorldbook(n,Array.isArray(next)?next:cur);
  return __kdWbCached(n);
}
function __kdWbAdded(oldIds,after,requested,ids){
  var confirmed=Array.isArray(ids)?new Set(ids):null;
  // 重试时宿主的编辑视图已移除头部装饰器。只对比投影，提交与缓存仍保留各自原文。
  var drafts=requested.map(function(e){
    var d=__kdToV3Wb(e,0),body=d.content;
    if(body.startsWith('@@')){
      var lines=body.split('\\n'),visible=[],i=0;
      while(i<lines.length&&lines[i].startsWith('@@')){
        if(lines[i].startsWith('@@@'))visible.push(lines[i].slice(1).trimEnd());
        i++;
      }
      body=visible.concat(lines.slice(i)).join('\\n');
    }
    return {name:d.name,content:d.content,body:body};
  });
  return after.filter(function(e){
    if(oldIds.has(e.uid)||(confirmed&&!confirmed.has(e.uid)))return false;
    var i=drafts.findIndex(function(d){return d.name===e.name&&(d.content===e.content||d.body===e.content);});
    if(i<0)return false;
    drafts.splice(i,1);
    oldIds.add(e.uid);
    return true;
  });
}
function __kdWbResult(creating,worldbook,changes,count,failure){
  var status=failure||(changes.length===count?{ok:true}:{ok:false,code:'partial',reason:'仅部分世界书条目得到确认'});
  var out=Object.assign({worldbook:worldbook},status);
  out[creating?'new_entries':'deleted_entries']=changes;
  return out;
}
async function __kdWbWrite(n,creating,items,before,key){
  var ids=new Set(before.map(function(e){return e.uid;})),scope=__kdWbKey(n);
  if(creating&&__kdWbUncertain.has(key)){
    // 上次调用未收到回包。重试时先认领已落库的新增行，避免再追加一次。
    var recovered=__kdWbAdded(__kdWbUncertain.get(key),before,items);
    __kdWbUncertain.delete(key);
    if(recovered.length)return __kdWbResult(true,before,recovered,items.length);
  }
  try{
    var res=await __kdWbCall(creating?'lorebook-create':'lorebook-delete',[n,items]);
    if(scope!==__kdWbKey(n))throw false;
    var after=Array.isArray(res.entries)?__kdWbRemember(n,res.entries):await __kdWbRead(n);
    var changed;
    if(creating){
      changed=__kdWbAdded(ids,after,items,res.created_ids);
    }else{
      var wanted=new Set(items),remain=new Set(after.map(function(e){return e.uid;}));
      changed=before.filter(function(e){return wanted.has(e.uid)&&!remain.has(e.uid);});
    }
    var count=creating?res.created:res.deleted;
    if(Number.isInteger(count))changed=changed.slice(0,Math.max(0,count));
    return __kdWbResult(creating,after,changed,items.length);
  }catch(err){
    var failure=__kdWbFailure(err);
    if(creating&&failure.code!=='rejected'&&failure.code!=='cancelled'){
      if(__kdWbUncertain.size>=8)__kdWbUncertain.delete(__kdWbUncertain.keys().next().value);
      __kdWbUncertain.set(key,ids);
    }
    return __kdWbResult(creating,__kdWbCached(n),[],items.length,failure);
  }
}
async function __kdWbOnce(n,creating,items,work){
  var key=JSON.stringify([__kdWbKey(n),creating,items],function(_k,v){return v instanceof RegExp?String(v):v;});
  if(__kdWbPending.has(key))return __kdEcoClone(await __kdWbPending.get(key));
  var pending=work(key);
  __kdWbPending.set(key,pending);
  try{return await pending;}finally{__kdWbPending.delete(key);}
}
function __kdWbReadFailure(n,creating,err){
  return __kdWbResult(creating,__kdWbAllowed(n)?__kdWbCached(n):[],[],0,__kdWbFailure(err));
}
function createWorldbookEntries(name,newEntries){
  var n=String(name||''),add=Array.isArray(newEntries)?__kdEcoClone(newEntries):[];
  return __kdWbOnce(n,true,add,async function(key){
    var before;
    try{before=await __kdWbRead(n);}catch(err){return __kdWbReadFailure(n,true,err);}
    if(!add.length)return __kdWbResult(true,before,[],0);
    return __kdWbWrite(n,true,add,before,key);
  });
}
async function deleteWorldbookEntries(name,predicate){
  var n=String(name||''),before;
  try{before=await __kdWbRead(n);}catch(err){return __kdWbReadFailure(n,false,err);}
  var ids=before.filter(function(e){
    return typeof predicate==='function'&&predicate(__kdEcoClone(e));
  }).map(function(e){return e.uid;});
  if(!ids.length)return __kdWbResult(false,before,[],0);
  return __kdWbOnce(n,false,ids,function(key){return __kdWbWrite(n,false,ids,before,key);});
}
function getLorebooks(){return getWorldbookNames();}
function getCharLorebooks(){return getCharWorldbookNames();}
function getCurrentCharPrimaryLorebook(){return getCharWorldbookNames().primary;}
function getChatLorebook(){return getChatWorldbookName();}
async function getLorebookEntries(name){
  try{return (await __kdWbRead(String(name||''))).map(__kdToV2Lore);}catch(_e){return null;}
}
async function setLorebookEntries(name,entries){
  var n=String(name||''),key=__kdWbKey(n);
  if(!__kdWbAllowed(n))return false;
  try{
    var res=await __kdWbCall('lorebook-set',[n,Array.isArray(entries)?entries:[]]);
    if(key!==__kdWbKey(n))return false;
    if(Array.isArray(res.entries))__kdWbRemember(n,res.entries);
    else await __kdWbRead(n);
    return res;
  }catch(_e){return false;}
}
async function createLorebookEntries(name,entries){
  var res=await createWorldbookEntries(name,entries);
  return {ok:res.ok,code:res.code,reason:res.reason,created:res.new_entries.length,entries:res.worldbook.map(__kdToV2Lore)};
}
function replaceLorebookEntries(name,entries){return setLorebookEntries(name,entries);}
async function updateLorebookEntriesWith(name,updater){
  var n=String(name||''),scope=__kdWbKey(n),cur=await getLorebookEntries(n);
  if(!Array.isArray(cur)||typeof updater!=='function')return cur;
  var next=await updater(cur);
  if(scope!==__kdWbKey(n))return null;
  await setLorebookEntries(n,Array.isArray(next)?next:cur);
  return __kdWbCached(n).map(__kdToV2Lore);
}
async function getOrCreateChatWorldbook(name){
  var st=__kdEcoState(),scope=__kdWbKey(''),wb=st.worldbooks||(st.worldbooks={all:[],global:[],char:{primary:null,additional:[]},chat:null});
  if(typeof wb.chat==='string'&&wb.chat)return wb.chat;
  var resolved;
  try{resolved=await __kdWbCall('chat-worldbook-get-or-create',[typeof name==='string'?name:undefined]);}
  catch(_e){return null;}
  if(scope!==__kdWbKey('')||typeof resolved!=='string'||!resolved)return null;
  wb.chat=resolved;
  if(!Array.isArray(wb.all))wb.all=[];
  if(wb.all.indexOf(resolved)===-1)wb.all.push(resolved);
  return resolved;
}
function getCharAvatarPath(characterName){
  var st=__kdEcoState();
  if(typeof characterName==='string'&&characterName.trim()&&Array.isArray(st.characters)){
    var hit=st.characters.find(function(c){return c&&(c.name===characterName||c.id===characterName);});
    if(hit&&(hit.avatar_path||hit.avatar))return String(hit.avatar_path||hit.avatar);
  }
  return String(st.charAvatarPath||'');
}
function getPersonaAvatarPath(){return String(__kdEcoState().userAvatarPath||'');}
function getCurrentCharacterName(){return String(__kdEcoState().characterName||'');}
function formatAsDisplayedMessage(text,option){
  var st=__kdEcoState(),o=option&&typeof option==='object'?option:{},mid=o.message_id===undefined?'last':o.message_id;
  var msgs=Array.isArray(st.messages)?st.messages:[],lastIdx=msgs.length-1,idx=lastIdx;
  if(mid==='last_user'||mid==='last_char'){
    var want=mid==='last_user'?'user':'assistant';
    idx=-1;for(var i=lastIdx;i>=0;i--)if(msgs[i]&&msgs[i].role===want&&!msgs[i].is_hidden){idx=i;break;}
  }else if(typeof mid==='number'&&Number.isInteger(mid))idx=mid<0?msgs.length+mid:mid;
  var msg=idx>=0&&idx<msgs.length?msgs[idx]:null,depth=idx>=0&&lastIdx>=idx?lastIdx-idx:0;
  var formatted=formatAsTavernRegexedString(String(text==null?'':text),msg&&msg.role==='user'?'user_input':'ai_output','display',{depth:depth});
  var mdFn=typeof __kdRenderMarkdown==='function'?__kdRenderMarkdown:(typeof __kdBuiltin==='object'&&__kdBuiltin&&typeof __kdBuiltin.renderMarkdown==='function'?__kdBuiltin.renderMarkdown:null);
  return mdFn?mdFn(formatted):formatted;
}
function refreshOneMessage(messageId){
  var mid=Number(messageId);
  if(Number.isInteger(mid))__kdEcoPost('refresh-message',{message_id:mid});
  return Promise.resolve();
}
function __kdEcoSyncDelta(delta){
  if(!delta||typeof delta!=='object')return;
  var st=__kdEcoState();
  if(Array.isArray(delta.regexes))st.regexes=__kdEcoClone(delta.regexes);
  if(typeof delta.characterRegexEnabled==='boolean')st.characterRegexEnabled=delta.characterRegexEnabled;
  if(typeof delta.presetName==='string')st.presetName=delta.presetName;
  if(Array.isArray(delta.presetNames))st.presetNames=__kdEcoClone(delta.presetNames);
  if(delta.presets&&typeof delta.presets==='object')st.presets=__kdEcoClone(delta.presets);
  if(delta.audio&&typeof delta.audio==='object')st.audio=__kdEcoClone(delta.audio);
}
var __kdEcoExports={getTavernRegexes,isCharacterTavernRegexesEnabled,formatAsTavernRegexedString,replaceTavernRegexes,updateTavernRegexesWith,registerMacroLike,unregisterMacroLike,injectPrompts,uninjectPrompts,generate,generateRaw,stopGenerationById,stopAllGeneration,getPreset,getPresetNames,getLoadedPresetName,replacePreset,setPreset,updatePresetWith,loadPreset,playAudio,pauseAudio,getAudioList,replaceAudioList,appendAudioList,getAudioSettings,setAudioSettings,getCurrentAudio,audioPlay,audioSelect,audioImport,audioMode,audioEnable,getWorldbookNames,getGlobalWorldbookNames,getAllEnabledWorldbookNames,getCharWorldbookNames,getChatWorldbookName,getWorldbook,replaceWorldbook,updateWorldbookWith,createWorldbookEntries,deleteWorldbookEntries,getLorebooks,getCharLorebooks,getCurrentCharPrimaryLorebook,getChatLorebook,getLorebookEntries,setLorebookEntries,createLorebookEntries,replaceLorebookEntries,updateLorebookEntriesWith,getOrCreateChatWorldbook,getCharAvatarPath,getPersonaAvatarPath,getCurrentCharacterName,formatAsDisplayedMessage,refreshOneMessage};
`;
}
