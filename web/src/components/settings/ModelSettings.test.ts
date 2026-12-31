// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import GenParamsSection from './GenParamsSection.vue';
import ConnectionProfilesSection from './ConnectionProfilesSection.vue';

vi.mock('../../api/auxApi', () => ({
  getAuxApiConfig: async () => ({ connection_id: '', model_override: '' }),
  getConnectionFallbacks: async () => ({}),
}));
vi.mock('../../api/presets', async (original) => ({
  ...await original<typeof import('../../api/presets')>(),
  listPresets: async () => ({ presets: [] }),
}));
vi.mock('../../api', async (original) => ({
  ...await original<typeof import('../../api')>(),
  getSettings: vi.fn().mockResolvedValue({
    connections: [{ id: 'sample', name: '测试线路', enabled: true, connector_type: 'openai-compatible',
      base_url: '', model: 'test', api_style: 'chat-completions', has_api_key: false, supports_prefix_completion: true }],
    active_connection_id: 'sample',
  }),
  getModel: async () => 'test',
  refreshModels: async () => ({ models: ['forest', 'reef'] }),
}));

enableAutoUnmount(afterEach);
beforeEach(() => {
  setActivePinia(createPinia());
  vi.spyOn(useAppStore(), 'loadWorldBooks').mockResolvedValue();
});
afterEach(() => { vi.restoreAllMocks(); });

describe('统一的模型与回复设置', () => {
  it('长短和变化程度直接可调，术语有说明，低频设置单层展开', () => {
    const w = mount(GenParamsSection);
    expect(w.get('[aria-label="回复上限"]').element.closest('details')).toBeNull();
    expect(w.get('[aria-label="温度"]').element.closest('details')).toBeNull();
    expect(w.get('[aria-label="Top P"]').element.closest('details')).toBeNull();
    expect(w.findAll('.replyBasics input[type=range]')).toHaveLength(4);
    expect(w.text()).toContain('越低');
    expect(w.text()).toContain('选词');
    expect(w.text()).toContain('所有角色');
    expect(w.find('details details').exists()).toBe(false);
    expect(w.find('.readerConnections').exists()).toBe(false);
    expect(w.findAll('button.primary')).toHaveLength(1);
  });

  it('屏蔽越界值，切换分区保留输入，保存失败可以重试，单独调整上限不提交其他项', async () => {
    const store = useAppStore();
    const save = vi.spyOn(store, 'queueSettingsSave').mockRejectedValueOnce(new Error('未确认'))
      .mockImplementationOnce(async () => { store.maxTokens = 4096; });
    const w = mount(GenParamsSection, { props: { managed: true } });
    const input = w.get<HTMLInputElement>('[aria-label="回复上限"]');
    const button = w.get<HTMLButtonElement>('button.primary');
    expect(button.element.disabled).toBe(true);
    for (const bad of ['0', '1.5', '131073', '']) {
      await input.setValue(bad);
      expect(button.element.disabled).toBe(true);
    }
    await input.setValue('4096');
    await w.setProps({ show: false });
    expect(w.emitted('pending')?.at(-1)).toEqual([['回复设置'], false]);
    await w.setProps({ show: true });
    expect(input.element.value).toBe('4096');
    await button.trigger('click');
    await flushPromises();
    expect(w.text()).toContain('保存失败');
    expect(w.emitted('pending')?.at(-1)).toEqual([['回复设置'], false]);
    expect(input.element.value).toBe('4096');
    await button.trigger('click');
    await flushPromises();
    expect(save.mock.calls).toEqual([[{ default_max_tokens: 4096 }], [{ default_max_tokens: 4096 }]]);
    expect(w.emitted('pending')).toContainEqual([['回复设置'], true]);
    expect(w.emitted('pending')?.at(-1)).toEqual([[], false]);
  });

  it('保存过程中继续修改时，旧回执不覆盖输入，也不会误报全部保存', async () => {
    const store = useAppStore();
    let finish = () => {};
    const pending = new Promise<void>(resolve => { finish = resolve; });
    const save = vi.spyOn(store, 'queueSettingsSave').mockImplementationOnce(async () => {
      await pending;
      store.maxTokens = 2048;
    });
    const w = mount(GenParamsSection, { props: { managed: true } });
    const limit = w.get<HTMLInputElement>('#reply-limit');
    await limit.setValue('2048');
    await w.get('button.primary').trigger('click');
    await limit.setValue('4096');
    finish();
    await flushPromises();
    expect(save).toHaveBeenCalledOnce();
    expect(limit.element.value).toBe('4096');
    expect(w.get('.replySave [role=status]').text()).toContain('未保存');
    expect(w.emitted('pending')?.at(-1)).toEqual([['回复设置'], false]);
  });

  it('上下文、回复长度的滑块、快捷值和精确输入共用草稿，保存只改对应字段', async () => {
    const store = useAppStore();
    store.setAgentMode('fast');
    const save = vi.spyOn(store, 'queueSettingsSave').mockResolvedValue();
    const w = mount(GenParamsSection, { props: { managed: true } });
    expect(w.find('#maxToolRounds').exists()).toBe(false);
    expect(w.find('#compression-mode').exists()).toBe(false);
    const slider = w.get<HTMLInputElement>('#reply-context-slider');
    const value = w.get<HTMLInputElement>('#reply-context');
    expect(slider.attributes('min')).toBe('4096');
    expect(slider.attributes('max')).toBe('2097152');
    await slider.setValue('262144');
    expect(value.element.value).toBe('262144');
    await w.get('[aria-label="常用上下文窗口"] button:last-child').trigger('click');
    expect(value.element.value).toBe('2097152');
    await value.setValue('81921');
    await w.get('#reply-limit-slider').setValue('8192');
    expect(w.get<HTMLInputElement>('#reply-limit').element.value).toBe('8192');
    await w.get('button.primary').trigger('click');
    expect(save).toHaveBeenCalledWith({ max_context_tokens: 81921, default_max_tokens: 8192 });
  });

  it('生成中不允许保存，工具限制按需显示，切换模式不丢草稿', async () => {
    const store = useAppStore();
    store.setAgentMode('agent');
    store.generating = true;
    const save = vi.spyOn(store, 'queueSettingsSave').mockResolvedValue();
    const w = mount(GenParamsSection, { props: { managed: true } });
    expect(w.find('#compression-threshold').exists()).toBe(false);
    expect(w.find('#over-budget').exists()).toBe(false);
    await w.get('#sessionTokenBudget').setValue('1024');
    expect(w.find('#over-budget').exists()).toBe(true);
    const button = w.get<HTMLButtonElement>('button.primary');
    expect(button.element.disabled).toBe(true);
    store.generating = false;
    await w.get('#sessionTokenBudget').setValue('1');
    expect(button.element.disabled).toBe(true);
    store.setAgentMode('fast');
    await w.get('#sessionTokenBudget').setValue('2048');
    await button.trigger('click');
    expect(save).toHaveBeenCalledWith({ session_token_budget: 2048 });
  });

  it('加载模型后仍可直接手填，选择列表和辅助模型不再开第二层窗口', async () => {
    const w = mount(ConnectionProfilesSection, { props: { managed: true } });
    await flushPromises();
    await w.get('.readerRow button').trigger('click');
    const input = w.get<HTMLInputElement>('#conn-model-0');
    await input.setValue('custom');
    const load = w.findAll('.kd-conn-body button').find(button => button.text() === '从 API 加载');
    expect(load).toBeDefined();
    await load?.trigger('click');
    await flushPromises();
    expect(w.get<HTMLInputElement>('#conn-model-0').element).toBe(input.element);
    expect(input.element.value).toBe('custom');
    expect(w.findAll('.kd-conn-body datalist option').map(option => option.attributes('value'))).toEqual(['forest', 'reef']);
    expect(w.find('.sv-mp-trigger').exists()).toBe(false);
    await w.get('#aux-model').setValue('reef');
    expect(input.element.value).toBe('custom');
    expect(w.emitted('pending')?.at(-1)).toEqual([['主连接', '辅助模型'], false]);
  });

  it('连接只显示已生效的能力，编辑交给统一的退出保护，聊天与辅助模型互不覆盖', async () => {
    const w = mount(ConnectionProfilesSection, { props: { managed: true } });
    await flushPromises();
    expect(w.text()).not.toContain('前缀续写');
    expect(w.text()).toContain('视觉输入');
    expect(w.text()).toContain('辅助模型');
    await w.get('.readerRow button').trigger('click');
    await w.get('#conn-name-0').setValue('新名称');
    await w.setProps({ show: false });
    expect(w.emitted('pending')?.at(-1)).toEqual([['主连接'], false]);
    await w.setProps({ show: true });
    expect(w.get<HTMLInputElement>('#conn-name-0').element.value).toBe('新名称');
    await w.get('#conn-name-0').setValue('测试线路');
    expect(w.emitted('pending')?.at(-1)).toEqual([[], false]);
  });
});
