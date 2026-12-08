// chat-worldbook.ts — JSR v4.13.0 同步聊天消息读取 + 同步世界书名查询 + 异步 V3 世界书 & V2 Lorebook 映射

/** 生成聊天消息与世界书 API JS 源码段（依赖外层 __kdState, __kdClone, __kdThCallHost, substitudeMacros） */
export function buildChatWorldbookRuntimeJs(): string {
  return `
function __kdParseMsgRange(range,len){
  if(len<=0)return null;
  var max=len-1;
  var clamp=function(v){var r=v<0?max+v+1:v;return r<0?0:(r>max?max:r);};
  if(typeof range==='number'){
    if(!Number.isInteger(range))return null;
    var c=clamp(range);
    return {start:c,end:c};
  }
  var raw=String(range==null?'':range).trim();
  if(!raw)return null;
  var demacro=typeof substitudeMacros==='function'?substitudeMacros(raw):raw.replace(/\\{\\{\\s*lastMessageId\\s*\\}\\}/gi,String(max));
  var s=demacro.trim();
  if(s.toLowerCase()==='all')return {start:0,end:max};
  if(s.toLowerCase()==='latest')return {start:max,end:max};
  if(/^-?\\d+$/.test(s)){var one=clamp(Number(s));return {start:one,end:one};}
  var m=/^(-?\\d+)\\s*-\\s*(-?\\d+)$/.exec(s);
  if(!m)return null;
  var a=clamp(Number(m[1])),b=clamp(Number(m[2]));
  return a<=b?{start:a,end:b}:{start:b,end:a};
}
function getLastMessageId(){
  var msgs=__kdState.messages||[];
  if(msgs.length>0)return msgs.length-1;
  return typeof __kdState.lastMessageId==='number'?__kdState.lastMessageId:-1;
}
function getCurrentMessageId(){
  return typeof __kdState.currentMessageId==='number'?__kdState.currentMessageId:-1;
}
function getChatMessages(range,opts){
  var o=opts&&typeof opts==='object'?opts:{};
  var roleFilter=o.role||'all';
  var hideState=o.hide_state||'all';
  var includeSwipes=o.include_swipes===true;
  var msgs=__kdState.messages||[];
  var span=__kdParseMsgRange(range===undefined?'0-{{lastMessageId}}':range,msgs.length);
  if(!span)return [];
  var out=[];
  for(var i=span.start;i<=span.end;i++){
    var m=msgs[i];
    if(!m)continue;
    var role=m.role==='user'?'user':(m.role==='system'?'system':'assistant');
    var hidden=Boolean(m.is_hidden||role==='system');
    if(roleFilter!=='all'&&role!==roleFilter)continue;
    if(hideState==='hidden'&&!hidden)continue;
    if(hideState==='unhidden'&&hidden)continue;
    var swId=typeof m.swipe_id==='number'&&m.swipe_id>=0?m.swipe_id:0;
    var swipes=Array.isArray(m.swipes)&&m.swipes.length>0?m.swipes.map(String):[String(m.message==null?'':m.message)];
    var swLen=swipes.length;
    var swData=[];var swInfo=[];
    for(var j=0;j<swLen;j++){
      swData.push((Array.isArray(m.swipes_data)&&m.swipes_data[j]&&typeof m.swipes_data[j]==='object')?__kdClone(m.swipes_data[j]):(j===swId&&m.data&&typeof m.data==='object'?__kdClone(m.data):{}));
      swInfo.push((Array.isArray(m.swipes_info)&&m.swipes_info[j]&&typeof m.swipes_info[j]==='object')?__kdClone(m.swipes_info[j]):(j===swId&&m.extra&&typeof m.extra==='object'?__kdClone(m.extra):{}));
    }
    var safeSw=swId<swLen?swId:0;
    var msgName=typeof m.name==='string'&&m.name?m.name:(role==='user'?(__kdState.userName||'用户'):(__kdState.characterName||''));
    if(includeSwipes){
      out.push({message_id:i,name:msgName,role:role,is_hidden:hidden,swipe_id:safeSw,swipes:swipes,swipes_data:swData,swipes_info:swInfo});
    }else{
      out.push({message_id:i,name:msgName,role:role,is_hidden:hidden,message:String(m.message!=null?m.message:(swipes[safeSw]||'')),data:swData[safeSw]||{},extra:swInfo[safeSw]||{},swipe_id:safeSw,swipes:swipes,swipes_data:swData});
    }
  }
  return out;
}
function setChatMessages(messages,opts){
  var arr=Array.isArray(messages)?messages:[messages];
  if(typeof globalThis.__kdSandboxRpc==='function')return __kdThCallHost('chat-messages-set',[arr,opts&&typeof opts==='object'?opts:{}]);
  if(__kdPrevTh&&typeof __kdPrevTh.setChatMessages==='function')return __kdPrevTh.setChatMessages(arr,opts);
  return __kdThCallHost('chat-messages-set',[arr,opts&&typeof opts==='object'?opts:{}]);
}
function setChatMessage(fieldValues,messageId,opts){
  var rec=typeof fieldValues==='string'?{message_id:messageId,message:fieldValues}:Object.assign({message_id:messageId},fieldValues||{});
  return setChatMessages([rec],opts);
}
function createChatMessages(messages,opts){
  var arr=Array.isArray(messages)?messages:[messages];
  if(typeof globalThis.__kdSandboxRpc==='function')return __kdThCallHost('chat-messages-create',[arr,opts&&typeof opts==='object'?opts:{}]);
  if(__kdPrevTh&&typeof __kdPrevTh.createChatMessages==='function')return __kdPrevTh.createChatMessages(arr,opts);
  return __kdThCallHost('chat-messages-create',[arr,opts&&typeof opts==='object'?opts:{}]);
}
function deleteChatMessages(ids,opts){
  var arr=Array.isArray(ids)?ids:[ids];
  return __kdThCallHost('chat-messages-delete',[arr,opts&&typeof opts==='object'?opts:{}]);
}
function updateChatMessagesWith(range,fn,opts){
  var msgs=getChatMessages(range,{include_swipes:true});
  if(typeof fn!=='function')return Promise.resolve(msgs);
  return Promise.resolve(fn(msgs)).then(function(res){
    var next=Array.isArray(res)?res:msgs;
    return setChatMessages(next,opts).then(function(){return next;});
  });
}
function getWorldbookNames(){
  var wb=__kdState.worldbooks||{};
  return Array.isArray(wb.all)?wb.all.slice():[];
}
function getGlobalWorldbookNames(){
  var wb=__kdState.worldbooks||{};
  return Array.isArray(wb.global)?wb.global.slice():[];
}
function getCharWorldbookNames(){
  var wb=__kdState.worldbooks||{};
  var ch=wb.char&&typeof wb.char==='object'?wb.char:{};
  return {
    primary:typeof ch.primary==='string'&&ch.primary?ch.primary:null,
    additional:Array.isArray(ch.additional)?ch.additional.slice():[],
  };
}
function getChatWorldbookName(){
  var wb=__kdState.worldbooks||{};
  return typeof wb.chat==='string'&&wb.chat?wb.chat:null;
}
function getAllEnabledWorldbookNames(){
  var seen=new Set(),out=[];
  var push=function(n){if(typeof n==='string'&&n&&!seen.has(n)){seen.add(n);out.push(n);}};
  getGlobalWorldbookNames().forEach(push);
  var ch=getCharWorldbookNames();
  if(ch.primary)push(ch.primary);
  ch.additional.forEach(push);
  var chatWb=getChatWorldbookName();
  if(chatWb)push(chatWb);
  return out;
}
var __kdPosN2S={0:'before_character_definition',1:'after_character_definition',2:'before_author_note',3:'after_author_note',4:'at_depth',5:'before_example_messages',6:'after_example_messages',7:'outlet'};
var __kdPosS2N={before_character_definition:0,after_character_definition:1,before_author_note:2,after_author_note:3,at_depth:4,before_example_messages:5,after_example_messages:6,outlet:7};
var __kdLogicN2S={0:'and_any',1:'not_all',2:'not_any',3:'and_all'};
var __kdRoleN2S={0:'system',1:'user',2:'assistant'};
function __kdToV3Wb(raw,fallbackUid){
  if(!raw||typeof raw!=='object')raw={};
  var uid=Number.isInteger(Number(raw.uid))?Number(raw.uid):(Number.isInteger(Number(raw.id))?Number(raw.id):(fallbackUid||0));
  var name=typeof raw.name==='string'&&raw.name?raw.name:(typeof raw.comment==='string'?raw.comment:'');
  var enabled=typeof raw.enabled==='boolean'?raw.enabled:(raw.disable!==true);
  var rs=raw.strategy&&typeof raw.strategy==='object'?raw.strategy:null;
  var rks=Array.isArray(rs&&rs.keys)?rs.keys:(Array.isArray(raw.keys)?raw.keys:(Array.isArray(raw.key)?raw.key:[]));
  var rsec=rs&&rs.keys_secondary&&typeof rs.keys_secondary==='object'?rs.keys_secondary:null;
  var rseck=Array.isArray(rsec&&rsec.keys)?rsec.keys:(Array.isArray(raw.keys_secondary)?raw.keys_secondary:(Array.isArray(raw.keysecondary)?raw.keysecondary:[]));
  var logic=(rsec&&rsec.logic)||__kdLogicN2S[Number(raw.selectiveLogic||0)]||'and_any';
  var stType=(rs&&rs.type)||(raw.constant?'constant':(raw.vectorized?'vectorized':'selective'));
  var sd=rs&&rs.scan_depth!==undefined?rs.scan_depth:(typeof raw.scanDepth==='number'?raw.scanDepth:'same_as_global');
  var rp=raw.position&&typeof raw.position==='object'?raw.position:null;
  var pType=(rp&&rp.type)||__kdPosN2S[Number(raw.position||0)]||'before_character_definition';
  var pRole=(rp&&rp.role)||__kdRoleN2S[Number(raw.role||0)]||'system';
  var pDepth=Number.isFinite(Number(rp?rp.depth:raw.depth))?Number(rp?rp.depth:raw.depth):4;
  var pOrder=Number.isFinite(Number(rp?rp.order:raw.order))?Number(rp?rp.order:raw.order):100;
  var rec=raw.recursion&&typeof raw.recursion==='object'?raw.recursion:{};
  var eff=raw.effect&&typeof raw.effect==='object'?raw.effect:{};
  var posNum=function(x){return typeof x==='number'&&x>0?x:null;};
  var out={
    uid:uid,name:name,enabled:enabled,
    strategy:{type:stType,keys:rks.map(function(k){return k instanceof RegExp?k:(__kdParseRegex(k)||String(k));}),keys_secondary:{logic:logic,keys:rseck.map(function(k){return k instanceof RegExp?k:(__kdParseRegex(k)||String(k));})},scan_depth:sd},
    position:{type:pType,role:pRole,depth:pDepth,order:pOrder},
    content:typeof raw.content==='string'?raw.content:'',
    probability:raw.useProbability===false?100:(typeof raw.probability==='number'?raw.probability:100),
    recursion:{prevent_incoming:Boolean(rec.prevent_incoming!=null?rec.prevent_incoming:raw.excludeRecursion),prevent_outgoing:Boolean(rec.prevent_outgoing!=null?rec.prevent_outgoing:raw.preventRecursion),delay_until:posNum(rec.delay_until!=null?rec.delay_until:raw.delayUntilRecursion)},
    effect:{sticky:posNum(eff.sticky!=null?eff.sticky:raw.sticky),cooldown:posNum(eff.cooldown!=null?eff.cooldown:raw.cooldown),delay:posNum(eff.delay!=null?eff.delay:raw.delay)}
  };
  if(raw.extra&&typeof raw.extra==='object')out.extra=__kdClone(raw.extra);
  return out;
}
function __kdToV2Lore(e){
  var v3=__kdToV3Wb(e,0);
  var ks=v3.strategy.keys.map(String);
  var sk=v3.strategy.keys_secondary.keys.map(String);
  return {uid:v3.uid,comment:v3.name,enabled:v3.enabled,content:v3.content,key:ks,keys:ks,keysecondary:sk,keys_secondary:sk,constant:v3.strategy.type==='constant',position:__kdPosS2N[v3.position.type]||0,depth:v3.position.depth,order:v3.position.order,probability:v3.probability};
}
var __kdWbCache={};
function getWorldbook(name){
  var wbName=String(name||'');
  var load=(typeof globalThis.__kdSandboxRpc==='function')
    ?__kdThCallHost('lorebook-entries',[wbName])
    :(__kdPrevTh&&typeof __kdPrevTh.getWorldbook==='function'?Promise.resolve(__kdPrevTh.getWorldbook(wbName)):__kdThCallHost('lorebook-entries',[wbName]));
  return Promise.resolve(load).then(function(list){
    if(Array.isArray(list)){
      var mapped=list.map(function(e,idx){return __kdToV3Wb(e,idx);});
      __kdWbCache[wbName]=mapped;
      return __kdClone(mapped);
    }
    if(Array.isArray(__kdWbCache[wbName]))return __kdClone(__kdWbCache[wbName]);
    return [];
  });
}
function replaceWorldbook(name,entries){
  var wbName=String(name||'');
  var arr=Array.isArray(entries)?entries.map(function(e,i){return __kdToV3Wb(e,i);}):[];
  __kdWbCache[wbName]=arr;
  if(typeof globalThis.__kdSandboxRpc!=='function'&&__kdPrevTh&&typeof __kdPrevTh.replaceWorldbook==='function'){
    return Promise.resolve(__kdPrevTh.replaceWorldbook(wbName,arr)).then(function(){return undefined;});
  }
  return __kdThCallHost('lorebook-set',[wbName,arr]).then(function(){return undefined;});
}
function updateWorldbookWith(name,updater){
  return getWorldbook(name).then(function(cur){
    if(typeof updater!=='function')return cur;
    return Promise.resolve(updater(cur)).then(function(next){
      var list=Array.isArray(next)?next:cur;
      return replaceWorldbook(name,list).then(function(){return getWorldbook(name);});
    });
  });
}
function createWorldbookEntries(name,newEntries){
  var add=Array.isArray(newEntries)?newEntries:[];
  var created=[];
  return updateWorldbookWith(name,function(cur){
    var maxUid=cur.reduce(function(m,e){return Math.max(m,Number(e.uid)||0);},-1);
    created=add.map(function(e){maxUid+=1;return __kdToV3Wb(Object.assign({},e,{uid:e&&Number.isInteger(Number(e.uid))?Number(e.uid):maxUid}),maxUid);});
    return cur.concat(created);
  }).then(function(wb){return {worldbook:wb,new_entries:__kdClone(created)};});
}
function deleteWorldbookEntries(name,predicate){
  var deleted=[];
  return updateWorldbookWith(name,function(cur){
    var kept=[];
    for(var i=0;i<cur.length;i++){
      if(typeof predicate==='function'&&predicate(cur[i]))deleted.push(cur[i]);
      else kept.push(cur[i]);
    }
    return kept;
  }).then(function(wb){return {worldbook:wb,deleted_entries:__kdClone(deleted)};});
}
function getLorebooks(){return getWorldbookNames();}
function getCharLorebooks(){return getCharWorldbookNames();}
function getCurrentCharPrimaryLorebook(){return getCharWorldbookNames().primary;}
function getChatLorebook(){return getChatWorldbookName();}
function getLorebookEntries(name){
  return __kdThCallHost('lorebook-entries',[String(name||'')]).then(function(list){
    return Array.isArray(list)?list.map(__kdToV2Lore):null;
  });
}
function setLorebookEntries(name,entries){
  return __kdThCallHost('lorebook-set',[String(name||''),Array.isArray(entries)?entries:[]]);
}
function createLorebookEntries(name,entries){
  return __kdThCallHost('lorebook-create',[String(name||''),Array.isArray(entries)?entries:[]]);
}
function replaceLorebookEntries(name,entries){return setLorebookEntries(name,entries);}
function updateLorebookEntriesWith(name,updater){
  return getLorebookEntries(name).then(function(cur){
    if(!Array.isArray(cur)||typeof updater!=='function')return cur;
    return Promise.resolve(updater(cur)).then(function(next){
      var list=Array.isArray(next)?next:cur;
      return setLorebookEntries(name,list).then(function(){return list;});
    });
  });
}
`;
}
