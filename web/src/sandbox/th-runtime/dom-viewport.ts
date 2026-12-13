// dom-viewport.ts — 统一宿主样式注入(host-style)、#chat data-* 属性桥(host-chat-attr)、
// 虚拟 #send_textarea/#send_but/#send_form 桥、头像 CSS 注入与 pagehide 清理代码生成。

/** 生成 DOM / 视口 / 虚拟宿主文档桥接 JS 源码段 */
export function buildDomViewportRuntimeJs(): string {
  return `
var __kdTrackedStyleIds=new Set();
function __kdEscCssUrl(url){
  return String(url||'').replace(/[\\\\"'\\r\\n()]/g,'');
}
function __kdUpdateAvatarCss(){
  try{
    if(typeof document==='undefined'||!document.head)return;
    var u=__kdEscCssUrl(__kdState.userAvatarPath);
    var c=__kdEscCssUrl(__kdState.charAvatarPath);
    var rules=[];
    if(u)rules.push('.user_avatar{background-image:url("'+u+'");}');
    if(c)rules.push('.char_avatar{background-image:url("'+c+'");}');
    var el=document.getElementById('kd-th-avatar-style');
    if(rules.length===0){if(el&&el.remove)el.remove();return;}
    if(!el){el=document.createElement('style');el.id='kd-th-avatar-style';document.head.appendChild(el);}
    el.textContent=':root{'+(u?'--kd-user-avatar:url("'+u+'");':'')+(c?'--kd-char-avatar:url("'+c+'");':'')+'}'+rules.join('');
  }catch(_e){}
}
function __kdInstallUnifiedDomViewport(){
  __kdUpdateAvatarCss();
  if(typeof document==='undefined'||!document.implementation||typeof document.implementation.createHTMLDocument!=='function')return;
  var hd=document.implementation.createHTMLDocument('kedai-th-host-mirror');
  var styles=new Map();
  var syncStyle=function(el,css){
    var sid=String((el&&el.id)||'kd-th-style');
    if(css){styles.set(sid,el);__kdTrackedStyleIds.add(sid);}
    else{styles.delete(sid);__kdTrackedStyleIds.delete(sid);}
    __kdThPost('host-style',{id:sid,css:String(css||'')});
  };
  var patchStyle=function(el){
    if(!el||el.__kdThStyleBridged)return;
    el.__kdThStyleBridged=true;
    var val=String(el.textContent||'');
    try{
      Object.defineProperty(el,'textContent',{configurable:true,enumerable:true,get:function(){return val;},set:function(v){val=v==null?'':String(v);syncStyle(el,val);}});
      Object.defineProperty(el,'innerHTML',{configurable:true,enumerable:true,get:function(){return val;},set:function(v){val=v==null?'':String(v);syncStyle(el,val);}});
    }catch(_e){}
    var origRem=typeof el.remove==='function'?el.remove.bind(el):null;
    try{el.remove=function(){val='';syncStyle(el,'');if(origRem)return origRem();};}catch(_e){}
    if(el.id)styles.set(String(el.id),el);
    if(val)syncStyle(el,val);
  };
  if(hd.head&&typeof hd.head.appendChild==='function'){
    var origAppend=hd.head.appendChild.bind(hd.head);
    hd.head.appendChild=function(node){
      if(node&&String(node.tagName||'').toUpperCase()==='STYLE'){patchStyle(node);return node;}
      return origAppend(node);
    };
  }
  var chatEl=hd.createElement('div');
  chatEl.id='chat';
  var origSetA=chatEl.setAttribute.bind(chatEl);
  var origRemA=chatEl.removeAttribute.bind(chatEl);
  chatEl.setAttribute=function(name,val){
    origSetA(name,val);
    var k=String(name||'').trim();
    if(/^data-[a-z0-9_-]+$/i.test(k)&&!/^data-kd-/i.test(k))__kdThPost('host-chat-attr',{op:'set',name:k,value:String(val==null?'':val)});
  };
  chatEl.removeAttribute=function(name){
    origRemA(name);
    var k=String(name||'').trim();
    if(/^data-[a-z0-9_-]+$/i.test(k)&&!/^data-kd-/i.test(k))__kdThPost('host-chat-attr',{op:'remove',name:k});
  };
  hd.body.appendChild(chatEl);
  var form=hd.createElement('form');form.id='send_form';
  var ta=hd.createElement('textarea');ta.id='send_textarea';ta.className='text_pole';
  var btn=hd.createElement('button');btn.id='send_but';btn.type='button';
  var lastFill='';
  var notifyFill=function(){
    var cur=String(ta.value||'');
    if(cur!==lastFill){lastFill=cur;triggerSlash('/setinput '+cur).catch(function(){});}
  };
  var notifySend=function(){
    var cur=String(ta.value||'').trim();
    if(!cur)return;
    ta.value='';lastFill='';
    triggerSlash('/send '+cur).catch(function(){});
  };
  ta.addEventListener('input',notifyFill);
  ta.addEventListener('change',notifyFill);
  btn.addEventListener('click',notifySend);
  form.addEventListener('submit',function(e){if(e&&e.preventDefault)e.preventDefault();notifySend();});
  form.appendChild(ta);form.appendChild(btn);hd.body.appendChild(form);
  var origGetById=hd.getElementById.bind(hd);
  hd.getElementById=function(id){
    var k=String(id||'');
    if(k&&styles.has(k))return styles.get(k);
    return origGetById(id);
  };
  globalThis.__kdThHostDoc=hd;
  var realParent=__kdParentRef;
  var __kdBindCache=new WeakMap();
  var __kdReadGlobal=function(k){
    if(k==='fetch')return globalThis.fetch;
    var v=globalThis[k];
    if(typeof v==='function'&&!('prototype' in v)&&Function.prototype.toString.call(v).indexOf('[native code]')>=0){
      var b=__kdBindCache.get(v);
      if(!b){b=v.bind(globalThis);__kdBindCache.set(v,b);}
      return b;
    }
    return v;
  };
  var parentProxy=new Proxy({},{
    get:function(_t,k){
      if(k==='document')return hd;
      if(k==='frameElement')return null;
      if(k==='postMessage')return function(msg,origin){
        if(msg&&typeof msg==='object'&&msg.type==='resizeIframe'){
          var rh=Number(msg.height);
          if(Number.isFinite(rh)&&rh>=32)__kdThPost(__KD_MODE==='render-frame'?'kd-panel-resize':'height',{height:Math.round(rh)});
          return;
        }
        return realParent.postMessage.apply(realParent,arguments);
      };
      if(k==='top'||k==='parent'||k==='self'||k==='window'||k==='frames'||k==='globalThis')return parentProxy;
      return __kdReadGlobal(k);
    },
    set:function(_t,k,v){
      if(k==='document'||k==='top'||k==='parent'||k==='self'||k==='window'||k==='frames'||k==='globalThis'||k==='frameElement')return true;
      globalThis[k]=v;
      return true;
    },
    has:function(_t,k){
      if(k==='document'||k==='top'||k==='parent'||k==='self'||k==='window'||k==='frames'||k==='globalThis'||k==='frameElement')return true;
      return k in globalThis;
    },
    deleteProperty:function(_t,k){
      if(k==='document'||k==='top'||k==='parent'||k==='self'||k==='window'||k==='frames'||k==='globalThis'||k==='frameElement')return true;
      try{return delete globalThis[k];}catch(_e){return false;}
    },
    getOwnPropertyDescriptor:function(_t,k){
      if(k==='document'||k==='top'||k==='parent'||k==='self'||k==='window'||k==='frames'||k==='globalThis'||k==='frameElement'){
        return {configurable:true,enumerable:true,writable:false,value:parentProxy[k]};
      }
      var d=Object.getOwnPropertyDescriptor(globalThis,k);
      return d?Object.assign({},d,{configurable:true}):undefined;
    },
    defineProperty:function(t,k,desc){
      if(k==='document'||k==='top'||k==='parent'||k==='self'||k==='window'||k==='frames'||k==='globalThis'||k==='frameElement')return true;
      try{
        Object.defineProperty(globalThis,k,desc);
        if(desc&&desc.configurable===false){try{Object.defineProperty(t,k,desc);}catch(_e){}}
        return true;
      }catch(_e){return false;}
    },
    ownKeys:function(){return Reflect.ownKeys(globalThis);},
  });
  globalThis.__kdParentProxy=parentProxy;
  try{Object.defineProperty(window,'parent',{configurable:true,enumerable:true,get:function(){return parentProxy;}});}catch(_e){}
  try{
    addEventListener('pagehide',function(){
      __kdTrackedStyleIds.forEach(function(sid){__kdThPost('host-style',{id:sid,css:''});});
      __kdTrackedStyleIds.clear();
    });
  }catch(_e){}
}
`;
}
