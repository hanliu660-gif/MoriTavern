// message-bus.ts — 沙箱基础通信与事件派发（从 boot-script.ts 拆出）

export const MESSAGE_BUS_SCRIPT = `let seq=0;
const pending=new Map();
const __kdSendTarget=parent;
const send=(type, extra={})=>__kdSendTarget.postMessage({channel:CHANNEL,nonce:NONCE,type,...extra}, '*');
const rpc=(op,...args)=>new Promise((resolve,reject)=>{const id=++seq;pending.set(id,{resolve,reject});send('rpc',{id,op,args});});
const sendBatch=(ops)=>new Promise((resolve,reject)=>{const id=++seq;pending.set(id,{resolve,reject});send('batch',{id,ops});});
addEventListener('message',(event)=>{
  const m=event.data;
  if(!m||m.channel!==CHANNEL||m.nonce!==NONCE)return;
  if(m.type==='rpc-result'){
    __kdMergeMirror(m.mirror);
    const p=pending.get(m.id);if(!p)return;pending.delete(m.id);
    m.ok?p.resolve(m.value):p.reject(new Error(String(m.error||'RPC 失败')));
  } else if(m.type==='geometry'){
    __kdSetGeo(m.geo);
  } else if(m.type==='jq-event'){
    __kdMergeMirror(m.mirror);
    __kdMergeEventTarget(m.target);
    const fn=jqHandlers.get(m.jqId);
    if(fn){
      const __tt=__kdWrapTarget(m.target);
      const __ev=Object.assign({target:__tt,currentTarget:__tt},m.event||{});
      try{
        Promise.resolve(fn.call(__tt,__ev)).then(flush).catch(function(e){
          send('warn',{message:'事件回调出错: '+(e&&e.message?e.message:e)});
        });
      }catch(e){
        send('warn',{message:'事件回调出错: '+(e&&e.message?e.message:e)});
      }
    }
  } else if(m.type==='script-button-click'){
    try{
      const bname=String(m.name||'');
      const bsid=typeof m.scriptId==='string'?m.scriptId:'';
      const evName=bsid&&bsid!=='kedai-script'?('script_button_'+bsid+'_'+bname):globalThis.getButtonEvent(bname);
      Promise.resolve(__kdFireEvent(evName,[{name:bname}])).catch(function(){});
      if(evName!=='script_button_'+bname)Promise.resolve(__kdFireEvent('script_button_'+bname,[{name:bname}])).catch(function(){});
    }catch(e){
      send('warn',{message:'脚本按钮广播失败: '+(e&&e.message?e.message:e)});
    }
  } else if(m.type==='cross-event'){
    try{if(typeof globalThis.__kdOnHostCrossEvent==='function')globalThis.__kdOnHostCrossEvent(m.name,m.args);}catch(_e){}
  } else if(m.type==='sync-delta'){
    try{if(typeof globalThis.__kdOnHostSyncDelta==='function')globalThis.__kdOnHostSyncDelta(m.delta);}catch(_e){}
  } else if(m.type==='global-init'){
    try{if(typeof globalThis.__kdOnHostGlobalInit==='function')globalThis.__kdOnHostGlobalInit(m.name,m.value);}catch(_e){}
  } else if(m.type==='tavern-slash-result'){
    try{if(typeof globalThis.__kdOnSlashResult==='function')globalThis.__kdOnSlashResult(m);}catch(_e){}
  } else if(m.type==='inline-event'){
    __kdMergeMirror(m.mirror);
    __kdMergeEventTarget(m.target);
    try{
      const wrapped=__kdWrapTarget(m.target);
      const ev=Object.assign({preventDefault:function(){},stopPropagation:function(){},target:wrapped},m.event||{});
      const bridge=globalThis.__kdEvalInline;
      let run;
      if(typeof bridge==='function'){
        run=()=>bridge.call(wrapped,String(m.code||''),ev);
      }else{
        const handler=new Function('event',String(m.code||''));
        run=()=>handler.call(wrapped,ev);
      }
      Promise.resolve().then(run).then(flush).catch(e=>send('warn',{message:'内联事件回调出错: '+(e&&e.message?e.message:e)}));
    }catch(e){send('warn',{message:'内联事件代码解析失败: '+(e&&e.message?e.message:e)});}
  } else if(m.type==='mvu-event'){
    try{
      const prevSnap=m.before&&typeof m.before==='object'
        ? {stat_data:__kdUnwrap(structuredClone(m.before.stat_data||{})),display_data:structuredClone(m.before.display_data||{}),delta_data:structuredClone(m.before.delta_data||{}),schema:structuredClone(m.before.schema||{type:'object',properties:{}}),initialized_lorebooks:structuredClone(m.before.initialized_lorebooks||{})}
        : Mvu.getMvuData();
      if(m.variables&&typeof m.variables==='object'){
        variables.stat_data=m.variables.stat_data&&typeof m.variables.stat_data==='object'?m.variables.stat_data:{};
        variables.display_data=m.variables.display_data&&typeof m.variables.display_data==='object'?m.variables.display_data:variables.stat_data;
        variables.delta_data=m.variables.delta_data&&typeof m.variables.delta_data==='object'?m.variables.delta_data:{};
        if(m.variables.schema&&typeof m.variables.schema==='object')variables.schema=m.variables.schema;
        if(m.variables.initialized_lorebooks&&typeof m.variables.initialized_lorebooks==='object')variables.initialized_lorebooks=m.variables.initialized_lorebooks;
        __kdVarsBare=false;
        if(__kdMvuSchemas.length>0){
          variables.stat_data=__kdApplyMvuSchemas(__kdUnwrap(structuredClone(variables.stat_data)),prevSnap.stat_data,variables.schema);
          __kdVarsBare=true;
        }
      }
      const afterSnap=Mvu.getMvuData();
      __kdFireEvent(m.event,[afterSnap,prevSnap]);
    }catch(_e){}
  } else if(m.type==='card-event'){
    try{
      const evArgs=Array.isArray(m.args)?m.args:(m.payload!==undefined?[m.payload]:[]);
      __kdFireEvent(m.name,evArgs);
    }catch(_e){}
  } else if(m.type==='shared-update'){
    try{__kdSharedApply(m.globals);}catch(_e){}
  } else if(m.type==='local-storage-sync'){
    try{if(typeof __kdMemoryStorage==='object'&&__kdMemoryStorage&&typeof __kdMemoryStorage.__kdApplyExternal==='function')__kdMemoryStorage.__kdApplyExternal(m.op,m.key,m.value);}catch(_e){}
  } else if(m.type==='run-outbound-hooks'){
    try{
      if(typeof globalThis.__kdRunOutboundHooks==='function'){
        void globalThis.__kdRunOutboundHooks(m.hookId,m.payload);
      }else{
        send('outbound-hook-result',{hookId:m.hookId,ok:true,modified:false,promptHooked:false,fetchHooked:false});
      }
    }catch(e){
      send('outbound-hook-result',{hookId:m.hookId,ok:false,modified:false,promptHooked:false,fetchHooked:false,error:e&&e.message?String(e.message):String(e)});
    }
  }
});
const warn=(m)=>send('warn',{message:String(m)});
const __kdWrapTarget=(t)=>{
  const base=t&&typeof t==='object'?t:{};
  const st=base.state&&typeof base.state==='object'?base.state:{};
  const classes=Array.isArray(st.classes)?st.classes:[];
  const data=base.data&&typeof base.data==='object'?base.data:{};
  return Object.assign({},base,{
    value:typeof st.val==='string'?st.val:'',
    checked:!!st.checked,
    disabled:!!st.disabled,
    dataset:data,
    classList:{contains:function(c){return classes.indexOf(String(c))>=0;}},
    textContent:typeof st.text==='string'?st.text:'',
    scrollTop:typeof st.scrollTop==='number'?st.scrollTop:0,
    scrollLeft:typeof st.scrollLeft==='number'?st.scrollLeft:0,
    scrollHeight:typeof st.scrollHeight==='number'?st.scrollHeight:0,
    scrollWidth:typeof st.scrollWidth==='number'?st.scrollWidth:0,
    clientHeight:typeof st.clientHeight==='number'?st.clientHeight:0,
    clientWidth:typeof st.clientWidth==='number'?st.clientWidth:0,
    offsetHeight:typeof st.offsetHeight==='number'?st.offsetHeight:0,
    offsetWidth:typeof st.offsetWidth==='number'?st.offsetWidth:0,
    getAttribute:function(k){const n=String(k);
      if(n==='id')return typeof st.id==='string'?st.id:null;
      if(n==='name')return typeof st.name==='string'?st.name:null;
      if(n==='value')return typeof st.val==='string'?st.val:null;
      if(n.indexOf('data-')===0){const key=n.slice(5).replace(/-([a-z])/g,function(_,c){return c.toUpperCase();});return key in data?String(data[key]):null;}
      return null;},
    tagName:typeof st.tag==='string'?st.tag.toUpperCase():'',
    matches:function(sel){
      const list=String(sel||'').split(',').map(function(x){return x.trim();}).filter(Boolean);
      const tag=typeof st.tag==='string'?st.tag.toLowerCase():'';
      const id=typeof st.id==='string'?st.id:'';
      for(const one of list){
        if(one.charAt(0)==='.'){if(classes.indexOf(one.slice(1))>=0)return true;continue;}
        if(one.charAt(0)==='#'){if(id===one.slice(1))return true;continue;}
        if(tag&&one.toLowerCase()===tag)return true;
      }
      return false;
    },
    closest:function(sel){return this.matches(sel)?this:null;},
  });
};`;
