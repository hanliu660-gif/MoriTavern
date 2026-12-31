// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../store';
import MemoryModal from './MemoryModal.vue';
import MemoryRules from './MemoryRules.vue';

const { confirm } = vi.hoisted(() => ({ confirm: vi.fn() }));
vi.mock('../composables/useFeedback', async (original) => ({
  ...await original<typeof import('../composables/useFeedback')>(),
  askConfirm: confirm,
}));
enableAutoUnmount(afterEach);
beforeEach(() => {
  setActivePinia(createPinia());
  vi.spyOn(useAppStore(), 'loadWorldBooks').mockResolvedValue();
  confirm.mockReset();
});
afterEach(() => { vi.restoreAllMocks(); });

describe('记忆与压缩 → 规则设置', () => {
  it('无需角色或会话可直接打开，全局规则保存只提交改动，后台更新的其他项不覆盖', async () => {
    const store = useAppStore();
    const save = vi.spyOn(store, 'queueSettingsSave').mockImplementation(async () => {
      store.compactionMode = 'auto';
      store.memoryInjectLimit = 17;
      store.compactionKeepRecent = 12;
    });
    const w = mount(MemoryModal);
    await flushPromises();
    expect(w.get('[role=tab][aria-selected=true]').text()).toBe('规则设置');
    expect(w.findAll('[role=dialog]')).toHaveLength(1);
    expect(w.find('#compression-threshold').exists()).toBe(false);
    expect(w.find('#compactionKeepRecent').exists()).toBe(false);
    expect(w.text()).toContain('原文可恢复');
    await w.get('#compression-mode').setValue('auto');
    expect(w.get('output').text()).toBe('80%');
    await w.get('#memoryInjectLimit').setValue('17');
    await w.get('.keep-options button:nth-child(2)').trigger('click');
    store.maxTokens = 3456;
    store.memoryMaxEntries = 107;
    await flushPromises();
    expect(w.get<HTMLInputElement>('#memoryMaxEntries').element.value).toBe('107');
    await w.get('button.primary').trigger('click');
    await flushPromises();
    expect(save).toHaveBeenCalledExactlyOnceWith({ compaction_mode: 'auto', memory_inject_limit: 17, compaction_keep_recent: 12 });
    expect(w.get('[role=status]').text()).toContain('已保存规则');
  });

  it('整数和范围校验覆盖隐藏项，生成中或设置读取失败不保存，保存失败可重试', async () => {
    const store = useAppStore();
    const save = vi.spyOn(store, 'queueSettingsSave').mockRejectedValueOnce(new Error('未写入')).mockResolvedValueOnce();
    const w = mount(MemoryRules);
    const button = w.get<HTMLButtonElement>('button.primary');
    await w.get('#compression-mode').setValue('manual');
    await w.get('#compactionKeepRecent').setValue('1');
    await w.get('#compression-mode').setValue('off');
    expect(button.element.disabled).toBe(true);
    await w.get('#compactionKeepRecent').setValue('4');
    for (const [key, bad, good] of [
      ['compactionSnipBytes', '1048577', '8192'], ['memoryInjectLimit', '3.2', '8'],
      ['memoryInjectCharBudget', '', '2000'], ['memoryMaxEntries', '-1', '99'],
    ]) {
      const field = w.get('#' + key);
      await field.setValue(bad);
      expect(button.element.disabled).toBe(true);
      await field.setValue(good);
    }
    store.generating = true;
    await w.trigger('submit');
    expect(button.element.disabled).toBe(true);
    store.generating = false;
    store.settingsError = '读取错误';
    await w.trigger('submit');
    expect(save).not.toHaveBeenCalled();
    store.settingsError = '';
    await flushPromises();
    await button.trigger('click');
    await flushPromises();
    expect(w.get('[role=status]').text()).toContain('保存失败');
    expect(w.get<HTMLInputElement>('#memoryMaxEntries').element.value).toBe('99');
    await button.trigger('click');
    expect(save).toHaveBeenCalledTimes(2);
    expect(save).toHaveBeenLastCalledWith({ memory_max_entries: 99 });
  });

  it('只列出启用的角色和全局目标，读取失败时阻止新开全局归档，允许关闭原有授权', async () => {
    const store = useAppStore();
    store.currentCharacterId = 'a';
    store.worldBooks = [
      { name: '角色资料', character_id: 'a', enabled: true },
      { name: '共同资料', character_id: null, enabled: true },
      { name: '其他角色', character_id: 'b', enabled: true },
      { name: '已停用的书', character_id: null, enabled: false },
    ].map(book => ({ ...book, id: book.name, created_at: '', entry_count: 0, source: 'upload' }));
    vi.mocked(store.loadWorldBooks).mockRejectedValueOnce(new Error('暂不可用'));
    const w = mount(MemoryRules);
    await flushPromises();
    const global = w.get<HTMLInputElement>('[title="归档写入全局世界书"] input');
    expect(global.element.disabled).toBe(true);
    expect(w.text()).toContain('读取失败');
    await w.get('button.ghost').trigger('click');
    await flushPromises();
    expect(global.element.disabled).toBe(false);
    expect(w.text()).toContain('角色资料');
    expect(w.text()).toContain('共同资料');
    expect(w.text()).not.toMatch(/已停用的书|其他角色/);
    await global.setValue(true);
    store.worldBooksError = '离线';
    await flushPromises();
    expect(w.get<HTMLButtonElement>('button.primary').element.disabled).toBe(true);
    expect(global.element.disabled).toBe(false);
    await global.setValue(false);
    expect(global.element.disabled).toBe(true);
    store.worldbookSyncGlobalEnabled = true;
    await flushPromises();
    await global.setValue(false);
    expect(w.get<HTMLButtonElement>('button.primary').element.disabled).toBe(false);
  });

  it('切页和关闭保护草稿，保存中禁止离开，保存期间的新输入仍然保留', async () => {
    const store = useAppStore();
    store.memoryOpen = true;
    let release!: () => void;
    vi.spyOn(store, 'queueSettingsSave').mockImplementation(() => new Promise<void>((resolve) => {
      release = () => { store.memoryInjectLimit = 10; resolve(); };
    }));
    const w = mount(MemoryModal);
    const input = w.get<HTMLInputElement>('#memoryInjectLimit');
    await input.setValue('10');
    confirm.mockResolvedValue(false);
    await w.get('#memory-tab-entries').trigger('click');
    await w.get('[aria-label="关闭"]').trigger('click');
    expect(confirm).toHaveBeenCalledTimes(2);
    expect(input.element.value).toBe('10');
    await w.get('button.primary').trigger('click');
    await w.get('#memory-tab-entries').trigger('click');
    await w.get('[aria-label="关闭"]').trigger('click');
    expect(confirm).toHaveBeenCalledTimes(2);
    expect(store.memoryOpen).toBe(true);
    await input.setValue('11');
    release();
    await flushPromises();
    expect(input.element.value).toBe('11');
    expect(w.get('[role=status]').text()).toContain('未保存');
    confirm.mockResolvedValue(true);
    await w.get('#memory-tab-entries').trigger('click');
    await flushPromises();
    expect(w.get('[role=tab][aria-selected=true]').text()).toBe('长期记忆');
  });
});
