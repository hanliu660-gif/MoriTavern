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
`;
}
