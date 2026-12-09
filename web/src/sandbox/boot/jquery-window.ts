// jquery-window.ts — 宿主 window 门面与原生 DOM 创建桥（从 boot-script.ts 拆出）

export const JQUERY_WINDOW_SCRIPT = `// ---- 宿主 window 门面:作者脚本把 mousemove/mouseup 挂在 window 上收尾拖拽
// (露出日记-0615 悬浮球原文 J=()=>a.ownerDocument?.defaultView??window;
//  n=J(); n.addEventListener('mousemove',me); n.addEventListener('mouseup',he)),
// 沙箱自己的 window 永远收不到宿主事件 ⇒ 这类面板「按下有反应、抬起没反应」。
// 门面把 window 级监听转成宿主 window 绑定(ref kind:'window'),事件经 jq-event 回到沙箱。
const __kdHostWinEvents={mousedown:1,mouseup:1,mousemove:1,click:1,dblclick:1,contextmenu:1,pointerdown:1,pointerup:1,pointermove:1,pointercancel:1,touchstart:1,touchend:1,touchmove:1,keydown:1,keyup:1,keypress:1,resize:1,scroll:1,blur:1,focus:1,dragover:1,drop:1,wheel:1,paste:1};
const __kdBindHostWindow=function(name,fn){
  const evt=String(name||'').trim();
  if(!evt||typeof fn!=='function'||!__kdHostWinEvents[evt])return false;
  const id=++jqIdSeq;
  jqHandlers.set(id,fn);
  enqueue({ref:{kind:'window'},method:'on',args:[evt,id,null]});
  return true;
};
const __kdHostDocumentFacade={
  defaultView:null,
  addEventListener:function(name,fn){
    if(typeof fn!=='function')return;
    const id=++jqIdSeq;
    jqHandlers.set(id,fn);
    enqueue({ref:{kind:'document'},method:'on',args:[String(name||''),id,null]});
  },
  removeEventListener:function(name){enqueue({ref:{kind:'document'},method:'off',args:[String(name||'')]});},
  createElement:function(tag){try{return document.createElement(tag);}catch(_e){return null;}},
  get body(){return null;},
  get documentElement(){return null;},
};
const __kdHostWindowFacade={
  addEventListener:function(name,fn){__kdBindHostWindow(name,fn);},
  removeEventListener:function(name){if(__kdHostWinEvents[String(name||'')])enqueue({ref:{kind:'window'},method:'off',args:[String(name)]});},
  dispatchEvent:function(){return true;},
  getComputedStyle:function(el){return (el&&el.style)||{};},
  scrollTo:function(){},
  setTimeout:function(fn,ms){return setTimeout(fn,ms);},
  setInterval:function(fn,ms){return setInterval(fn,ms);},
  clearTimeout:function(id){return clearTimeout(id);},
  clearInterval:function(id){return clearInterval(id);},
};
__kdHostDocumentFacade.defaultView=__kdHostWindowFacade;
__kdHostWindowFacade.document=__kdHostDocumentFacade;
// 作者脚本也可能直接 window.addEventListener(绕过 ownerDocument 链路):同样补绑宿主。
// 沙箱自己的 window 收不到宿主事件,补绑不会造成双触发。
if(window&&typeof window.addEventListener==='function'&&typeof window.removeEventListener==='function'){
try{
  const __kdWinAdd=window.addEventListener.bind(window);
  const __kdWinRemove=window.removeEventListener.bind(window);
  Object.defineProperty(window,'addEventListener',{configurable:true,writable:true,value:function(name,fn,opt){
    const r=__kdWinAdd(name,fn,opt);__kdBindHostWindow(name,fn);return r;
  }});
  Object.defineProperty(window,'removeEventListener',{configurable:true,writable:true,value:function(name,fn,opt){
    const r=__kdWinRemove(name,fn,opt);
    if(__kdHostWinEvents[String(name||'')])enqueue({ref:{kind:'window'},method:'off',args:[String(name)]});
    return r;
  }});
}catch(_e){warn('window 事件门面安装失败(窗口级拖拽收尾可能失效): '+(_e&&_e.message?_e.message:_e));}
}
let __kdElSeq=0;
const __kdNativeHooks=typeof WeakMap==='function'?new WeakMap():null;
const __kdHookOf=function(el){
  if(!el||typeof el!=='object'||!__kdNativeHooks)return null;
  return __kdNativeHooks.get(el)||null;
};
// 钩子上的样式累积:未挂载时只记(outerHTML 序列化会带上),挂载后按 kdId 补发
const __kdSyncHookStyle=function(h){
  if(!h)return;
  if(h.spec&&h.spec.css)for(const k in h.style)h.spec.css[k]=String(h.style[k]);
  if(h.mounted&&h.spec&&h.spec.kdId){
    for(const k in h.style)enqueue({ref:{kind:'kdel',id:h.spec.kdId},method:'css',args:[k,String(h.style[k])]});
  }
};
// 几何真值:kdel 元素在宿主里的 rect(每批 mirror.rects 回传)。沙箱里的节点是宿主 DOM
// 的克隆、永不挂载,原生 getBoundingClientRect 恒为 0,0 ⇒ 悬浮球拖拽用
// a.getBoundingClientRect() 求抓取偏移会退化成「按下点绝对坐标」,按下瞬间球左上角
// 被贴到光标上(实测 cursor 走 +120/+80,球只走 dx=72)。
const __kdRects={};
const __kdRectOf=function(kd){
  const r=kd?__kdRects[kd]:null;
  const left=Number(r&&r.left)||0, top=Number(r&&r.top)||0;
  const width=Number(r&&r.width)||0, height=Number(r&&r.height)||0;
  return {top:top,left:left,width:width,height:height,right:left+width,bottom:top+height,x:left,y:top};
};
const __kdElemToSpec=function(el){
  let html='';
  try{html=typeof el.outerHTML==='string'?el.outerHTML:'';}catch(_e){html='';}
  const spec={kind:'created',html:html,handlers:[],children:[],kdId:'kd'+String(++__kdElSeq)};
  const h=__kdHookOf(el);
  if(h){
    // 已挂载元素的样式在 outerHTML 里;这里保留累积表,后续改动继续补发。
    // 但宿主落 DOM 前会做 style 声明级清洗,显式带 css 更稳(display/position 这类关键样式不丢)。
    for(const x of h.handlers)spec.handlers.push({evt:x.evt,jqId:x.jqId,selector:null});
    if(Object.keys(h.style).length)spec.css=Object.assign({},h.style);
    h.spec=spec;
  }
  return spec;
};
// spec 落到目标上:目标可为 created 集合(嵌套进 children)、选择器串、或 ref 句柄
const __kdAppendSpec=function(spec,target){
  if(target&&target.__kdSpec){
    const p=target.__kdSpec;
    if(p.mounted&&p.kdId)enqueue({ref:{kind:'kdel',id:p.kdId},method:'appendCreated',args:[spec]});
    else p.children.push(spec);
    spec.mounted=true;
    return;
  }
  if(target&&typeof target.__kdRefGet==='function'){
    const r=target.__kdRefGet();
    if(r){enqueue({ref:r,method:'appendCreated',args:[spec]});spec.mounted=true;return;}
  }
  if(typeof target==='string'){enqueue({ref:{kind:'selector',value:target},method:'appendCreated',args:[spec]});spec.mounted=true;return;}
  if(target&&target.kind){enqueue({ref:target,method:'appendCreated',args:[spec]});spec.mounted=true;}
};
try{
  const __kdNativeCreate=document.createElement.bind(document);
  Object.defineProperty(document,'createElement',{configurable:true,writable:true,value:function(tag,opts){
    const el=__kdNativeCreate(tag,opts);
    try{
      const hooks={handlers:[],spec:null,mounted:false,style:{}};
      Object.defineProperty(el,'__kdNativePatched',{value:true,configurable:true});
      // ownerDocument 指宿主文档门面:作者脚本用 ownerDocument.defaultView 找窗口绑收尾
      // 监听(拖拽必备),原生 ownerDocument 会落到沙箱自己的 window,宿主事件永远不来。
      try{Object.defineProperty(el,'ownerDocument',{configurable:true,get:function(){return __kdHostDocumentFacade;}});}catch(_e){}
      const origAdd=typeof el.addEventListener==='function'?el.addEventListener.bind(el):null;
      Object.defineProperty(el,'addEventListener',{configurable:true,writable:true,value:function(evt,fn,capture){
        if(typeof fn!=='function'){if(origAdd)return origAdd(evt,fn,capture);return;}
        const id=++jqIdSeq;jqHandlers.set(id,fn);
        const name=String(evt);
        // 已挂载:直接在宿主真实节点上绑(事件以 jq-event 回发);未挂载:登记进 spec
        if(hooks.mounted&&hooks.spec&&hooks.spec.kdId)enqueue({ref:{kind:'kdel',id:hooks.spec.kdId},method:'on',args:[name,id,null]});
        else hooks.handlers.push({evt:name,jqId:id});
      }});
      const nativeStyle=el.style;
      const styleProxy=new Proxy({},{get:function(_t,k){
        if(k==='setProperty')return function(p,v){hooks.style[String(p)]=String(v);try{if(nativeStyle)nativeStyle.setProperty(p,String(v));}catch(_e){}__kdSyncHookStyle(hooks);};
        if(k==='removeProperty')return function(p){delete hooks.style[String(p)];try{if(nativeStyle)nativeStyle.removeProperty(p);}catch(_e){}__kdSyncHookStyle(hooks);};
        if(k==='getPropertyValue')return function(p){return hooks.style[String(p)]||'';};
        if(k==='cssText')return '';
        if(k==='item')return function(){return '';};
        if(k==='length')return 0;
        return hooks.style[k]!==undefined?hooks.style[k]:'';
      },set:function(_t,k,v){
        hooks.style[String(k)]=String(v);
        try{if(nativeStyle)nativeStyle[String(k)]=String(v);}catch(_e){}
        __kdSyncHookStyle(hooks);
        return true;
      }});
      Object.defineProperty(el,'style',{configurable:true,get:function(){return styleProxy;},set:function(v){
        if(v&&typeof v==='object'){for(const k in v){hooks.style[k]=String(v[k]);try{if(nativeStyle)nativeStyle[k]=String(v[k]);}catch(_e){}}
          __kdSyncHookStyle(hooks);}
      }});
      if(__kdNativeHooks)__kdNativeHooks.set(el,hooks);
      // 几何门面:原生 createElement 造出来的节点同样只在宿主里真实存在
      try{
        Object.defineProperty(el,'getBoundingClientRect',{configurable:true,writable:true,value:function(){
          const h=(__kdNativeHooks&&__kdNativeHooks.get(this))||hooks;
          return __kdRectOf(h&&h.spec?h.spec.kdId:'');
        }});
        Object.defineProperty(el,'offsetWidth',{configurable:true,get:function(){return __kdRectOf(hooks.spec?hooks.spec.kdId:'').width;}});
        Object.defineProperty(el,'offsetHeight',{configurable:true,get:function(){return __kdRectOf(hooks.spec?hooks.spec.kdId:'').height;}});
      }catch(_e){}
    }catch(_e){/* 元素不可改(极少见):退回原生语义,作者脚本自行处理 */}
    return el;
  }});
}catch(e){warn('document.createElement 门面安装失败(作者脚本原生建节点可能不显示): '+(e&&e.message?e.message:e));}
// jQuery 动画方法的效果回调语义:fadeIn(120,cb) / fadeOut(cb) / hide({duration},cb) 里的
// 函数参数必须在动作后异步执行一次。悬浮球「关闭」正是 fadeOut(120,function(){ 把球
// display 显示回来 })——垫片早期把回调整个丢掉,表现就是「点关闭后球永久消失只能刷新」
// (2026-10-29 实跑复现)。没有动画引擎,这里按 duration 直接 setTimeout 触发回调。
const __kdAnimArgs=function(args){
  let ms=0, cb=null;
  for(let i=0;i<args.length;i++){
    const a=args[i];
    if(typeof a==='function')cb=a;
    else if(typeof a==='number')ms=a;
    else if(typeof a==='string'){const n=parseInt(a,10);if(isFinite(n))ms=n;}
    else if(a&&typeof a==='object'&&typeof a.duration==='number')ms=a.duration;
  }
  return {ms:ms, cb:cb};
};
const __kdAnimRun=function(coll,args){
  const p=__kdAnimArgs(args);
  if(!p.cb)return;
  const delay=p.ms>0?Math.min(p.ms,1000):0;
  setTimeout(function(){try{p.cb.call(coll);}catch(__e){send('warn',{message:'动画回调出错: '+((__e&&(__e.message||__e))||'unknown')});}},delay);
};
`;
