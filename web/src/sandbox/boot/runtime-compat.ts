// runtime-compat.ts — 变量路径工具、lodash/zod 兼容层、宿主几何与存储兼容 API（从 boot-script.ts 拆出）
import { LODASH_ZOD_SHIM_JS } from '../lodash-zod-shim';

export function getRuntimeCompatScript(initialGeo: string): string {
  return `// ---- 变量路径工具(防原型污染,与宿主 mvu/variables 一致) ----
const FORBIDDEN=new Set(['__proto__','constructor','prototype']);
const pathGet=(obj,path)=>{if(path==='')return obj;const segs=path.split('.');if(segs.some(s=>FORBIDDEN.has(s)))return undefined;let cur=obj;for(const seg of segs){if(cur===null||cur===undefined)return undefined;if(typeof cur!=='object')return undefined;cur=cur[seg];}return cur;};
const pathSet=(obj,path,value)=>{if(path===''){if(typeof value==='object'&&value!==null)Object.assign(obj,value);return;}const segs=path.split('.');if(segs.some(s=>FORBIDDEN.has(s)))return;let cur=obj;for(let i=0;i<segs.length-1;i++){const seg=segs[i];const next=cur[seg];const isIndex=/^\\d+$/.test(segs[i+1]);if(typeof next!=='object'||next===null){const created=isIndex?[]:{};cur[seg]=created;cur=created;}else{cur=next;}}cur[segs[segs.length-1]]=value;};
// 镜像:_.get 的解包段(Array.isArray(v)&&v.length===2&&typeof v[1]==='string' → v[0])与
// mvu/unwrap.ts 的 unwrapStatLeaf 语义同步,绝不截断真实数组,改动必须双侧同改。
${LODASH_ZOD_SHIM_JS}

// ---- 兼容 API ----
const __kdGlobalWaiters=new Map();
const __kdGlobalReady=new Set();
const __kdResolveGlobal=function(name,val){
  __kdGlobalReady.add(name);
  const ls=__kdGlobalWaiters.get(name);
  if(!ls)return;
  __kdGlobalWaiters.delete(name);
  for(let i=0;i<ls.length;i++){try{ls[i](val);}catch(_e){}}
};
const initializeGlobal=function(name,value){
  const k=String(name||'');if(!k)return;
  try{globalThis[k]=value;if(typeof window!=='undefined')window[k]=value;}catch(_e){}
  __kdResolveGlobal(k,value);
  try{send('global-init',{name:k,value:JSON.parse(JSON.stringify(value))});}catch(_e){try{send('global-init',{name:k,value:null});}catch(_e2){}}
  if(typeof eventEmit==='function')eventEmit('global_'+k+'_initialized',value);
};
const waitGlobalInitialized=function(name){
  const k=String(name||'');
  if(!k)return Promise.resolve(undefined);
  if(k==='Mvu'&&globalThis.Mvu)return Promise.resolve(globalThis.Mvu);
  if(__kdGlobalReady.has(k)||(Object.prototype.hasOwnProperty.call(globalThis,k)&&globalThis[k]!==undefined)){
    return Promise.resolve(globalThis[k]);
  }
  return new Promise(function(resolve){
    let ls=__kdGlobalWaiters.get(k);
    if(!ls){ls=[];__kdGlobalWaiters.set(k,ls);}
    ls.push(resolve);
  });
};
globalThis.__kdOnHostGlobalInit=function(name,value){
  const k=String(name||'');if(!k)return;
  if(!Object.prototype.hasOwnProperty.call(globalThis,k)||globalThis[k]===undefined){
    try{globalThis[k]=value;if(typeof window!=='undefined')window[k]=value;}catch(_e){}
  }
  const v=globalThis[k]!==undefined?globalThis[k]:value;
  __kdResolveGlobal(k,v);
  if(typeof __kdFireEvent==='function')__kdFireEvent('global_'+k+'_initialized',[v]);
};
const errorCatched=function(fn){
  if(typeof fn!=='function')return fn;
  const onErr=function(e){
    const msg=e&&e.stack?e.stack:(e&&e.message?e.message:String(e));
    try{if(typeof toastr==='object'&&toastr&&typeof toastr.error==='function')toastr.error(msg);}catch(_e){}
    warn('脚本回调出错: '+msg);
  };
  return function(...args){
    try{
      const r=fn.apply(this,args);
      if(r&&typeof r.then==='function'){return r.then(undefined,function(e){onErr(e);throw e;});}
      return r;
    }catch(e){onErr(e);throw e;}
  };
};
// ---- window.parent 门面:沙箱是不透明来源,跨源读父窗口属性(作者脚本常以
// window.parent 当酒馆主窗口:ST_WIN=window.parent 后 ST_WIN.Mvu / ST_WIN.waitGlobalInitialized)
// 会抛 SecurityError,环境检测类逻辑整段 reject 卡死。门面:postMessage 转发真父窗口,
// 其余属性读一律落到沙箱自身 globalThis(Mvu/waitGlobalInitialized/toastr 已挂载,
// 读不到返回 undefined——作者脚本的「检测」语义即判 undefined,正常降级为「未检测到」)。
// ---- 不可见沙箱 rAF 兜底(display:none iframe 的原生 rAF 永不回调，映射至 16ms setTimeout) ----
try{
  const __kdRaf=function(cb){return setTimeout(function(){if(typeof cb==='function')cb(Date.now());},16);};
  const __kdCaf=function(id){clearTimeout(id);};
  globalThis.requestAnimationFrame=__kdRaf;
  globalThis.cancelAnimationFrame=__kdCaf;
  if(window){window.requestAnimationFrame=__kdRaf;window.cancelAnimationFrame=__kdCaf;}
}catch(_e){}
// ---- MutationObserver 微任务风暴熔断器(防脚本自激观测锁死主线程) ----
(function __kdInstallMutationGuard(){
  const NativeMO=typeof MutationObserver==='function'?MutationObserver:null;
  if(!NativeMO||NativeMO.__kdGuarded)return;
  const nativeSetTimeout=setTimeout;
  const MAX_BURST_PER_TURN=32;
  const MAX_STORM_TRIPS=3;
  function GuardedMutationObserver(cb){
    if(typeof cb!=='function')return new NativeMO(cb);
    let burstCount=0,resetScheduled=false,trippedThisTurn=false,tripCount=0,disconnected=false;
    return new NativeMO(function(records,observer){
      if(disconnected)return;
      if(!resetScheduled){
        resetScheduled=true;
        nativeSetTimeout(function(){resetScheduled=false;burstCount=0;trippedThisTurn=false;},0);
      }
      burstCount+=1;
      if(burstCount>MAX_BURST_PER_TURN){
        try{observer.takeRecords();}catch(_e){}
        if(!trippedThisTurn){
          trippedThisTurn=true;
          tripCount+=1;
          if(tripCount===1)warn('检测到角色卡 MutationObserver 自激微任务风暴，已自动拦截防卡死');
          if(tripCount>=MAX_STORM_TRIPS){disconnected=true;try{observer.disconnect();}catch(_e){}}
        }
        return;
      }
      return cb.call(this,records,observer);
    });
  }
  GuardedMutationObserver.prototype=NativeMO.prototype;
  GuardedMutationObserver.__kdGuarded=true;
  try{Object.setPrototypeOf(GuardedMutationObserver,NativeMO);}catch(_e){}
  try{globalThis.MutationObserver=GuardedMutationObserver;}catch(_e){}
  try{if(window)window.MutationObserver=GuardedMutationObserver;}catch(_e){}
})();
// ---- 独立虚拟宿主文档镜像(隔离 window.parent.document 与沙箱自身 document，
//      同时把宿主级 <style> 注入、#chat data-* 主题属性与简单选择器文本更新安全桥接到宿主 DOM RPC) ----
let __kdVirtualHostDoc=null;
try{
  if(typeof document!=='undefined'&&document.implementation&&typeof document.implementation.createHTMLDocument==='function'){
    const hd=document.implementation.createHTMLDocument('kedai-host-mirror');
    const __kdVirtualStyles=new Map();
    const __kdSyncHostStyle=function(el,css){
      try{
        if(el&&el.id&&css)__kdVirtualStyles.set(String(el.id),el);
        if(typeof enqueue==='function'){
          enqueue({ref:{kind:'selector',value:'head'},method:'upsertStyle',args:[String((el&&el.id)||''),String(css||'')]});
        }
      }catch(_e){}
    };
    const __kdPatchStyleEl=function(el){
      if(!el||el.__kdStyleBridged)return;
      el.__kdStyleBridged=true;
      let cssVal='';
      try{cssVal=String(el.textContent||'');}catch(_e){cssVal='';}
      try{
        Object.defineProperty(el,'textContent',{configurable:true,enumerable:true,get:function(){return cssVal;},set:function(v){cssVal=v==null?'':String(v);__kdSyncHostStyle(el,cssVal);}});
        Object.defineProperty(el,'innerHTML',{configurable:true,enumerable:true,get:function(){return cssVal;},set:function(v){cssVal=v==null?'':String(v);__kdSyncHostStyle(el,cssVal);}});
      }catch(_e){}
      const origRemove=typeof el.remove==='function'?el.remove.bind(el):null;
      try{el.remove=function(){cssVal='';if(el.id&&__kdVirtualStyles.get(String(el.id))===el)__kdVirtualStyles.delete(String(el.id));__kdSyncHostStyle(el,'');if(origRemove)return origRemove();};}catch(_e){}
      if(el.id)__kdVirtualStyles.set(String(el.id),el);
      if(cssVal)__kdSyncHostStyle(el,cssVal);
    };
    if(hd&&typeof hd.getElementById==='function'){
      const origGetById=hd.getElementById.bind(hd);
      hd.getElementById=function(id){
        const k=String(id||'');
        if(k&&__kdVirtualStyles.has(k))return __kdVirtualStyles.get(k);
        return origGetById(id);
      };
    }
    if(hd&&hd.head&&typeof hd.head.appendChild==='function'){
      const origHeadAppend=hd.head.appendChild.bind(hd.head);
      hd.head.appendChild=function(node){
        if(node&&String(node.tagName||'').toUpperCase()==='STYLE'){
          __kdPatchStyleEl(node);
          return node;
        }
        return origHeadAppend(node);
      };
    }
    if(hd&&hd.body&&!hd.getElementById('chat')){
      const chatEl=hd.createElement('div');
      chatEl.id='chat';
      const origChatSetAttr=chatEl.setAttribute.bind(chatEl);
      const origChatRemAttr=chatEl.removeAttribute.bind(chatEl);
      const origChatQsa=chatEl.querySelectorAll.bind(chatEl);
      chatEl.setAttribute=function(name,val){
        origChatSetAttr(name,val);
        const k=String(name||'').trim();
        if(/^data-[a-z0-9_-]+$/i.test(k)&&!/^data-kd-/i.test(k)&&typeof enqueue==='function'){
          enqueue({ref:{kind:'selector',value:'#chat'},method:'attr',args:[k,String(val??'')]});
        }
      };
      chatEl.removeAttribute=function(name){
        origChatRemAttr(name);
        const k=String(name||'').trim();
        if(/^data-[a-z0-9_-]+$/i.test(k)&&!/^data-kd-/i.test(k)&&typeof enqueue==='function'){
          enqueue({ref:{kind:'selector',value:'#chat'},method:'removeAttr',args:[k]});
        }
      };
      chatEl.querySelectorAll=function(sel){
        const res=origChatQsa(sel);
        if(res&&res.length>0)return res;
        const s=typeof sel==='string'?sel.trim():'';
        if(/^\\.[a-zA-Z_][\\w-]*(?:\\s*,\\s*\\.[a-zA-Z_][\\w-]*)*$/.test(s)&&typeof enqueue==='function'){
          const scoped=s.split(',').map(function(p){return '#chat '+p.trim();}).join(', ');
          return [{get textContent(){return '';},set textContent(v){enqueue({ref:{kind:'selector',value:scoped},method:'text',args:[String(v??'')]});}}];
        }
        return res;
      };
      hd.body.appendChild(chatEl);
    }
    __kdVirtualHostDoc=hd;
  }
}catch(_e){__kdVirtualHostDoc=null;}
const __kdRealParent=parent;
const __kdParentFacade=new Proxy({},{
  get:function(_t,k){
    if(k==='document'&&__kdVirtualHostDoc)return __kdVirtualHostDoc;
    if(k==='postMessage')return function(){return __kdRealParent.postMessage.apply(__kdRealParent,arguments);};
    // 父视口尺寸:作者定位代码(parentWin.innerHeight)要的是宿主窗口,不是容器高度
    if(k==='innerHeight')return __kdGeo.hostH;
    if(k==='innerWidth')return __kdGeo.hostW;
    return globalThis[k];
  },
});
try{
  Object.defineProperty(window,'parent',{configurable:true,enumerable:true,get:function(){return __kdParentFacade;}});
}catch(e){warn('parent 门面安装失败(不影响主流程): '+(e&&e.message?e.message:e));}
// ---- 宿主几何镜像:作者定位代码(wuwa positionOverlay 等)在酒馆里读 iframe 视口高、
//      window.frameElement 位置、document.body 矩形来算可见区中点;本沙箱是 display:none 的
//      隐藏框架,这些值全为 0,悬浮层会漂到视口外。这里把它们统一映射到宿主容器几何,
//      由宿主在 boot 与滚动/resize 时推送(type:'geometry')。
const __kdGeo={top:0,left:0,width:1280,height:720,scrollHeight:720,scrollWidth:1280,hostH:720,hostW:1280};
const __kdSetGeo=function(g){if(!g||typeof g!=='object')return;for(const k in __kdGeo){const v=Number(g[k]);if(Number.isFinite(v))__kdGeo[k]=v;}};
__kdSetGeo(JSON.parse(${JSON.stringify(initialGeo)})||undefined);
try{Object.defineProperty(window,'innerHeight',{configurable:true,get:function(){return __kdGeo.height;}});}catch(_e){}
try{Object.defineProperty(window,'innerWidth',{configurable:true,get:function(){return __kdGeo.width;}});}catch(_e){}
// frameElement:返回宿主容器在宿主视口中的实时矩形(作者靠它感知聊天滚动)
try{Object.defineProperty(window,'frameElement',{configurable:true,get:function(){return {getBoundingClientRect:function(){return {top:__kdGeo.top,left:__kdGeo.left,right:__kdGeo.left+__kdGeo.width,bottom:__kdGeo.top+__kdGeo.height,width:__kdGeo.width,height:__kdGeo.height,x:__kdGeo.left,y:__kdGeo.top};}};}});}catch(_e){}
// document.body/documentElement 矩形 = 容器内容盒(容器自身不滚动,故顶/左恒为 0)
const __kdBodyRect=function(){return {top:0,left:0,right:__kdGeo.width,bottom:__kdGeo.height,width:__kdGeo.width,height:__kdGeo.height,x:0,y:0};};
try{document.body.getBoundingClientRect=__kdBodyRect;Object.defineProperty(document.body,'scrollHeight',{configurable:true,get:function(){return __kdGeo.scrollHeight;}});Object.defineProperty(document.body,'scrollWidth',{configurable:true,get:function(){return __kdGeo.scrollWidth;}});}catch(_e){}
try{if(document.documentElement){document.documentElement.getBoundingClientRect=__kdBodyRect;Object.defineProperty(document.documentElement,'scrollHeight',{configurable:true,get:function(){return __kdGeo.scrollHeight;}});Object.defineProperty(document.documentElement,'scrollWidth',{configurable:true,get:function(){return __kdGeo.scrollWidth;}});}}catch(_e){}
// ---- localStorage 持久化桥(对齐酒馆:源级存储,重载/重渲染后仍在;如 wuwa 协议只需同意一次)。
// sessionStorage 保持会话级内存存储。两个实例必须独立(此前共用一个对象,协议状态互相污染)。
const __kdMakeStorage=function(saved,persist){
  const store=Object.assign({},saved||{});
  const sync=function(op,k,v){if(persist){try{send('local-storage',{op:op,key:k,value:v});}catch(_e){}}};
  const api={getItem: function(k){return Object.prototype.hasOwnProperty.call(store,k)?store[k]:null;},setItem: function(k,v){store[k]=String(v);sync('set',k,store[k]);},removeItem: function(k){delete store[k];sync('remove',k);},clear: function(){for(const k in store)delete store[k];sync('clear');},key: function(i){return Object.keys(store)[i]||null;},get length(){return Object.keys(store).length;}};
  Object.defineProperty(api,'__kdApplyExternal',{enumerable:false,value:function(op,k,v){if(op==='set'&&typeof k==='string')store[k]=String(v??'');else if(op==='remove'&&typeof k==='string')delete store[k];else if(op==='clear'){for(const kk in store)delete store[kk];}}});
  return api;
};
const __kdMemoryStorage=__kdMakeStorage(__kdSavedLocal,true);
const __kdSessionStorage=__kdMakeStorage(null,false);
// 不透明沙箱下直接访问 window.localStorage / globalThis.localStorage 会抛 SecurityError；
// 将其重定向到受控内存持久桥（不触碰真实同源存储），消除第三方预设脚本启动期未捕获异常。
try{Object.defineProperty(globalThis,'localStorage',{configurable:true,get:function(){return __kdMemoryStorage;}});}catch(_e){}
try{Object.defineProperty(globalThis,'sessionStorage',{configurable:true,get:function(){return __kdSessionStorage;}});}catch(_e){}
// ---- toastr stub:作者脚本经 window.parent.toastr 桥接失败(宿主无 toastr)时仍可调用 ----
const toastr=Object.freeze({info:function(m){console.info('[kedai-toastr]',m);},success:function(m){console.info('[kedai-toastr]',m);},warning:function(m){console.warn('[kedai-toastr]',m);},error:function(m){console.warn('[kedai-toastr]',m);},remove:function(){},clear:function(){},options:{}});
// ---- 离线 ESM 模块垫片注册表（支撑 tavern_helper_template 的 async-wait-until / pinia / vue / lodash / zod 零外网运行） ----
const __kdPiniaStores=new Map();
const __kdPiniaShim=Object.freeze({
  createPinia:function(){return {install:function(){},_s:__kdPiniaStores};},
  setActivePinia:function(p){return p;},
  defineStore:function(id,setup){
    const sid=typeof id==='string'?id:(id&&id.id)||'store';
    const fn=typeof setup==='function'?setup:(id&&typeof id==='object'?function(){return Object.assign({},typeof id.state==='function'?id.state():{},id.actions||{});}:function(){return {};});
    return function useStore(){
      if(__kdPiniaStores.has(sid))return __kdPiniaStores.get(sid);
      const raw=fn()||{};
      const V=globalThis.Vue;
      const store=(V&&typeof V.reactive==='function')?V.reactive(raw):raw;
      __kdPiniaStores.set(sid,store);
      return store;
    };
  },
  storeToRefs:function(store){
    const V=globalThis.Vue;
    if(V&&typeof V.toRefs==='function'&&store&&typeof store==='object')return V.toRefs(store);
    return store||{};
  },
});
const __kdWaitUntilShim=Object.freeze({
  waitUntil:function(pred,opts){
    const timeout=(typeof opts==='number'?opts:(opts&&typeof opts.timeout==='number'?opts.timeout:5000));
    const interval=(opts&&typeof opts.intervalBetweenAttempts==='number'?opts.intervalBetweenAttempts:50);
    const start=Date.now();
    return new Promise(function(resolve){
      const tick=function(){
        try{
          const r=typeof pred==='function'?pred():true;
          if(r){resolve(r);return;}
        }catch(_e){}
        if(Date.now()-start>=timeout){resolve(false);return;}
        setTimeout(tick,interval);
      };
      tick();
    });
  },
  WAIT_FOREVER:Infinity,
});
const __kdYamlShim=Object.freeze({
  load:function(text){
    const s=String(text==null?'':text).trim();
    if(!s)return null;
    try{return JSON.parse(s);}catch(_e){}
    const out={};const lines=s.split(/\\r?\\n/);
    for(let i=0;i<lines.length;i++){
      const m=/^([^:#]+):\\s*(.*)$/.exec(lines[i].trim());
      if(m){let v=m[2].trim();if(v==='true')v=true;else if(v==='false')v=false;else if(v==='null')v=null;else if(/^-?\\d+(?:\\.\\d+)?$/.test(v))v=Number(v);else if((v.startsWith('"')&&v.endsWith('"'))||(v.startsWith("'")&&v.endsWith("'")))v=v.slice(1,-1);out[m[1].trim()]=v;}
    }
    return out;
  },
  parse:function(text){return __kdYamlShim.load(text);},
  dump:function(obj){try{return JSON.stringify(obj,null,2);}catch(_e){return String(obj??'');}},
  stringify:function(obj){return __kdYamlShim.dump(obj);},
});
const __kdImportShim=function(spec){
  const s=String(spec||'').toLowerCase();
  if(s.includes('async-wait-until'))return __kdWaitUntilShim;
  if(s.includes('pinia'))return __kdPiniaShim;
  if(s==='vue'||s.includes('/vue@')||s.includes('/vue/'))return Object.assign({default:globalThis.Vue},globalThis.Vue||{});
  if(s.includes('lodash'))return Object.assign(function(v){return _(v);},_,{default:_});
  if(s.includes('mvu')||s.includes('magvar'))return Object.assign({default:globalThis.Mvu,registerMvuSchema:globalThis.registerMvuSchema,z:z},globalThis.Mvu||{});
  if(s.includes('zod'))return Object.assign({default:z,z:z,registerMvuSchema:globalThis.registerMvuSchema},z);
  if(s.includes('yaml'))return Object.assign({default:__kdYamlShim},__kdYamlShim);
  if(s.includes('jquery'))return {default:globalThis.$};
  return new Proxy({default:{}},{get:function(t,k){if(k in t)return t[k];if(k in globalThis)return globalThis[k];return function(){return undefined;};}});
};
globalThis.__kdImportShim=__kdImportShim;
// 确保 Vue 3 状态栏执行 .mount('#app') 时沙箱内有挂载锚点（不覆盖已有 #app）
try{if(typeof document!=='undefined'&&document.body&&!document.getElementById('app')){const __d=document.createElement('div');__d.id='app';document.body.appendChild(__d);}}catch(_e){}
`;
}
