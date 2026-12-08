// lodash-zod-shim.ts — 沙箱内联 Lodash 扩展子集 + MVU Schema / Zod 校验强转引擎源码字符串
// 独立成兄弟模块,保持 boot-script.ts < 1000 行;用 String.raw 保证正则反斜杠不被模板字面量吃掉。
// 注意:_.get 的 stat_data 叶子解包(Array.isArray(v)&&v.length===2&&typeof v[1]==='string' → v[0])
// 与 mvu/unwrap.ts 的 unwrapStatLeaf 语义同步,绝不截断真实数组,改动必须双侧同改。

import { MVU_SCHEMA_ENGINE_JS } from './mvu-inline-engine';

const LODASH_PART_JS: string = String.raw`
// ---- lodash 扩展子集(保留 stat_data 叶子 [新值,原因] 自动取 [0]) ----
const __kdToPath=(p)=>{
  if(Array.isArray(p))return p.map(String).filter((s)=>s.length>0);
  if(typeof p==='number')return [String(p)];
  if(typeof p!=='string'||p==='')return [];
  const segs=[];
  const re=/[^.[\]]+|\[(?:'([^']*)'|"([^"]*)"|([^\]]*))\]/g;
  let m;
  while((m=re.exec(p))!==null){const s=m[1]??m[2]??m[3]??m[0];if(s!=='')segs.push(s);}
  return segs;
};
const __kdPathRead=(obj,path)=>{
  if(path==='')return obj;
  const segs=__kdToPath(path);
  if(segs.length===0)return path===''?obj:undefined;
  if(segs.some((s)=>FORBIDDEN.has(s)))return undefined;
  let cur=obj;
  for(const seg of segs){if(cur===null||cur===undefined||typeof cur!=='object')return undefined;cur=cur[seg];}
  return cur;
};
const __kdPathWrite=(obj,path,value)=>{
  if(obj===null||obj===undefined||typeof obj!=='object')return obj;
  if(path===''){if(typeof value==='object'&&value!==null)Object.assign(obj,value);return obj;}
  const segs=__kdToPath(path);
  if(segs.length===0||segs.some((s)=>FORBIDDEN.has(s)))return obj;
  let cur=obj;
  for(let i=0;i<segs.length-1;i++){
    const seg=segs[i];const next=cur[seg];const isIdx=/^\d+$/.test(segs[i+1]);
    if(typeof next!=='object'||next===null){const created=isIdx?[]:{};cur[seg]=created;cur=created;}
    else cur=next;
  }
  cur[segs[segs.length-1]]=value;
  return obj;
};
const __kdPathUnset=(obj,path)=>{
  if(obj===null||obj===undefined||typeof obj!=='object')return true;
  const segs=__kdToPath(path);
  if(segs.length===0)return true;
  if(segs.some((s)=>FORBIDDEN.has(s)))return false;
  let cur=obj;
  for(let i=0;i<segs.length-1;i++){
    if(cur===null||cur===undefined||typeof cur!=='object')return true;
    cur=cur[segs[i]];
  }
  if(cur===null||cur===undefined||typeof cur!=='object')return true;
  return delete cur[segs[segs.length-1]];
};
const __kdPathHas=(obj,path)=>{
  if(obj===null||obj===undefined||typeof obj!=='object')return false;
  const segs=__kdToPath(path);
  if(segs.length===0||segs.some((s)=>FORBIDDEN.has(s)))return false;
  let cur=obj;
  for(const seg of segs){
    if(cur===null||cur===undefined||typeof cur!=='object')return false;
    if(!Object.prototype.hasOwnProperty.call(cur,seg))return false;
    cur=cur[seg];
  }
  return true;
};
const __kdIsPlainObject=(v)=>{
  if(v===null||typeof v!=='object'||Array.isArray(v))return false;
  const proto=Object.getPrototypeOf(v);
  if(proto===null)return true;
  return Object.prototype.toString.call(v)==='[object Object]'&&Object.getPrototypeOf(proto)===null;
};
const __kdCloneDeep=(v,seen)=>{
  if(v===null||typeof v!=='object')return v;
  if(v instanceof Date)return new Date(v.getTime());
  if(v instanceof RegExp)return new RegExp(v.source,v.flags);
  const map=seen||new WeakMap();
  if(map.has(v))return map.get(v);
  if(Array.isArray(v)){const arr=[];map.set(v,arr);for(let i=0;i<v.length;i++)arr[i]=__kdCloneDeep(v[i],map);return arr;}
  if(v instanceof Map){const m=new Map();map.set(v,m);v.forEach((val,k)=>m.set(__kdCloneDeep(k,map),__kdCloneDeep(val,map)));return m;}
  if(v instanceof Set){const s=new Set();map.set(v,s);v.forEach((val)=>s.add(__kdCloneDeep(val,map)));return s;}
  const out={};map.set(v,out);
  for(const k of Object.keys(v))out[k]=__kdCloneDeep(v[k],map);
  return out;
};
const __kdIsEqual=(a,b,seen)=>{
  if(Object.is(a,b))return true;
  if(a===null||b===null||typeof a!=='object'||typeof b!=='object')return false;
  if(a instanceof Date&&b instanceof Date)return a.getTime()===b.getTime();
  if(a instanceof RegExp&&b instanceof RegExp)return a.source===b.source&&a.flags===b.flags;
  if(Array.isArray(a)!==Array.isArray(b))return false;
  const map=seen||new WeakMap();
  if(map.get(a)===b)return true;
  map.set(a,b);
  if(Array.isArray(a)){
    if(a.length!==b.length)return false;
    for(let i=0;i<a.length;i++)if(!__kdIsEqual(a[i],b[i],map))return false;
    return true;
  }
  const ka=Object.keys(a),kb=Object.keys(b);
  if(ka.length!==kb.length)return false;
  for(const k of ka){if(!Object.prototype.hasOwnProperty.call(b,k)||!__kdIsEqual(a[k],b[k],map))return false;}
  return true;
};
const __kdMergeOne=(target,src)=>{
  if(!src||typeof src!=='object')return target;
  for(const k of Object.keys(src)){
    if(FORBIDDEN.has(k))continue;
    const sv=src[k],tv=target[k];
    if(__kdIsPlainObject(sv)){
      target[k]=__kdMergeOne(__kdIsPlainObject(tv)?tv:{},sv);
    }else if(Array.isArray(sv)){
      target[k]=__kdCloneDeep(sv);
    }else if(sv!==undefined){
      target[k]=sv;
    }
  }
  return target;
};
const __kdFlattenKeys=(args)=>{
  const out=[];
  for(const a of args){if(Array.isArray(a))for(const x of a)out.push(x);else if(a!==undefined)out.push(a);}
  return out;
};
const __kdForEach=(col,fn)=>{
  if(col===null||col===undefined||typeof fn!=='function')return col;
  if(Array.isArray(col)){
    for(let i=0;i<col.length;i++){if(fn(col[i],i,col)===false)break;}
  }else if(typeof col==='object'){
    const keys=Object.keys(col);
    for(let i=0;i<keys.length;i++){const k=keys[i];if(fn(col[k],k,col)===false)break;}
  }
  return col;
};
const __kdIteratee=(fn)=>{
  if(typeof fn==='function')return fn;
  if(typeof fn==='string')return (item)=>__kdPathRead(item,fn);
  return (x)=>x;
};
const __kdMap=(col,fn)=>{
  const iter=__kdIteratee(fn);
  if(Array.isArray(col))return col.map((v,i)=>iter(v,i,col));
  if(col&&typeof col==='object')return Object.keys(col).map((k)=>iter(col[k],k,col));
  return [];
};
const __kdFilter=(col,fn)=>{
  const pred=__kdIteratee(fn);
  if(Array.isArray(col))return col.filter((v,i)=>pred(v,i,col));
  if(col&&typeof col==='object')return Object.keys(col).filter((k)=>pred(col[k],k,col)).map((k)=>col[k]);
  return [];
};
const __kdPickBy=(obj,fn)=>{
  const pred=typeof fn==='function'?fn:Boolean;
  const out={};
  if(!obj||typeof obj!=='object')return out;
  for(const k of Object.keys(obj)){if(pred(obj[k],k))out[k]=obj[k];}
  return out;
};
const __kdOmitBy=(obj,fn)=>{
  const pred=typeof fn==='function'?fn:Boolean;
  const out={};
  if(!obj||typeof obj!=='object')return out;
  for(const k of Object.keys(obj)){if(!pred(obj[k],k))out[k]=obj[k];}
  return out;
};
const __kdSortBy=(col,iter)=>{
  const arr=Array.isArray(col)?col.slice():(col&&typeof col==='object'?Object.values(col):[]);
  const fn=__kdIteratee(iter);
  return arr.sort((a,b)=>{
    const ka=fn(a),kb=fn(b);
    if(ka===kb)return 0;
    if(ka===undefined||ka===null)return 1;
    if(kb===undefined||kb===null)return -1;
    return ka<kb?-1:1;
  });
};
const __kdEntries=(obj)=>obj&&typeof obj==='object'?Object.entries(obj):[];
const __kdFromPairs=(pairs)=>{
  const out={};
  if(!Array.isArray(pairs))return out;
  for(const p of pairs){if(Array.isArray(p)&&p.length>=1&&!FORBIDDEN.has(String(p[0])))out[p[0]]=p[1];}
  return out;
};
const __kdTake=(arr,n=1)=>Array.isArray(arr)?arr.slice(0,Math.max(0,Number(n)||0)):[];
const __kdTakeRight=(arr,n=1)=>{
  if(!Array.isArray(arr))return [];
  const k=Math.max(0,Number(n)||0);
  return k===0?[]:arr.slice(-k);
};
const __kdGroupBy=(col,iter)=>{
  const out={};const fn=__kdIteratee(iter);
  __kdForEach(col,(v,k)=>{const g=String(fn(v,k));if(!FORBIDDEN.has(g))(out[g]||(out[g]=[])).push(v);});
  return out;
};
const __kdKeyBy=(col,iter)=>{
  const out={};const fn=__kdIteratee(iter);
  __kdForEach(col,(v,k)=>{const g=String(fn(v,k));if(!FORBIDDEN.has(g))out[g]=v;});
  return out;
};
const __kdMapValues=(obj,iter)=>{
  const out={};const fn=__kdIteratee(iter);
  if(obj&&typeof obj==='object'){for(const k of Object.keys(obj))out[k]=fn(obj[k],k,obj);}
  return out;
};
const __kdChain=(initial,explicit)=>{
  const wrap=(val)=>{
    const ret=(v)=>explicit?wrap(v):v;
    return {
      value:()=>val,
      valueOf:()=>val,
      toString:()=>String(val??''),
      entries:()=>wrap(__kdEntries(val)),
      toPairs:()=>wrap(__kdEntries(val)),
      fromPairs:()=>wrap(__kdFromPairs(val)),
      keys:()=>wrap(val&&typeof val==='object'?Object.keys(val):[]),
      values:()=>wrap(val&&typeof val==='object'?Object.values(val):[]),
      map:(fn)=>wrap(__kdMap(val,fn)),
      filter:(fn)=>wrap(__kdFilter(val,fn)),
      pickBy:(fn)=>wrap(__kdPickBy(val,fn)),
      omitBy:(fn)=>wrap(__kdOmitBy(val,fn)),
      sortBy:(fn)=>wrap(__kdSortBy(val,fn)),
      take:(n=1)=>wrap(__kdTake(val,n)),
      takeRight:(n=1)=>wrap(__kdTakeRight(val,n)),
      drop:(n=1)=>wrap(Array.isArray(val)?val.slice(Math.max(0,Number(n)||0)):[]),
      slice:(a,b)=>wrap(Array.isArray(val)?val.slice(a,b):[]),
      join:(sep=',')=>ret(Array.isArray(val)?val.join(sep):String(val??'')),
      uniq:()=>wrap(Array.isArray(val)?Array.from(new Set(val)):[]),
      compact:()=>wrap(Array.isArray(val)?val.filter(Boolean):[]),
      flatten:()=>wrap(Array.isArray(val)?val.flat():[]),
      reverse:()=>wrap(Array.isArray(val)?val.slice().reverse():[]),
      size:()=>ret(Array.isArray(val)||typeof val==='string'?val.length:(val&&typeof val==='object'?Object.keys(val).length:0)),
      first:()=>ret(Array.isArray(val)?val[0]:undefined),
      head:()=>ret(Array.isArray(val)?val[0]:undefined),
      last:()=>ret(Array.isArray(val)?val[val.length-1]:undefined),
      find:(fn)=>ret(Array.isArray(val)?val.find(__kdIteratee(fn)):Object.values(val||{}).find(__kdIteratee(fn))),
      some:(fn)=>ret(Array.isArray(val)?val.some(__kdIteratee(fn)):Object.values(val||{}).some(__kdIteratee(fn))),
      every:(fn)=>ret(Array.isArray(val)?val.every(__kdIteratee(fn)):Object.values(val||{}).every(__kdIteratee(fn))),
      reduce:(fn,acc)=>ret(Array.isArray(val)?val.reduce(fn,acc):Object.entries(val||{}).reduce((a,[k,v])=>fn(a,v,k),acc)),
      forEach:(fn)=>{__kdForEach(val,fn);return wrap(val);},
      each:(fn)=>{__kdForEach(val,fn);return wrap(val);},
      groupBy:(fn)=>wrap(__kdGroupBy(val,fn)),
      keyBy:(fn)=>wrap(__kdKeyBy(val,fn)),
      mapValues:(fn)=>wrap(__kdMapValues(val,fn)),
    };
  };
  return wrap(initial);
};
const _=Object.assign(function(val){return __kdChain(val,false);},{
  chain:(val)=>__kdChain(val,true),
  get:(obj,path,def)=>{let v=__kdPathRead(obj,path);if(Array.isArray(v)&&v.length===2&&typeof v[1]==='string')v=v[0];return v===undefined||v===null?def:v;},
  set:(obj,path,value)=>__kdPathWrite(obj,path,value),
  update:(obj,path,updater)=>{const cur=__kdPathRead(obj,path);const next=typeof updater==='function'?updater(cur):cur;return __kdPathWrite(obj,path,next);},
  unset:(obj,path)=>__kdPathUnset(obj,path),
  has:(obj,path)=>__kdPathHas(obj,path),
  forEach:__kdForEach,
  each:__kdForEach,
  map:__kdMap,
  filter:__kdFilter,
  find:(col,fn)=>Array.isArray(col)?col.find(__kdIteratee(fn)):Object.values(col||{}).find(__kdIteratee(fn)),
  some:(col,fn)=>Array.isArray(col)?col.some(__kdIteratee(fn)):Object.values(col||{}).some(__kdIteratee(fn)),
  every:(col,fn)=>Array.isArray(col)?col.every(__kdIteratee(fn)):Object.values(col||{}).every(__kdIteratee(fn)),
  pickBy:__kdPickBy,
  omitBy:__kdOmitBy,
  entries:__kdEntries,
  toPairs:__kdEntries,
  fromPairs:__kdFromPairs,
  keys:(o)=>o&&typeof o==='object'?Object.keys(o):[],
  values:(o)=>o&&typeof o==='object'?Object.values(o):[],
  sortBy:__kdSortBy,
  take:__kdTake,
  takeRight:__kdTakeRight,
  groupBy:__kdGroupBy,
  keyBy:__kdKeyBy,
  mapValues:__kdMapValues,
  uniq:(arr)=>Array.isArray(arr)?Array.from(new Set(arr)):[],
  compact:(arr)=>Array.isArray(arr)?arr.filter(Boolean):[],
  flatten:(arr)=>Array.isArray(arr)?arr.flat():[],
  defaultsDeep:(target,...sources)=>{
    const dst=target&&typeof target==='object'?target:{};
    const fill=(t,s)=>{if(!s||typeof s!=='object')return t;for(const k of Object.keys(s)){if(FORBIDDEN.has(k))continue;if(t[k]===undefined)t[k]=__kdCloneDeep(s[k]);else if(__kdIsPlainObject(t[k])&&__kdIsPlainObject(s[k]))fill(t[k],s[k]);}return t;};
    for(const s of sources)fill(dst,s);
    return dst;
  },
  isObject:(v)=>v!==null&&(typeof v==='object'||typeof v==='function'),
  isArray:Array.isArray,
  isString:(v)=>typeof v==='string',
  isNumber:(v)=>typeof v==='number',
  isBoolean:(v)=>typeof v==='boolean',
  isFunction:(v)=>typeof v==='function',
  isUndefined:(v)=>v===undefined,
  isNull:(v)=>v===null,
  round:(n,p=0)=>{const f=Math.pow(10,Number(p)||0);return Math.round(Number(n)*f)/f;},
  isEmpty:(v)=>{
    if(v===null||v===undefined)return true;
    if(Array.isArray(v)||typeof v==='string')return v.length===0;
    if(v instanceof Map||v instanceof Set)return v.size===0;
    if(typeof v==='object')return Object.keys(v).length===0;
    return true;
  },
  clamp:function(num,lower,upper){
    const n=Number(num);
    if(arguments.length<=2){const hi=Number(lower);return n>hi?hi:n;}
    const lo=Number(lower),hi=Number(upper);
    return n<lo?lo:(n>hi?hi:n);
  },
  cloneDeep:(v)=>__kdCloneDeep(v),
  isEqual:(a,b)=>__kdIsEqual(a,b),
  merge:(target,...sources)=>{
    const dst=target&&typeof target==='object'?target:{};
    for(const s of sources)__kdMergeOne(dst,s);
    return dst;
  },
  pick:(obj,...paths)=>{
    const out={};
    if(obj===null||obj===undefined||typeof obj!=='object')return out;
    for(const p of __kdFlattenKeys(paths)){
      if(__kdPathHas(obj,p))__kdPathWrite(out,p,__kdPathRead(obj,p));
    }
    return out;
  },
  omit:(obj,...paths)=>{
    if(obj===null||obj===undefined||typeof obj!=='object')return {};
    const out=__kdCloneDeep(obj);
    for(const p of __kdFlattenKeys(paths))__kdPathUnset(out,p);
    return out;
  },
  isPlainObject:__kdIsPlainObject,
  isNil:(v)=>v===null||v===undefined,
  debounce:(fn,wait=0)=>{
    let timer=null,lastArgs=null,lastThis=null;
    const invoke=()=>{const a=lastArgs,t=lastThis;lastArgs=null;lastThis=null;timer=null;return fn.apply(t,a||[]);};
    const wrapped=function(...args){
      lastArgs=args;lastThis=this;
      if(timer!==null&&typeof clearTimeout==='function')clearTimeout(timer);
      if(typeof setTimeout==='function')timer=setTimeout(invoke,Number(wait)||0);
      else return invoke();
    };
    wrapped.cancel=()=>{if(timer!==null&&typeof clearTimeout==='function')clearTimeout(timer);timer=null;lastArgs=null;lastThis=null;};
    wrapped.flush=()=>{if(timer!==null){if(typeof clearTimeout==='function')clearTimeout(timer);return invoke();}};
    return wrapped;
  },
  throttle:(fn,wait=0)=>{
    let lastTime=0,timer=null,lastArgs=null,lastThis=null;
    const ms=Number(wait)||0;
    const wrapped=function(...args){
      const now=Date.now();const rem=ms-(now-lastTime);
      if(rem<=0||rem>ms){
        if(timer!==null&&typeof clearTimeout==='function'){clearTimeout(timer);timer=null;}
        lastTime=now;return fn.apply(this,args);
      }
      lastArgs=args;lastThis=this;
      if(timer===null&&typeof setTimeout==='function'){
        timer=setTimeout(()=>{lastTime=Date.now();timer=null;const a=lastArgs,t=lastThis;lastArgs=null;lastThis=null;fn.apply(t,a||[]);},rem);
      }
    };
    wrapped.cancel=()=>{if(timer!==null&&typeof clearTimeout==='function')clearTimeout(timer);timer=null;lastTime=0;lastArgs=null;lastThis=null;};
    return wrapped;
  },
});
`;

const ZOD_PART_JS: string = String.raw`
const __kdMvuSchemas=__kdMeSchemas;
const __kdApplyMvuSchemas=__kdMeApplySchemas;
const z=(()=>{
const __kdMakeZod=(kind,meta)=>{
  const cfg=Object.assign({kind,transforms:[],refines:[],hasDefault:false,defaultVal:undefined,hasCatch:false,catchVal:undefined,coerce:null,shape:null,optional:false,nullable:false,minVal:null,maxVal:null,intOnly:false,nonEmpty:false,extensible:undefined,strict:false,pipeTarget:null},meta||{});
  const derive=(patch)=>__kdMakeZod(cfg.kind,Object.assign({},cfg,{transforms:cfg.transforms.slice(),refines:cfg.refines.slice()},patch));
  const evalVal=(v)=>{
    let val=v;
    if(val===undefined&&cfg.hasDefault)val=typeof cfg.defaultVal==='function'?cfg.defaultVal():__kdCloneDeep(cfg.defaultVal);
    if(val===undefined){if(cfg.optional||cfg.kind==='any'||cfg.kind==='unknown'||cfg.kind==='undefined'||cfg.kind==='void')return val;throw new Error('Expected '+cfg.kind+', received undefined');}
    if(val===null){if(cfg.nullable||cfg.kind==='any'||cfg.kind==='unknown'||cfg.kind==='null')return val;throw new Error('Expected '+cfg.kind+', received null');}
    if(cfg.coerce){
      if(cfg.coerce==='number')val=Number(val);
      else if(cfg.coerce==='string')val=String(val);
      else if(cfg.coerce==='boolean')val=Boolean(val);
      else if(cfg.coerce==='date')val=new Date(val);
    }
    if(cfg.kind==='string'){
      if(typeof val!=='string')throw new Error('Expected string');
      if(cfg.nonEmpty&&val.length===0)throw new Error('String must not be empty');
      if(cfg.minVal!==null&&val.length<cfg.minVal)throw new Error('String shorter than '+cfg.minVal);
      if(cfg.maxVal!==null&&val.length>cfg.maxVal)throw new Error('String longer than '+cfg.maxVal);
    }else if(cfg.kind==='number'){
      if(typeof val!=='number'||Number.isNaN(val))throw new Error('Expected number');
      if(cfg.intOnly&&!Number.isInteger(val))throw new Error('Expected integer');
      if(cfg.minVal!==null&&val<cfg.minVal)throw new Error('Number less than '+cfg.minVal);
      if(cfg.maxVal!==null&&val>cfg.maxVal)throw new Error('Number greater than '+cfg.maxVal);
    }else if(cfg.kind==='boolean'){
      if(typeof val!=='boolean')throw new Error('Expected boolean');
    }else if(cfg.kind==='enum'&&Array.isArray(cfg.options)){
      if(!cfg.options.includes(val))throw new Error('Invalid enum value');
    }else if(cfg.kind==='literal'){
      if(val!==cfg.value)throw new Error('Expected literal '+String(cfg.value));
    }else if(cfg.kind==='union'&&Array.isArray(cfg.options)){
      let ok=false;
      for(const opt of cfg.options){if(opt&&typeof opt.safeParse==='function'){const r=opt.safeParse(val);if(r&&r.success){val=r.data;ok=true;break;}}}
      if(!ok)throw new Error('Invalid union value');
    }else if(cfg.kind==='array'){
      if(!Array.isArray(val))throw new Error('Expected array');
      if(cfg.nonEmpty&&val.length===0)throw new Error('Array must not be empty');
      if(cfg.minVal!==null&&val.length<cfg.minVal)throw new Error('Array shorter than '+cfg.minVal);
      if(cfg.maxVal!==null&&val.length>cfg.maxVal)throw new Error('Array longer than '+cfg.maxVal);
      if(cfg.item&&typeof cfg.item.parse==='function')val=val.map((it)=>cfg.item.parse(it));
    }else if(cfg.kind==='object'&&cfg.shape){
      if(!val||typeof val!=='object'||Array.isArray(val))throw new Error('Expected object');
      const allowUnknown=cfg.extensible===true||(cfg.meta&&cfg.meta.extensible===true);
      const tpl=cfg.meta&&cfg.meta.template;
      const res={};
      for(const k of Object.keys(val)){
        if(FORBIDDEN.has(k)||k in cfg.shape)continue;
        if(cfg.strict)throw new Error('Unrecognized key: '+k);
        if(allowUnknown)res[k]=tpl!==undefined?__kdMeApplyTpl(val[k],tpl):val[k];
      }
      for(const k of Object.keys(cfg.shape)){
        const sub=cfg.shape[k];
        if(sub&&typeof sub.parse==='function'&&(k in val||sub._def&&sub._def.hasDefault)){
          res[k]=sub.parse(val[k]);
        }
      }
      val=res;
    }else if(cfg.kind==='record'){
      if(!val||typeof val!=='object'||Array.isArray(val))throw new Error('Expected record object');
      const valSchema=cfg.val||cfg.key;
      const tpl=cfg.meta&&cfg.meta.template;
      const res={};
      for(const k of Object.keys(val)){
        if(FORBIDDEN.has(k))continue;
        const item=tpl!==undefined?__kdMeApplyTpl(val[k],tpl):val[k];
        res[k]=(valSchema&&typeof valSchema.parse==='function')?valSchema.parse(item):item;
      }
      val=res;
    }else if(cfg.kind==='lazy'&&typeof cfg.getter==='function'){
      const inner=cfg.getter();if(inner&&typeof inner.parse==='function')val=inner.parse(val);
    }
    for(const tf of cfg.transforms)val=tf(val);
    for(const rf of cfg.refines)if(!rf(val))throw new Error('Refinement failed');
    if(cfg.pipeTarget&&typeof cfg.pipeTarget.parse==='function')val=cfg.pipeTarget.parse(val);
    return val;
  };
  const node={
    _def:cfg,
    shape:cfg.shape||undefined,
    options:cfg.options||undefined,
    default:(d)=>derive({hasDefault:true,defaultVal:d}),
    prefault:(d)=>derive({hasDefault:true,defaultVal:d}),
    optional:()=>derive({optional:true}),
    nullable:()=>derive({nullable:true}),
    nullish:()=>derive({optional:true,nullable:true}),
    min:(n)=>derive({minVal:typeof n==='number'?n:null}),
    max:(n)=>derive({maxVal:typeof n==='number'?n:null}),
    int:()=>derive({intOnly:true}),
    positive:()=>derive({minVal:Number.MIN_VALUE}),
    nonnegative:()=>derive({minVal:0}),
    negative:()=>derive({maxVal:-Number.MIN_VALUE}),
    finite:()=>derive({}),
    length:(n)=>derive({minVal:typeof n==='number'?n:null,maxVal:typeof n==='number'?n:null}),
    nonempty:()=>derive({nonEmpty:true}),
    regex:()=>derive({}),
    email:()=>derive({}),
    url:()=>derive({}),
    trim:()=>derive({transforms:cfg.transforms.concat([(x)=>typeof x==='string'?x.trim():x])}),
    toLowerCase:()=>derive({transforms:cfg.transforms.concat([(x)=>typeof x==='string'?x.toLowerCase():x])}),
    toUpperCase:()=>derive({transforms:cfg.transforms.concat([(x)=>typeof x==='string'?x.toUpperCase():x])}),
    transform:(fn)=>derive({transforms:typeof fn==='function'?cfg.transforms.concat([fn]):cfg.transforms}),
    describe:(d)=>derive({description:d}),
    meta:(m)=>derive(Object.assign({meta:Object.assign({},cfg.meta||{},m||{})},m&&typeof m.extensible==='boolean'?{extensible:m.extensible}:{})),
    brand:()=>derive({}),
    readonly:()=>derive({}),
    refine:(fn)=>derive({refines:typeof fn==='function'?cfg.refines.concat([fn]):cfg.refines}),
    superRefine:()=>derive({}),
    pipe:(other)=>derive({pipeTarget:other&&typeof other.parse==='function'?other:null}),
    catch:(c)=>derive({hasCatch:true,catchVal:c}),
    or:()=>derive({}),
    and:()=>derive({}),
    array:()=>__kdMakeZod('array',{item:node}),
    extend:(extra)=>derive({shape:Object.assign({},cfg.shape||{},extra||{})}),
    merge:(other)=>derive({shape:Object.assign({},cfg.shape||{},(other&&other.shape)||{})}),
    pick:(mask)=>{const s={};if(cfg.shape&&mask)for(const k of Object.keys(mask))if(mask[k]&&k in cfg.shape)s[k]=cfg.shape[k];return derive({shape:s});},
    omit:(mask)=>{const s=Object.assign({},cfg.shape||{});if(mask)for(const k of Object.keys(mask))if(mask[k])delete s[k];return derive({shape:s});},
    partial:()=>derive({}),
    passthrough:()=>derive({extensible:true,strict:false}),
    strict:()=>derive({extensible:false,strict:true}),
    catchall:()=>derive({}),
    parse:(v)=>{
      try{return evalVal(v);}
      catch(e){if(cfg.hasCatch)return typeof cfg.catchVal==='function'?cfg.catchVal(e):__kdCloneDeep(cfg.catchVal);throw e;}
    },
    safeParse:(v)=>{
      try{return {success:true,data:node.parse(v)};}
      catch(error){return {success:false,error};}
    },
    parseAsync:(v)=>Promise.resolve().then(()=>node.parse(v)),
    safeParseAsync:(v)=>Promise.resolve().then(()=>node.safeParse(v)),
  };
  return node;
};
const __kdZodRaw={
  object:(shape)=>__kdMakeZod('object',{shape:shape||{}}),
  strictObject:(shape)=>__kdMakeZod('object',{shape:shape||{},extensible:false,strict:true}),
  looseObject:(shape)=>__kdMakeZod('object',{shape:shape||{},extensible:true,strict:false}),
  string:()=>__kdMakeZod('string'),
  number:()=>__kdMakeZod('number'),
  int:()=>__kdMakeZod('number',{intOnly:true}),
  boolean:()=>__kdMakeZod('boolean'),
  array:(item)=>__kdMakeZod('array',{item}),
  record:(k,v)=>__kdMakeZod('record',v?{key:k,val:v}:{key:null,val:k}),
  partialRecord:(k,v)=>__kdMakeZod('record',v?{key:k,val:v}:{key:null,val:k}),
  enum:(vals)=>{const o={};if(Array.isArray(vals))for(const x of vals)o[x]=x;const n=__kdMakeZod('enum',{options:vals||[]});n.Values=o;return n;},
  nativeEnum:(e)=>__kdMakeZod('nativeEnum',{enum:e}),
  union:(opts)=>__kdMakeZod('union',{options:opts||[]}),
  discriminatedUnion:(k,opts)=>__kdMakeZod('discriminatedUnion',{key:k,options:opts||[]}),
  literal:(v)=>__kdMakeZod('literal',{value:v}),
  tuple:(items)=>__kdMakeZod('tuple',{items:items||[]}),
  any:()=>__kdMakeZod('any'),
  unknown:()=>__kdMakeZod('unknown'),
  null:()=>__kdMakeZod('null'),
  undefined:()=>__kdMakeZod('undefined'),
  void:()=>__kdMakeZod('void'),
  never:()=>__kdMakeZod('never'),
  date:()=>__kdMakeZod('date'),
  preprocess:(fn,schema)=>__kdMakeZod('preprocess',{transforms:typeof fn==='function'?[fn,(x)=>schema&&typeof schema.parse==='function'?schema.parse(x):x]:[]}),
  lazy:(fn)=>__kdMakeZod('lazy',{getter:fn}),
  coerce:Object.freeze({
    number:()=>__kdMakeZod('number',{coerce:'number'}),
    string:()=>__kdMakeZod('string',{coerce:'string'}),
    boolean:()=>__kdMakeZod('boolean',{coerce:'boolean'}),
    date:()=>__kdMakeZod('date',{coerce:'date'}),
  }),
};
__kdZodRaw.z=__kdZodRaw;
return Object.freeze(__kdZodRaw);
})();
`;

export const LODASH_ZOD_SHIM_JS: string = LODASH_PART_JS + MVU_SCHEMA_ENGINE_JS + ZOD_PART_JS;
