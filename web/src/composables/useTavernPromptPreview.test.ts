import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

import { useTavernPromptPreview } from './useTavernPromptPreview';
import { useAppStore } from '../store';
import * as api from '../api';

// 只桩掉预览请求,其余 api 原样(store 门面引用众多,不能整体替身)
vi.spyOn(api, 'getPromptPreview').mockResolvedValue({ ok: true, note: '', layers: [], warnings: [] });

describe('酒馆提示词预览', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.mocked(api.getPromptPreview).mockReset();
  });

  it('预览仅使用当前会话和角色，切换后旧结果不会覆盖新预览', async () => {
    const store = useAppStore();
    store.currentCharacterId = 'first';
    store.currentSessionId = 'one';
    const editor = useTavernPromptPreview();
    let complete!: (value: api.PromptPreview) => void;
    vi.mocked(api.getPromptPreview).mockReturnValueOnce(new Promise(resolve => { complete = resolve; }));
    const first = editor.loadPromptPreview();
    expect(api.getPromptPreview).toHaveBeenCalledWith('one', 'first');
    store.currentCharacterId = 'second';
    store.currentSessionId = 'two';
    const preview = { ok: true, note: '最新', layers: [], warnings: [] };
    vi.mocked(api.getPromptPreview).mockResolvedValueOnce(preview);
    await editor.loadPromptPreview();
    expect(api.getPromptPreview).toHaveBeenLastCalledWith('two', 'second');
    complete({ ...preview, note: '旧版' });
    await first;
    expect(editor.promptPreview.value?.note).toBe('最新');
    expect(editor.previewLoading.value).toBe(false);
  });

  it('切换会话后，晚到的旧预览错误不会写入当前会话', async () => {
    const store = useAppStore();
    store.currentSessionId = 'one';
    const editor = useTavernPromptPreview();
    vi.mocked(api.getPromptPreview).mockRejectedValueOnce(new Error('旧请求失败'));
    const pending = editor.loadPromptPreview();
    store.currentSessionId = 'two';
    await pending;
    expect(editor.previewError.value).toBe('');
  });
});
