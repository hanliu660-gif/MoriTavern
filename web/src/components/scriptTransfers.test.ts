// @vitest-environment happy-dom
import { expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../store';
import { importScripts, exportScripts } from './scriptTransfers';
import * as files from '../exportFile';

it('合成脚本只生成草稿，正则去重后才写入全局库，从别的角色档案进入不写入', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  const load = vi.spyOn(store, 'ensureRegexScriptsLoaded').mockResolvedValue();
  const save = vi.spyOn(store, 'saveRegexScripts').mockResolvedValue({ count: 1, skipped: 0 });
  const draft = await importScripts([{ type:'script',name:'草稿',content:'示例' }], false, store);
  expect(draft.nodes).toMatchObject([{name:'草稿',content:'示例'}]);
  const regex = {scriptName:'海风',findRegex:'夏',replaceString:'秋'};
  expect((await importScripts([regex],true,store)).kind).toBe('err');
  expect(load).not.toHaveBeenCalled();
  expect(save).not.toHaveBeenCalled();
  const inserted = await importScripts([regex,regex],false,store);
  expect(inserted.kind).toBe('ok');
  expect(inserted.nodes).toBeUndefined();
  expect(save).toHaveBeenCalledExactlyOnceWith([regex]);
});

it('文件导出不改原始树，普通保存保留脚本，按钮模式不含可执行正文', async () => {
  const save = vi.spyOn(files,'saveExportFile').mockResolvedValue({saved:false, fileName:'',locationLabel:'', via:'browser'});
  const tree = [{type:'script' as const, id:'a', name:'外观', enabled:true, content:'示例正文', info:'示例说明', data:{n:1}}];
  try {
    await exportScripts(tree,'global',true);
    await exportScripts(tree,'global',false);
    expect(String(save.mock.calls[0][1])).not.toContain('示例正文');
    expect(String(save.mock.calls[0][1])).not.toContain('示例说明');
    expect(String(save.mock.calls[1][1])).toContain('示例正文');
    expect(tree[0].content).toBe('示例正文');
  } finally { save.mockRestore(); }
});
