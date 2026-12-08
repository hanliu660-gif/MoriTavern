// mvu-inline-engine.ts — 沙箱与统一 th-runtime 共用的内联 MVU 命令解析、精确分段执行与 delta_data 计算引擎。
// 使用 String.raw 避免正则反斜杠转义漂移；支持 <UpdateVariable>/<VariableUpdate>/<Update>、
// RFC 6901 ~1/~0 与含点键（Dr. Smith）、RFC 6902 copy/test 原子回滚、7 种 _.cmd 文本命令与真实 delta_data。

export const MVU_INLINE_ENGINE_JS: string = String.raw`
const {__kdMeEvents,__kdMeNormMvu,__kdMeGetVar,__kdMeSetVar,__kdMeGetRecord,__kdMeParseMsg,__kdMeDelta}=(()=>{
const __kdMeForbid=new Set(['__proto__','constructor','prototype']);
const __kdMeIsObj=(v)=>v!==null&&typeof v==='object'&&!Array.isArray(v)&&!(v instanceof Date);
const __kdMeIsVwd=(v)=>Array.isArray(v)&&v.length===2&&typeof v[1]==='string';
const __kdMeUnwrap=(v)=>__kdMeIsVwd(v)?v[0]:v;
const __kdMeClone=(v)=>{try{return JSON.parse(JSON.stringify(v));}catch(_e){return v;}};
const __kdMeEq=(a,b)=>{
  if(Object.is(a,b))return true;
  if(typeof a!==typeof b||a===null||b===null)return false;
  if(Array.isArray(a)||Array.isArray(b)){
    if(!Array.isArray(a)||!Array.isArray(b)||a.length!==b.length)return false;
    for(let i=0;i<a.length;i++)if(!__kdMeEq(a[i],b[i]))return false;
    return true;
  }
  if(typeof a==='object'&&typeof b==='object'){
    const ka=Object.keys(a),kb=Object.keys(b);
    if(ka.length!==kb.length)return false;
    for(let i=0;i<ka.length;i++){const k=ka[i];if(!Object.prototype.hasOwnProperty.call(b,k)||!__kdMeEq(a[k],b[k]))return false;}
    return true;
  }
  return false;
};
const __kdMeParsePath=(p)=>{
  if(Array.isArray(p))return p.map(String).filter(Boolean);
  if(typeof p!=='string'||!p)return [];
  if(p.indexOf('[')<0)return p.split('.');
  const out=[],re=/[^.[\]]+|\[(?:'([^']*)'|"([^"]*)"|([^\]]*))\]/g;
  let m;
  while((m=re.exec(p))!==null){const s=m[1]!=null?m[1]:(m[2]!=null?m[2]:(m[3]!=null?m[3]:m[0]));if(s!=='')out.push(s);}
  return out;
};
const __kdMePtrSegs=(p)=>{
  if(!p)return [];
  const s=String(p).replace(/^\//,'');
  if(!s)return [];
  return s.split('/').filter(Boolean).map((x)=>x.replace(/~1/g,'/').replace(/~0/g,'~'));
};
const __kdMeSegGet=(obj,segs)=>{
  if(!segs.length)return obj;
  let cur=obj;
  for(let i=0;i<segs.length;i++){
    const k=segs[i];
    if(__kdMeForbid.has(k)||cur===null||cur===undefined||typeof cur!=='object')return undefined;
    cur=cur[k];
  }
  return cur;
};
const __kdMeSegSet=(obj,segs,val)=>{
  if(!segs.length){if(__kdMeIsObj(val))Object.assign(obj,val);return;}
  for(let i=0;i<segs.length;i++)if(__kdMeForbid.has(segs[i]))return;
  let cur=obj;
  for(let i=0;i<segs.length-1;i++){
    const k=segs[i],nxt=cur[k],isIdx=/^\d+$/.test(segs[i+1]);
    if(typeof nxt!=='object'||nxt===null){const c=isIdx?[]:{};cur[k]=c;cur=c;}else cur=nxt;
  }
  cur[segs[segs.length-1]]=val;
};
const __kdMeSegDel=(obj,segs)=>{
  if(!segs.length)return;
  for(let i=0;i<segs.length;i++)if(__kdMeForbid.has(segs[i]))return;
  let cur=obj;
  for(let i=0;i<segs.length-1;i++){
    if(cur===null||cur===undefined||typeof cur!=='object')return;
    cur=cur[segs[i]];
  }
  if(cur===null||cur===undefined||typeof cur!=='object')return;
  const last=segs[segs.length-1];
  if(Array.isArray(cur)){if(/^\d+$/.test(last)){const idx=Number(last);if(idx>=0&&idx<cur.length)cur.splice(idx,1);}return;}
  delete cur[last];
};
const __kdMeDelta=(beforeStat,afterStat,afterDisp)=>{
  const delta={},bef=__kdMeIsObj(beforeStat)?beforeStat:{},aft=__kdMeIsObj(afterStat)?afterStat:{},dp=__kdMeIsObj(afterDisp)?afterDisp:{};
  for(const k of Object.keys(aft)){
    if(__kdMeForbid.has(k))continue;
    const av=aft[k],bv=bef[k],dv=dp[k];
    if(__kdMeIsObj(av)){
      const sub=__kdMeDelta(__kdMeIsObj(bv)?bv:{},av,__kdMeIsObj(dv)?dv:null);
      if(Object.keys(sub).length>0)delta[k]=sub;
      continue;
    }
    const aV=__kdMeUnwrap(av),bV=bv===undefined?undefined:__kdMeUnwrap(bv);
    if(bv===undefined||!__kdMeEq(aV,bV)){
      delta[k]=typeof dv==='string'?dv:(String(bV??'')+'->'+String(aV)+'('+(__kdMeIsVwd(av)?av[1]:'更新')+')');
    }
  }
  for(const k of Object.keys(bef)){
    if(__kdMeForbid.has(k)||k in aft)continue;
    const dv=dp[k];
    delta[k]=typeof dv==='string'?dv:(String(__kdMeUnwrap(bef[k])??'')+'->null(删除)');
  }
  return delta;
};
const __kdMeParseLit=(raw)=>{
  const t=String(raw||'').trim();
  if(!t)return '';
  if((t[0]==="'"&&t[t.length-1]==="'")||(t[0]==='"'&&t[t.length-1]==='"')||(t[0]==='\x60'&&t[t.length-1]==='\x60')){
    return t.slice(1,-1).replace(/\\'/g,"'").replace(/\\"/g,'"').replace(/\\n/g,'\n').replace(/\\t/g,'\t').replace(/\\\\/g,'\\');
  }
  if(/^\+\d+(?:\.\d+)?$/.test(t))return Number(t);
  try{return JSON.parse(t);}catch(_e){
    try{
      const fixed=t.replace(/([{,]\s*)([A-Za-z_$\u4e00-\u9fff][\w$-\u4e00-\u9fff]*)(\s*:)/g,'$1"$2"$3').replace(/'([^'\\]*(?:\\.[^'\\]*)*)'/g,'"$1"').replace(/,(\s*[}\]])/g,'$1');
      return JSON.parse(fixed);
    }catch(_e2){return t.replace(/^['"\x60]|['"\x60]$/g,'');}
  }
};
const __kdMeSplitArgs=(s)=>{
  const parts=[];let d=0,q=null,esc=false,cur='';
  for(let i=0;i<s.length;i++){
    const c=s[i];
    if(q){cur+=c;if(esc)esc=false;else if(c==='\\')esc=true;else if(c===q)q=null;continue;}
    if(c==='"'||c==="'"||c==='\x60'){q=c;cur+=c;}
    else if(c==='('||c==='['||c==='{'){d++;cur+=c;}
    else if(c===')'||c===']'||c==='}'){d--;cur+=c;}
    else if(c===','&&d===0){parts.push(cur);cur='';}
    else cur+=c;
  }
  if(cur.trim())parts.push(cur);
  return parts;
};
const __kdMeScanParen=(s,start)=>{
  let d=0,q=null,esc=false;
  for(let i=start;i<s.length;i++){
    const c=s[i];
    if(q){if(esc)esc=false;else if(c==='\\')esc=true;else if(c===q)q=null;continue;}
    if(c==='"'||c==="'"||c==='\x60')q=c;
    else if(c==='('||c==='['||c==='{')d++;
    else if(c===')'||c===']'||c==='}'){d--;if(d===0)return i;}
  }
  return start;
};
const __kdMeParsePatch=(block)=>{
  const pm=/<\s*(?:JSONPatch|json_patch)\b[^>]*>([\s\S]*?)<\/\s*(?:JSONPatch|json_patch)\s*>/i.exec(block);
  let body=pm?pm[1].trim():block.trim();
  const fence='\x60\x60\x60';
  if(body.startsWith(fence)){const nl=body.indexOf('\n');body=nl>=0?body.slice(nl+1):body.slice(3);const e=body.lastIndexOf(fence);body=(e>=0?body.slice(0,e):body).trim();}
  if(!body.startsWith('[')||!body.endsWith(']'))return null;
  const arr=__kdMeParseLit(body);
  if(!Array.isArray(arr))return null;
  const cmds=[];
  for(let i=0;i<arr.length;i++){
    const it=arr[i];if(!__kdMeIsObj(it))continue;
    const op=String(it.op||'').trim().toLowerCase();
    const rawP=(op==='move'||op==='copy')?(it.to!=null?it.to:(it.path!=null?it.path:'')):(it.path!=null?it.path:(it.from!=null?it.from:''));
    const segs=__kdMePtrSegs(rawP);if(!segs.length)continue;
    const path=segs.join('.');
    if(op==='replace'||op==='set')cmds.push({op:'set',path,segments:segs,oldValue:null,newValue:it.value,reason:'更新'});
    else if(op==='add'||op==='insert')cmds.push({op:'insert',path,segments:segs,oldValue:null,newValue:it.value,reason:'更新'});
    else if(op==='delta'||op==='addvar')cmds.push({op:'delta',path,segments:segs,oldValue:null,newValue:it.value,reason:'更新'});
    else if(op==='remove')cmds.push({op:'remove',path,segments:segs,oldValue:null,newValue:null,reason:'更新'});
    else if(op==='move'||op==='copy'){const fs=__kdMePtrSegs(it.from||'');if(fs.length)cmds.push({op,path,segments:segs,from:fs.join('.'),fromSegments:fs,oldValue:null,newValue:null,reason:'更新'});}
    else if(op==='test')cmds.push({op:'test',path,segments:segs,oldValue:null,newValue:it.value,reason:'更新'});
  }
  return cmds.length?cmds:null;
};
const __kdMeParseBlockCmds=(block)=>{
  const jp=__kdMeParsePatch(block);
  if(jp)return jp;
  const masked=block.replace(/<\s*(think|thinking|reasoning|analysis|analyze)\b[^>]*>[\s\S]*?<\/\s*\1\s*>/gi,(m)=>' '.repeat(m.length));
  const cmds=[],re=/^(?:_\s*\.|\.|_)\s*(set|assign|insert|add|remove|unset|delete)\s*\(/;
  let i=0;
  while(i<masked.length){
    const ch=masked[i];
    if(ch==='/'&&masked[i+1]==='/'){const nl=masked.indexOf('\n',i+2);i=nl<0?masked.length:nl+1;continue;}
    if(ch==='/'&&masked[i+1]==='*'){const e=masked.indexOf('*/',i+2);i=e<0?masked.length:e+2;continue;}
    if((ch==='_'&&!(i>0&&/[\w$]/.test(masked[i-1])))||ch==='.'){
      const hit=re.exec(masked.slice(i));
      if(hit){
        const name=hit[1],open=i+hit[0].length-1,close=__kdMeScanParen(masked,open);
        if(close>open){
          let end=close+1;
          while(end<masked.length&&masked[end]!==';'&&masked[end]!=='\n'&&masked[end]!=='\r')end++;
          let reason='';
          if(masked[end]===';'){
            let k=end+1;while(k<masked.length&&(masked[k]===' '||masked[k]==='\t'))k++;
            if(masked[k]==='/'&&masked[k+1]==='/'){const nl=masked.indexOf('\n',k);reason=masked.slice(k+2,nl<0?masked.length:nl).trim();end=nl<0?masked.length:nl;}
          }
          const parts=__kdMeSplitArgs(masked.slice(open+1,close));
          if(parts.length>=1){
            const p0=__kdMeParseLit(parts[0]);
            const pStr=String(p0==null?'':p0).trim();
            if(name==='remove'||name==='unset'||name==='delete'){
              if(pStr)cmds.push(parts.length>=2?{op:'removeItem',path:pStr,oldValue:null,newValue:__kdMeParseLit(parts[1]),reason}:{op:'remove',path:pStr,oldValue:null,newValue:null,reason});
            }else if(name==='add'&&parts.length===2&&pStr){
              cmds.push({op:'delta',path:pStr,oldValue:null,newValue:__kdMeParseLit(parts[1]),reason});
            }else if((name==='assign'||name==='insert')&&parts.length>=2){
              if(parts.length>=3){const sub=String(__kdMeParseLit(parts[1])??'').trim();const fp=pStr?(sub?pStr+'.'+sub:pStr):sub;if(fp)cmds.push({op:'insert',path:fp,oldValue:null,newValue:__kdMeParseLit(parts[2]),reason});}
              else cmds.push({op:'assign',path:pStr,oldValue:null,newValue:__kdMeParseLit(parts[1]),reason});
            }else if(name==='set'&&parts.length>=2&&pStr){
              const ov=parts.length>=3?__kdMeParseLit(parts[1]):null;
              const nv=parts.length>=3?__kdMeParseLit(parts[2]):__kdMeParseLit(parts[1]);
              cmds.push({op:'set',path:pStr,oldValue:ov,newValue:nv,reason});
            }
          }
          i=end+1;continue;
        }
      }
    }
    i++;
  }
  return cmds;
};
const __kdMeExtractCmds=(text)=>{
  const masked=String(text==null?'':text).replace(/<\s*(think|thinking|reasoning)\b[^>]*>[\s\S]*?<\/\s*\1\s*>/gi,(m)=>' '.repeat(m.length));
  const bre=/<\s*(UpdateVariable|VariableUpdate|Update)\b[^>]*>([\s\S]*?)<\/\s*\1\s*>/gi;
  const cmds=[];let found=false,m;
  while((m=bre.exec(masked))!==null){found=true;const sub=__kdMeParseBlockCmds(m[2]);for(let j=0;j<sub.length;j++)cmds.push(sub[j]);}
  if(!found)return __kdMeParseBlockCmds(masked);
  return cmds;
};
const __kdMeApplyCmds=(mvu,cmds,onVar)=>{
  const hasTest=cmds.some((c)=>c.op==='test');
  const bStat=hasTest?__kdMeClone(mvu.stat_data):null,bDisp=hasTest?__kdMeClone(mvu.display_data):null;
  const emitVar=(p,ov,nv)=>{if(typeof onVar==='function')try{onVar(mvu.stat_data,p,ov,nv);}catch(_e){}};
  for(let ci=0;ci<cmds.length;ci++){
    const c=cmds[ci];
    const segs=Array.isArray(c.segments)&&c.segments.length?c.segments:__kdMeParsePath(c.path||'');
    const fSegs=Array.isArray(c.fromSegments)&&c.fromSegments.length?c.fromSegments:(c.from?__kdMeParsePath(c.from):[]);
    const lp=c.path||segs.join('.');
    if(c.op==='test'){
      const cur=__kdMeSegGet(mvu.stat_data,segs);
      if(cur===undefined||!__kdMeEq(__kdMeUnwrap(cur),c.newValue)){if(bStat)mvu.stat_data=bStat;if(bDisp)mvu.display_data=bDisp;return false;}
      continue;
    }
    if(c.op==='copy'){
      const fv=__kdMeSegGet(mvu.stat_data,fSegs);
      if(fv!==undefined){const cl=__kdMeClone(fv);const ov=__kdMeSegGet(mvu.stat_data,segs);__kdMeSegSet(mvu.stat_data,segs,cl);__kdMeSegSet(mvu.display_data,segs,__kdMeClone(cl));emitVar(lp,ov,cl);}
      continue;
    }
    if(c.op==='move'){
      const fv=__kdMeSegGet(mvu.stat_data,fSegs);
      if(fv!==undefined){const cl=__kdMeClone(fv);__kdMeSegSet(mvu.stat_data,segs,cl);__kdMeSegSet(mvu.display_data,segs,String(__kdMeUnwrap(cl))+'->'+String(__kdMeUnwrap(cl))+'('+(c.reason||'')+')');__kdMeSegDel(mvu.stat_data,fSegs);emitVar(lp,undefined,cl);}
      continue;
    }
    if(c.op==='remove'){
      const ov=__kdMeSegGet(mvu.stat_data,segs);__kdMeSegDel(mvu.stat_data,segs);__kdMeSegSet(mvu.display_data,segs,'->null('+(c.reason||'')+')');emitVar(lp,ov,undefined);
      continue;
    }
    if(c.op==='removeItem'){
      const raw=__kdMeSegGet(mvu.stat_data,segs),it=c.newValue;
      const t=(__kdMeIsVwd(raw)&&Array.isArray(raw[0]))?raw[0]:raw;
      if(Array.isArray(t)){
        const idx=(typeof it==='number'&&Number.isInteger(it)&&it>=0&&it<t.length)?it:t.findIndex((x)=>__kdMeEq(x,it));
        if(idx>=0){const bef=__kdMeClone(t);t.splice(idx,1);__kdMeSegSet(mvu.display_data,segs,JSON.stringify(bef)+'->'+JSON.stringify(t)+'('+(c.reason||'')+')');emitVar(lp,bef,__kdMeClone(t));}
      }else if(__kdMeIsObj(t)){
        const ks=String(it);if(!__kdMeForbid.has(ks)&&Object.prototype.hasOwnProperty.call(t,ks)){const pv=t[ks];delete t[ks];__kdMeSegSet(mvu.display_data,segs.concat([ks]),'->null('+(c.reason||'')+')');emitVar(lp+'.'+ks,pv,undefined);}
      }
      continue;
    }
    if(c.op==='delta'){
      const d=Number(c.newValue);if(!Number.isFinite(d))continue;
      const raw=__kdMeSegGet(mvu.stat_data,segs),ov=__kdMeUnwrap(raw),base=typeof ov==='number'?ov:Number(ov??0);
      if(Number.isFinite(base)){const nv=parseFloat((base+d).toPrecision(12));__kdMeSegSet(mvu.stat_data,segs,__kdMeIsVwd(raw)?[nv,c.reason||raw[1]]:nv);__kdMeSegSet(mvu.display_data,segs,String(base)+'->'+String(nv)+'('+(c.reason||'')+')');emitVar(lp,base,nv);}
      continue;
    }
    if(c.op==='insert'){
      if(!segs.length)continue;
      const last=segs[segs.length-1],pSegs=segs.slice(0,-1),rawPar=pSegs.length?__kdMeSegGet(mvu.stat_data,pSegs):mvu.stat_data;
      const par=(__kdMeIsVwd(rawPar)&&Array.isArray(rawPar[0]))?rawPar[0]:rawPar;
      if(Array.isArray(par)&&(last==='-'||/^\d+$/.test(last))){
        const bef=__kdMeClone(par);
        if(last==='-')par.push(c.newValue);else par.splice(Math.min(Number(last),par.length),0,c.newValue);
        __kdMeSegSet(mvu.display_data,pSegs,JSON.stringify(bef)+'->'+JSON.stringify(par)+'('+(c.reason||'')+')');emitVar(pSegs.join('.'),bef,__kdMeClone(par));
        continue;
      }
      if(last==='-'&&(par===undefined||par===null)){
        const nx=[c.newValue];__kdMeSegSet(mvu.stat_data,pSegs,nx);__kdMeSegSet(mvu.display_data,pSegs,'[]->'+JSON.stringify(nx)+'('+(c.reason||'')+')');emitVar(pSegs.join('.'),[],nx);
        continue;
      }
    }
    if(c.op==='assign'){
      const rawEx=segs.length?__kdMeSegGet(mvu.stat_data,segs):mvu.stat_data;
      const ex=(__kdMeIsVwd(rawEx)&&Array.isArray(rawEx[0]))?rawEx[0]:rawEx;
      if(Array.isArray(ex)){const bef=__kdMeClone(ex);ex.push(c.newValue);__kdMeSegSet(mvu.display_data,segs,JSON.stringify(bef)+'->'+JSON.stringify(ex)+'('+(c.reason||'')+')');emitVar(lp,bef,__kdMeClone(ex));continue;}
      if(__kdMeIsObj(ex)&&__kdMeIsObj(c.newValue)){Object.assign(ex,__kdMeClone(c.newValue));emitVar(lp,ex,c.newValue);continue;}
      if(ex===undefined||ex===null){const nx=__kdMeIsObj(c.newValue)?__kdMeClone(c.newValue):[c.newValue];__kdMeSegSet(mvu.stat_data,segs,nx);emitVar(lp,undefined,nx);continue;}
      continue;
    }
    const rawOld=__kdMeSegGet(mvu.stat_data,segs),oldVal=__kdMeUnwrap(rawOld);
    __kdMeSegSet(mvu.stat_data,segs,__kdMeIsVwd(rawOld)?[c.newValue,c.reason||rawOld[1]]:c.newValue);
    __kdMeSegSet(mvu.display_data,segs,String(oldVal??c.oldValue??'')+'->'+String(c.newValue)+'('+(c.reason||'')+')');
    emitVar(lp,oldVal,c.newValue);
  }
  return true;
};
const __kdMeEvents=Object.freeze({
  VARIABLE_INITIALIZED:'mag_variable_initialized',
  VARIABLE_UPDATE_STARTED:'mag_variable_update_started',
  COMMAND_PARSED:'mag_command_parsed',
  VARIABLE_UPDATE_ENDED:'mag_variable_update_ended',
  BEFORE_MESSAGE_UPDATE:'mag_before_message_update',
  SINGLE_VARIABLE_UPDATED:'mag_variable_updated',
});
const __kdMeNormMvu=(raw,fb)=>{
  const src=__kdMeIsObj(raw)?raw:{};
  const st=__kdMeIsObj(src.stat_data)?__kdMeClone(src.stat_data):(fb?__kdMeClone(fb.stat_data||{}):{});
  const dp=__kdMeIsObj(src.display_data)?__kdMeClone(src.display_data):(fb?__kdMeClone(fb.display_data||st):__kdMeClone(st));
  const dl=__kdMeIsObj(src.delta_data)?__kdMeClone(src.delta_data):(fb?__kdMeClone(fb.delta_data||{}):{});
  const sc=__kdMeIsObj(src.schema)?__kdMeClone(src.schema):(fb&&__kdMeIsObj(fb.schema)?__kdMeClone(fb.schema):{type:'object',properties:{}});
  const bk=__kdMeIsObj(src.initialized_lorebooks)?__kdMeClone(src.initialized_lorebooks):(fb&&__kdMeIsObj(fb.initialized_lorebooks)?__kdMeClone(fb.initialized_lorebooks):{});
  return {stat_data:st,display_data:dp,delta_data:dl,schema:sc,initialized_lorebooks:bk};
};
const __kdMeGetVar=(mvuData,path,opts)=>{
  const o=opts&&typeof opts==='object'?opts:{};
  const cat=o.category||'stat';
  const d=__kdMeNormMvu(mvuData);
  const b=cat==='display'?d.display_data:(cat==='delta'?d.delta_data:d.stat_data);
  const v=__kdMeSegGet(b,__kdMeParsePath(path));
  if(v===undefined)return o.default_value;
  return cat==='stat'&&__kdMeIsVwd(v)?v[0]:v;
};
const __kdMeSetVar=(mvuData,path,newValue,opts,emit)=>{
  if(!mvuData||typeof mvuData!=='object'||!path)return Promise.resolve(false);
  const o=opts&&typeof opts==='object'?opts:{};
  const reason=o.reason||'';
  if(!__kdMeIsObj(mvuData.stat_data))mvuData.stat_data={};
  if(!__kdMeIsObj(mvuData.display_data))mvuData.display_data={};
  if(!__kdMeIsObj(mvuData.delta_data))mvuData.delta_data={};
  const segs=__kdMeParsePath(path);
  const cur=__kdMeSegGet(mvuData.stat_data,segs);
  const isVwd=__kdMeIsVwd(cur);
  const ov=isVwd?cur[0]:cur;
  __kdMeSegSet(mvuData.stat_data,segs,isVwd?[newValue,reason||cur[1]]:newValue);
  const ds=String(ov==null?'':ov)+'->'+String(newValue)+'('+reason+')';
  __kdMeSegSet(mvuData.display_data,segs,ds);
  __kdMeSegSet(mvuData.delta_data,segs,ds);
  if(o.is_recursive&&typeof emit==='function'){return Promise.resolve(emit(__kdMeEvents.SINGLE_VARIABLE_UPDATED,[mvuData.stat_data,path,ov,newValue])).then(()=>true);}
  return Promise.resolve(true);
};
const __kdMeGetRecord=(mvuData,path)=>{
  const d=__kdMeNormMvu(mvuData);
  if(path==='stat')return d.stat_data;
  if(path==='display')return d.display_data;
  if(path==='delta')return d.delta_data;
  const hit=__kdMeSegGet(d.stat_data,__kdMeParsePath(path));
  return __kdMeIsObj(hit)?hit:undefined;
};
const __kdMeParseMsg=(text,oldData,getBase,fireAsync,fireSync)=>{
  return Promise.resolve().then(async ()=>{
    const raw=String(text==null?'':text);
    const base=oldData&&typeof oldData==='object'?__kdMeNormMvu(oldData):getBase();
    const before=__kdMeClone(base);
    const next=__kdMeClone(base);
    const cmds=__kdMeExtractCmds(raw);
    await fireAsync(__kdMeEvents.VARIABLE_UPDATE_STARTED,[next,false]);
    await fireAsync(__kdMeEvents.COMMAND_PARSED,[next,cmds,raw]);
    if(!cmds.length)return undefined;
    __kdMeApplyCmds(next,cmds,(sd,p,ov,nv)=>{fireSync(__kdMeEvents.SINGLE_VARIABLE_UPDATED,[sd,p,ov,nv]);});
    if(__kdMeSchemas.length>0||__kdMeHasConstraints(next.schema)){
      next.stat_data=__kdMeApplySchemas(next.stat_data,before.stat_data,next.schema);
    }
    next.delta_data=__kdMeDelta(before.stat_data,next.stat_data,next.display_data);
    await fireAsync(__kdMeEvents.VARIABLE_UPDATE_ENDED,[next,before]);
    return next;
  });
};
return {__kdMeEvents,__kdMeNormMvu,__kdMeGetVar,__kdMeSetVar,__kdMeGetRecord,__kdMeParseMsg,__kdMeDelta};
})();
`;

/** 沙箱与 th-runtime 共用的 MVU Schema 注册、模板播种、extensible:false 守卫与 Zod 校验/强转引擎 */
export const MVU_SCHEMA_ENGINE_JS: string = String.raw`
const {__kdMeSchemas,registerMvuSchema,__kdMeApplyTpl,__kdMeHasConstraints,__kdMeApplySchemas}=(()=>{
const __kdMsForbid=new Set(['__proto__','constructor','prototype']);
const __kdMsIsObj=(v)=>{
  if(v===null||typeof v!=='object'||Array.isArray(v))return false;
  const p=Object.getPrototypeOf(v);
  return p===null||(Object.prototype.toString.call(v)==='[object Object]'&&Object.getPrototypeOf(p)===null);
};
const __kdMsClone=(v)=>{try{return JSON.parse(JSON.stringify(v));}catch(_e){return v;}};
const __kdMeSchemas=[];
const registerMvuSchema=function(schema){if(schema&&typeof schema==='object'&&__kdMeSchemas.indexOf(schema)<0)__kdMeSchemas.push(schema);return schema;};
const __kdMeApplyTpl=(val,tpl)=>{
  if(tpl===undefined)return val;
  if(__kdMsIsObj(val)&&__kdMsIsObj(tpl)){
    const out=__kdMsClone(tpl);
    for(const k of Object.keys(val)){
      if(__kdMsForbid.has(k))continue;
      out[k]=__kdMsIsObj(val[k])&&__kdMsIsObj(out[k])?__kdMeApplyTpl(val[k],out[k]):__kdMsClone(val[k]);
    }
    return out;
  }
  if(Array.isArray(val)&&Array.isArray(tpl))return __kdMsClone(val).concat(__kdMsClone(tpl));
  return val;
};
const __kdMePreZod=(val,schema,prevVal)=>{
  if(!schema||typeof schema!=='object')return val;
  const def=schema._def||{},shape=schema.shape||def.shape,meta=def.meta||{};
  const tpl=meta.template,closed=def.strict===true||def.extensible===false||meta.extensible===false;
  if((def.kind==='object'||shape)&&__kdMsIsObj(val)){
    const pv=__kdMsIsObj(prevVal)?prevVal:null,out={};
    for(const k of Object.keys(val)){
      if(__kdMsForbid.has(k))continue;
      const sub=shape&&shape[k];
      if(!sub&&closed)continue;
      let nv=val[k];
      if(!sub&&tpl!==undefined&&(!pv||!(k in pv)))nv=__kdMeApplyTpl(nv,tpl);
      out[k]=sub?__kdMePreZod(nv,sub,pv?pv[k]:undefined):nv;
    }
    return out;
  }
  if(def.kind==='record'&&__kdMsIsObj(val)){
    const pv=__kdMsIsObj(prevVal)?prevVal:null,vs=def.val||def.key,out={};
    for(const k of Object.keys(val)){
      if(__kdMsForbid.has(k))continue;
      let nv=val[k];
      if(tpl!==undefined&&(!pv||!(k in pv)))nv=__kdMeApplyTpl(nv,tpl);
      out[k]=vs?__kdMePreZod(nv,vs,pv?pv[k]:undefined):nv;
    }
    return out;
  }
  if(def.kind==='array'&&Array.isArray(val)){
    const pa=Array.isArray(prevVal)?prevVal:[];
    return val.map((it,idx)=>{const nv=(tpl!==undefined&&idx>=pa.length)?__kdMeApplyTpl(it,tpl):it;return def.item?__kdMePreZod(nv,def.item,pa[idx]):nv;});
  }
  return val;
};
const __kdMeEnforceObj=(val,sch,prevVal)=>{
  if(!sch||typeof sch!=='object')return val;
  if(sch.type==='object'&&__kdMsIsObj(val)){
    const pv=__kdMsIsObj(prevVal)?prevVal:null,props=sch.properties||{},out={};
    for(const k of Object.keys(val)){
      if(__kdMsForbid.has(k))continue;
      const ps=props[k];
      if(!ps&&sch.extensible===false)continue;
      let nv=val[k];
      if(!ps&&sch.template!==undefined&&(!pv||!(k in pv)))nv=__kdMeApplyTpl(nv,sch.template);
      out[k]=ps?__kdMeEnforceObj(nv,ps,pv?pv[k]:undefined):nv;
    }
    return out;
  }
  if(sch.type==='array'&&Array.isArray(val)){
    const pa=Array.isArray(prevVal)?prevVal:[];
    return val.map((it,idx)=>{const nv=(sch.template!==undefined&&idx>=pa.length)?__kdMeApplyTpl(it,sch.template):it;return sch.elementType?__kdMeEnforceObj(nv,sch.elementType,pa[idx]):nv;});
  }
  return val;
};
const __kdMeHasConstraints=(sch)=>{
  if(!sch||typeof sch!=='object')return false;
  if(sch.type==='object'){
    if(sch.extensible===false||sch.template!==undefined)return true;
    const p=sch.properties||{};
    for(const k of Object.keys(p))if(__kdMeHasConstraints(p[k]))return true;
    return false;
  }
  if(sch.type==='array')return sch.template!==undefined||__kdMeHasConstraints(sch.elementType);
  return false;
};
const __kdMeApplySchemas=(bareStat,prevBare,docSchema)=>{
  let cur=__kdMsIsObj(bareStat)?__kdMsClone(bareStat):{};
  if(__kdMeHasConstraints(docSchema))cur=__kdMeEnforceObj(cur,docSchema,prevBare);
  for(let i=0;i<__kdMeSchemas.length;i++){
    const s=__kdMeSchemas[i];if(!s||typeof s!=='object')continue;
    if(s.type==='object'&&__kdMsIsObj(s.properties)){cur=__kdMeEnforceObj(cur,s,prevBare);continue;}
    const prep=__kdMePreZod(cur,s,prevBare);
    if(typeof s.safeParse==='function'){
      const r=s.safeParse(prep);
      if(r&&r.success&&__kdMsIsObj(r.data)){cur=r.data;continue;}
    }else if(typeof s.parse==='function'){
      try{const p=s.parse(prep);if(__kdMsIsObj(p)){cur=p;continue;}}catch(_e){}
    }
    const def=s._def||{},shape=s.shape||def.shape;
    if(!shape){cur=prep;continue;}
    const allow=def.extensible===true||(def.meta&&def.meta.extensible===true),out={};
    for(const k of Object.keys(prep)){
      if(__kdMsForbid.has(k))continue;
      const sub=shape[k];
      if(!sub){if(allow)out[k]=prep[k];continue;}
      if(typeof sub.safeParse==='function'){
        const r=sub.safeParse(prep[k]);
        out[k]=r&&r.success?r.data:(__kdMsIsObj(prevBare)&&k in prevBare?__kdMsClone(prevBare[k]):prep[k]);
      }else out[k]=prep[k];
    }
    for(const k of Object.keys(shape)){
      if(!(k in out)&&shape[k]&&shape[k]._def&&shape[k]._def.hasDefault&&typeof shape[k].safeParse==='function'){
        const r=shape[k].safeParse(undefined);if(r&&r.success)out[k]=r.data;
      }
    }
    cur=out;
  }
  return cur;
};
return {__kdMeSchemas,registerMvuSchema,__kdMeApplyTpl,__kdMeHasConstraints,__kdMeApplySchemas};
})();
`;
