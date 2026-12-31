// 卡片沙箱与独立脚本面板共用这段注册逻辑。各自提供 send，按钮状态只保留在当前脚本宿主内。
export const SCRIPT_BUTTONS_JS = `
const __kdScriptBtnMap=new Map();
const __kdMakeBtnEvent=function(sid,name){
  const s=typeof sid==='string'&&sid&&sid!=='kedai-script'?sid+'_':'';
  return 'script_button_'+s+String(name??'');
};
const __kdGetBtnsFor=function(sid){
  const list=__kdScriptBtnMap.get(sid)||[];
  return list.map(function(b){return {name:b.name,visible:b.visible!==false};});
};
const __kdAppendBtnsFor=function(sid,param1,param2){
  const arr=Array.isArray(param1)?param1:(Array.isArray(param2)?param2:[]);
  let list=__kdScriptBtnMap.get(sid);
  if(!list){list=[];__kdScriptBtnMap.set(sid,list);}
  const added=[];
  for(let i=0;i<arr.length;i++){
    const it=arr[i];if(!it||typeof it!=='object')continue;
    const name=typeof it.name==='string'?it.name.trim():'';if(!name)continue;
    if(list.some(function(b){return b.name===name;}))continue;
    const entry=sid&&sid!=='kedai-script'?{name:name,visible:it.visible!==false,scriptId:sid}:{name:name,visible:it.visible!==false};
    list.push(entry);added.push(entry);
  }
  if(added.length>0)send('script-buttons',{op:'append',buttons:added});
  return __kdGetBtnsFor(sid);
};
const __kdReplaceBtnsFor=function(sid,param1,param2){
  const arr=Array.isArray(param1)?param1:(Array.isArray(param2)?param2:[]);
  const list=[];
  for(let i=0;i<arr.length;i++){
    const it=arr[i];if(!it||typeof it!=='object')continue;
    const name=typeof it.name==='string'?it.name.trim():'';if(!name)continue;
    list.push(sid&&sid!=='kedai-script'?{name:name,visible:it.visible!==false,scriptId:sid}:{name:name,visible:it.visible!==false});
  }
  __kdScriptBtnMap.set(sid,list);
  send('script-buttons',{op:'replace',buttons:list});
  return __kdGetBtnsFor(sid);
};`;
