// outbound-hook.ts — 零密钥出站发包钩子桥（仅注入长驻卡/预设/全局脚本沙箱，绝不赋予真实外网权限）
//
// 安全边界：
// - 立刻覆写并丢弃浏览器原生 fetch，替换为纯内存虚拟 __kdBaseFetch（双重防线：CSP connect-src 'none' + 无原生 fetch 引用）；
// - 脚本永远不接触 API Key、上游真实 URL 或宿主 api_token；
// - 当宿主发来 `run-outbound-hooks` 时，按 SillyTavern 真实顺序依次运行：
//     1) CHAT_COMPLETION_SETTINGS_READY
//     2) CHAT_COMPLETION_PROMPT_READY（支持呼噜呼噜微脚本 403 词 U+2800 / 动态三槽 / Auto-Yield 原地修改）
//     3) 虚拟 window.fetch('/api/backends/chat-completions/generate', ...)（支持双马尾 / 卢克之光等完整出站管线改包）
// - __kdBaseFetch 捕获被插件改写后的请求体后立即返回干净合成响应并回传宿主，绝不发任何外网请求。

export const OUTBOUND_HOOK_BRIDGE_SCRIPT = `
const __kdOutboundMeta={model:'',presetName:'',chatCompletionSource:'custom',temperature:0.9,topP:1.0,maxTokens:32768,sessionId:''};
let __kdOutboundCapture=null;
const __kdIsOutboundEndpoint=function(u){
  const s=String(u||'');
  return /\\/api\\/backends\\/chat-completions\\/generate|\\/chat\\/completions|\\/v1\\/responses|:(?:streamG|g)enerateContent/i.test(s);
};
const __kdBuildSyntheticResponse=function(isStream){
  if(typeof Response==='function'){
    if(isStream){
      const sse='data: {"id":"mori-hook","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"content":""},"finish_reason":"stop"}]}\\n\\ndata: [DONE]\\n\\n';
      return new Response(sse,{status:200,headers:{'Content-Type':'text/event-stream'}});
    }
    return new Response(JSON.stringify({id:'mori-hook',object:'chat.completion',choices:[{index:0,message:{role:'assistant',content:''},finish_reason:'stop'}]}),{status:200,headers:{'Content-Type':'application/json'}});
  }
  return {ok:true,status:200,headers:{get:function(){return isStream?'text/event-stream':'application/json';}},text:async function(){return '';},json:async function(){return {choices:[]};},clone:function(){return this;}};
};
const __kdBaseFetch=async function(input,init){
  const url=typeof input==='string'?input:(input&&typeof input.url==='string'?input.url:String(input||''));
  if(url.indexOf('/csrf-token')>=0){
    const body=JSON.stringify({token:'mori-sandbox-csrf'});
    return typeof Response==='function'?new Response(body,{status:200,headers:{'Content-Type':'application/json'}}):{ok:true,status:200,json:async function(){return {token:'mori-sandbox-csrf'};},text:async function(){return body;}};
  }
  const cap=__kdOutboundCapture;
  if(cap&&!cap.done&&__kdIsOutboundEndpoint(url)){
    let rawBody='';
    try{
      if(init&&typeof init.body==='string')rawBody=init.body;
      else if(init&&init.body!=null&&typeof init.body.toString==='function')rawBody=String(init.body);
      else if(input&&typeof input==='object'&&typeof input.clone==='function')rawBody=await input.clone().text();
    }catch(_e){}
    let parsed=null;
    try{if(rawBody)parsed=JSON.parse(rawBody);}catch(_e){}
    cap.done=true;
    cap.resolve(parsed);
    return __kdBuildSyntheticResponse(Boolean(parsed&&parsed.stream!==false));
  }
  return Promise.reject(new TypeError('Sandbox network disabled'));
};
try{
  Object.defineProperty(globalThis,'fetch',{configurable:true,writable:true,enumerable:true,value:__kdBaseFetch});
}catch(_e){
  try{globalThis.fetch=__kdBaseFetch;}catch(_e2){}
}
const __kdScriptWin=(function(){
  const bindCache=new WeakMap();
  const proxy=new Proxy({},{
    get:function(_t,k){
      if(k==='top'||k==='window'||k==='self'||k==='frames'||k==='globalThis')return proxy;
      if(k==='parent')return globalThis.__kdParentProxy||proxy;
      if(k==='frameElement')return null;
      if(k==='fetch')return globalThis.fetch;
      const v=globalThis[k];
      if(typeof v==='function'&&!('prototype' in v)&&Function.prototype.toString.call(v).indexOf('[native code]')>=0){
        let b=bindCache.get(v);
        if(!b){b=v.bind(globalThis);bindCache.set(v,b);}
        return b;
      }
      return v;
    },
    set:function(_t,k,v){
      if(k==='top'||k==='parent'||k==='window'||k==='self'||k==='frames'||k==='globalThis'||k==='frameElement')return true;
      globalThis[k]=v;
      return true;
    },
    has:function(_t,k){
      if(k==='top'||k==='parent'||k==='window'||k==='self'||k==='frames'||k==='globalThis'||k==='frameElement')return true;
      return k in globalThis;
    },
    deleteProperty:function(_t,k){
      if(k==='top'||k==='parent'||k==='window'||k==='self'||k==='frames'||k==='globalThis'||k==='frameElement')return true;
      try{return delete globalThis[k];}catch(_e){return false;}
    },
    getOwnPropertyDescriptor:function(_t,k){
      if(k==='top'||k==='parent'||k==='window'||k==='self'||k==='frames'||k==='globalThis'||k==='frameElement'){
        return {configurable:true,enumerable:true,writable:false,value:proxy[k]};
      }
      const d=Object.getOwnPropertyDescriptor(globalThis,k);
      return d?Object.assign({},d,{configurable:true}):undefined;
    },
    defineProperty:function(t,k,desc){
      if(k==='top'||k==='parent'||k==='window'||k==='self'||k==='frames'||k==='globalThis'||k==='frameElement')return true;
      try{
        Object.defineProperty(globalThis,k,desc);
        if(desc&&desc.configurable===false){try{Object.defineProperty(t,k,desc);}catch(_e){}}
        return true;
      }catch(_e){return false;}
    },
    ownKeys:function(){return Reflect.ownKeys(globalThis);},
  });
  return proxy;
})();
globalThis.__kdScriptWin=__kdScriptWin;
const __kdFireEventSerial=async function(ev,args){
  const list=__kdEventBus.get(String(ev));
  if(!list||list.length===0)return false;
  const arr=Array.isArray(args)?args:(args===undefined?[]:[args]);
  const snap=list.slice();
  for(let i=0;i<snap.length;i++){
    const rec=snap[i];
    if(rec.once)eventRemoveListener(ev,rec.fn);
    try{
      await Promise.resolve(rec.fn.apply(null,arr));
    }catch(e){
      warn('出站事件钩子出错('+String(ev)+'): '+(e&&e.message?e.message:e));
    }
  }
  return true;
};
globalThis.__kdRunOutboundHooks=async function(hookId,payload){
  try{
    const p=payload&&typeof payload==='object'?payload:{};
    __kdOutboundMeta.model=String(p.model||'');
    __kdOutboundMeta.presetName=String(p.preset_name||'');
    __kdOutboundMeta.chatCompletionSource=String(p.chat_completion_source||'custom');
    if(typeof p.temperature==='number')__kdOutboundMeta.temperature=p.temperature;
    if(typeof p.top_p==='number')__kdOutboundMeta.topP=p.top_p;
    if(typeof p.max_tokens==='number')__kdOutboundMeta.maxTokens=p.max_tokens;
    if(typeof p.session_id==='string'&&p.session_id){
      __kdOutboundMeta.sessionId=p.session_id;
      __kdStCtxCache.chatId=p.session_id;
    }
    const settingsListeners=__kdEventBus.get(tavern_events.CHAT_COMPLETION_SETTINGS_READY);
    const promptListeners=__kdEventBus.get(tavern_events.CHAT_COMPLETION_PROMPT_READY);
    const hasPromptListeners=Boolean((settingsListeners&&settingsListeners.length>0)||(promptListeners&&promptListeners.length>0));
    const hasFetchHook=typeof globalThis.fetch==='function'&&globalThis.fetch!==__kdBaseFetch;
    if(!hasPromptListeners&&!hasFetchHook){
      send('outbound-hook-result',{hookId:hookId,ok:true,modified:false,promptHooked:false,fetchHooked:false});
      return;
    }
    const srcMsgs=Array.isArray(p.messages)?p.messages.map(function(m){return {role:String(m.role||'user'),content:m.content==null?'':m.content};}):[];
    let working={
      type:String(p.gen_type||'normal'),
      model:__kdOutboundMeta.model,
      chat_completion_source:__kdOutboundMeta.chatCompletionSource,
      messages:srcMsgs,
      temperature:__kdOutboundMeta.temperature,
      top_p:__kdOutboundMeta.topP,
      max_tokens:__kdOutboundMeta.maxTokens,
      stream:p.stream!==false,
    };
    if(typeof p.reasoning_effort==='string'&&p.reasoning_effort){
      working.reasoning_effort=p.reasoning_effort;
    }
    const beforeSig=JSON.stringify(working);
    let promptHooked=false;
    if(settingsListeners&&settingsListeners.length>0){
      const settingsObj=Object.assign({},__kdSillyTavernCtx.chatCompletionSettings||{},working);
      await __kdFireEventSerial(tavern_events.CHAT_COMPLETION_SETTINGS_READY,[settingsObj]);
      if(typeof settingsObj.temperature==='number')working.temperature=settingsObj.temperature;
      if(typeof settingsObj.top_p==='number')working.top_p=settingsObj.top_p;
      if(typeof settingsObj.max_tokens==='number')working.max_tokens=settingsObj.max_tokens;
      if(typeof settingsObj.reasoning_effort==='string')working.reasoning_effort=settingsObj.reasoning_effort;
      promptHooked=true;
    }
    if(promptListeners&&promptListeners.length>0){
      const promptEvt={chat:working.messages,dryRun:false};
      await __kdFireEventSerial(tavern_events.CHAT_COMPLETION_PROMPT_READY,[promptEvt]);
      if(Array.isArray(promptEvt.chat)&&promptEvt.chat.length>0){
        working.messages=promptEvt.chat;
      }
      promptHooked=true;
    }
    let fetchHooked=false;
    if(hasFetchHook){
      const captured=await new Promise(function(resolve){
        let settled=false;
        const finish=function(val){
          if(settled)return;
          settled=true;
          if(__kdOutboundCapture&&__kdOutboundCapture.id===hookId)__kdOutboundCapture=null;
          clearTimeout(timer);
          resolve(val);
        };
        const timer=setTimeout(function(){finish(null);},1800);
        __kdOutboundCapture={id:hookId,done:false,resolve:finish};
        try{
          Promise.resolve(globalThis.fetch('/api/backends/chat-completions/generate',{
            method:'POST',
            headers:{'Content-Type':'application/json','X-CSRF-Token':'mori-sandbox-csrf'},
            body:JSON.stringify(working),
          })).catch(function(e){
            warn('虚拟 fetch 发包钩子执行异常: '+(e&&e.message?e.message:e));
            finish(null);
          });
        }catch(e){
          warn('虚拟 fetch 发包钩子同步异常: '+(e&&e.message?e.message:e));
          finish(null);
        }
      });
      if(captured&&typeof captured==='object'&&Array.isArray(captured.messages)&&captured.messages.length>0){
        working=captured;
        fetchHooked=true;
      }
    }
    const afterSig=JSON.stringify(working);
    const modified=promptHooked||fetchHooked||(afterSig!==beforeSig);
    send('outbound-hook-result',{
      hookId:hookId,
      ok:true,
      modified:modified,
      promptHooked:promptHooked,
      fetchHooked:fetchHooked,
      payload:working,
    });
  }catch(e){
    send('outbound-hook-result',{
      hookId:hookId,
      ok:false,
      modified:false,
      promptHooked:false,
      fetchHooked:false,
      error:e&&e.message?String(e.message):String(e),
    });
  }
};
`;
