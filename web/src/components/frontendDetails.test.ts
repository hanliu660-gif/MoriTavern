// @vitest-environment happy-dom
// 前端细节修复：覆盖调查中实际复现的输入、异步回执和弹窗边界。
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { nextTick } from 'vue';
import * as api from '../api';
import { useAppStore } from '../store';
import { settingsHarness } from './reader/settingsHarness.test-helpers';
import ConnectionProfilesSection from './settings/ConnectionProfilesSection.vue';
import { mountReaderForTest } from './reader/readerHarness.test-helpers';

vi.mock('../api/phase4', async (original) => ({
  ...await original<typeof import('../api/phase4')>(),
  getSessionGroupChat: vi.fn().mockResolvedValue({ group: null, members: [] }),
}));
vi.mock('../api/auxApi', () => ({
  getAuxApiConfig: async () => ({ connection_id: '', model_override: '' }),
  getConnectionFallbacks: async () => ({}),
}));
vi.mock('../api/presets', async (original) => ({
  ...await original<typeof import('../api/presets')>(),
  listPresets: async () => ({ presets: [] }),
}));
vi.mock('../api', async (importOriginal) => ({
  ...await importOriginal<typeof import('../api')>(),
  listSlashCommands: vi.fn().mockResolvedValue([]),
  listQuickReplies: vi.fn().mockResolvedValue([]),
  getSettings: vi.fn().mockResolvedValue({
    connections: [{ id: 'sample', name: '测试连接', enabled: true, connector_type: 'openai-compatible',
      base_url: '', model: 'test', api_style: 'chat-completions', has_api_key: false }],
    active_connection_id: 'sample',
  }),
  refreshModels: vi.fn().mockResolvedValue({ models: [] }),
}));
vi.mock('../api/health', () => ({ health: vi.fn().mockResolvedValue({ ok: true }) }));
vi.mock('./SettingsModal.vue', () => ({ default: { template: '<div><div style="display:none"><button>隐藏控件</button></div><button disabled>禁用控件</button><button data-last>末项</button></div>' } }));

enableAutoUnmount(afterEach);
beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}')));
});
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); document.body.innerHTML = ''; });

function deferred<T>() {
  let finish: ((value: T) => void) | undefined;
  const promise = new Promise<T>((resolve) => { finish = resolve; });
  return { promise, resolve: (value: T) => finish?.(value) };
}

describe('前端细节：草稿与发送快照', () => {
  async function mountInput() {
    const store = useAppStore();
    store.characters = [{ id: 'c1', name: '角色', chara_name: '角色', description: '', file_path: '', avatar_path: null, created_at: '' }];
    return (await mountReaderForTest()).wrapper;
  }

  it('首尾空白只影响发送载荷，受理后仍清空原草稿', async () => {
    const store = useAppStore(); store.currentCharacterId = 'c1';
    const send = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: true });
    const wrapper = await mountInput();
    await wrapper.get<HTMLTextAreaElement>('#draft').setValue('  草稿\n');
    await wrapper.get('.composeBottom .send').trigger('click'); await flushPromises();
    expect(send).toHaveBeenCalledWith('草稿', []);
    expect(wrapper.get<HTMLTextAreaElement>('#draft').element.value).toBe('');
  });

  it('等待受理时新增的文本与附件不被上一条回执清掉', async () => {
    const store = useAppStore(); store.currentCharacterId = 'c1';
    const pending = deferred<api.SendOutcome>();
    const send = vi.spyOn(store, 'sendMessage').mockReturnValue(pending.promise);
    const wrapper = await mountInput();
    await wrapper.get<HTMLTextAreaElement>('#draft').setValue('上一条');
    await wrapper.get('.composeBottom .send').trigger('click');
    await wrapper.get<HTMLTextAreaElement>('#draft').setValue('下一条');
    const picker = wrapper.get('input[type="file"][multiple]');
    Object.defineProperty(picker.element, 'files', { configurable: true, value: [new File(['内容'], '下一条.txt')] });
    await picker.trigger('change');
    pending.resolve({ accepted: true }); await flushPromises();
    expect(send).toHaveBeenCalledWith('上一条', []);
    expect(wrapper.get<HTMLTextAreaElement>('#draft').element.value).toBe('下一条');
    expect(wrapper.get('.readerFiles').text()).toContain('下一条.txt');
  });

  it('聊天草稿与附件跨挂载保留，按会话隔离且只将文字保存在本机', async () => {
    const store = useAppStore(); store.currentCharacterId = 'c1'; store.currentSessionId = 's1';
    const wrapper = await mountInput();
    const initialStorage = localStorage.length;
    await wrapper.get<HTMLTextAreaElement>('#draft').setValue('会话一草稿');
    const picker = wrapper.get('input[type="file"][multiple]');
    Object.defineProperty(picker.element, 'files', { configurable: true, value: [new File(['内容'], '草稿.txt')] });
    await picker.trigger('change'); wrapper.unmount();
    const remounted = await mountInput();
    expect(remounted.get<HTMLTextAreaElement>('#draft').element.value).toBe('会话一草稿');
    expect(remounted.get('.readerFiles').text()).toContain('草稿.txt');
    store.currentSessionId = 's2'; await nextTick();
    expect(remounted.get<HTMLTextAreaElement>('#draft').element.value).toBe('');
    await remounted.get<HTMLTextAreaElement>('#draft').setValue('会话二草稿');
    store.currentSessionId = 's1'; await nextTick();
    expect(remounted.get<HTMLTextAreaElement>('#draft').element.value).toBe('会话一草稿');
    expect(localStorage.length).toBe(initialStorage + 2);
    remounted.unmount();
    setActivePinia(createPinia());
    const restored = useAppStore();
    restored.currentCharacterId = 'c1';
    restored.currentSessionId = 's1';
    const reopened = await mountInput();
    expect(reopened.get<HTMLTextAreaElement>('#draft').element.value).toBe('会话一草稿');
    expect(reopened.find('.readerFiles').exists()).toBe(false);
    restored.currentSessionId = 's2'; await nextTick();
    expect(reopened.get<HTMLTextAreaElement>('#draft').element.value).toBe('会话二草稿');
  });

  it('首条发送新建会话时承接原草稿，失败时仍可重试', async () => {
    const store = useAppStore(); store.currentCharacterId = 'c1';
    vi.spyOn(store, 'sendMessage').mockImplementation(async () => {
      store.currentSessionId = 'new-session';
      return { accepted: false };
    });
    const wrapper = await mountInput();
    await wrapper.get<HTMLTextAreaElement>('#draft').setValue('首条草稿');
    await wrapper.get('.composeBottom .send').trigger('click'); await flushPromises();
    expect(wrapper.get<HTMLTextAreaElement>('#draft').element.value).toBe('首条草稿');
    wrapper.unmount();
    expect((await mountInput()).get<HTMLTextAreaElement>('#draft').element.value).toBe('首条草稿');
  });

  it('等待受理时重挂载输入组件也不能重复提交', async () => {
    const store = useAppStore(); store.currentCharacterId = 'c1';
    const pending = deferred<api.SendOutcome>();
    const send = vi.spyOn(store, 'sendMessage').mockReturnValue(pending.promise);
    const first = await mountInput();
    await first.get<HTMLTextAreaElement>('#draft').setValue('正在提交');
    await first.get('.composeBottom .send').trigger('click'); first.unmount();
    const next = await mountInput();
    expect(next.get('.composeBottom .send').attributes('disabled')).toBeDefined();
    await next.get<HTMLTextAreaElement>('#draft').trigger('keydown', { key: 'Enter' });
    expect(send).toHaveBeenCalledTimes(1);
    pending.resolve({ accepted: false }); await flushPromises();
    expect(next.get<HTMLTextAreaElement>('#draft').element.value).toBe('正在提交');
    expect(next.get('.composeBottom .send').attributes('disabled')).toBeUndefined();
  });

  it('旧会话的迟到受理回执不能清空新会话草稿', async () => {
    const store = useAppStore(); store.currentCharacterId = 'c1'; store.currentSessionId = 's1';
    const pending = deferred<api.SendOutcome>();
    vi.spyOn(store, 'sendMessage').mockReturnValue(pending.promise);
    const wrapper = await mountInput();
    await wrapper.get<HTMLTextAreaElement>('#draft').setValue('会话一消息');
    await wrapper.get('.composeBottom .send').trigger('click');
    store.currentSessionId = 's2'; await nextTick();
    await wrapper.get<HTMLTextAreaElement>('#draft').setValue('会话二草稿');
    pending.resolve({ accepted: true }); await flushPromises();
    expect(wrapper.get<HTMLTextAreaElement>('#draft').element.value).toBe('会话二草稿');
    store.currentSessionId = 's1'; await nextTick();
    expect(wrapper.get<HTMLTextAreaElement>('#draft').element.value).toBe('');
  });
});

describe('前端细节：连接加载与重试', () => {
  it('只保留逐条编辑入口，切换不丢输入，停用默认项后必须重选，删除可取消', async () => {
    const feedback = await import('../composables/useFeedback');
    const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValue(false);
    const wrapper = mount(ConnectionProfilesSection);
    await flushPromises();
    expect(wrapper.find('.kd-conn-sticky-bar, .kd-conn-hero, .kd-conn-summary').exists()).toBe(false);
    expect(wrapper.text()).not.toMatch(/全部展开|全部收起/);
    expect(wrapper.text()).toContain('真实对话可能收费');
    await wrapper.get('.readerRow button').trigger('click');
    await wrapper.get('#conn-name-0').setValue('手工改名');
    await wrapper.get('.readerActions button').trigger('click');
    expect(wrapper.findAll('.readerRow button').map(button => button.attributes('aria-expanded'))).toEqual(['false', 'true']);
    await wrapper.get('#conn-default-1').setValue(true);
    const save = wrapper.get<HTMLButtonElement>('.readerActions button.primary');
    expect(save.element.disabled).toBe(false);
    await wrapper.findAll('.kd-conn-enable-toggle input')[1].setValue(false);
    expect(wrapper.get<HTMLInputElement>('#conn-default-1').element.disabled).toBe(true);
    expect(save.element.disabled).toBe(true);
    await wrapper.get('#conn-default-0').setValue(true);
    expect(save.element.disabled).toBe(false);
    await wrapper.findAll('.readerRow button')[0].trigger('click');
    expect(wrapper.get<HTMLInputElement>('#conn-name-0').element.value).toBe('手工改名');
    await wrapper.findAll('.kd-conn-card-foot-right .danger')[0].trigger('click');
    await flushPromises();
    expect(confirm).toHaveBeenCalledOnce();
    expect(wrapper.findAll('.readerRow')).toHaveLength(2);
    expect(wrapper.get<HTMLInputElement>('#conn-default-0').element.checked).toBe(true);
    expect(wrapper.get<HTMLInputElement>('#conn-name-0').element.value).toBe('手工改名');
  });

  it('模型列表加载完但为空时提示用户可以手填，不继续显示骨架', async () => {
    const wrapper = mount(ConnectionProfilesSection);
    await flushPromises();
    await wrapper.get('.readerRow button').trigger('click');
    expect(wrapper.get('.readerRow button').attributes('aria-expanded')).toBe('true');
    const refresh = wrapper.findAll('.kd-conn-body button').find(button => /^(?:刷新列表|从 API 加载)$/.test(button.text()));
    expect(refresh).toBeDefined();
    await refresh?.trigger('click');
    await flushPromises();
    expect(api.refreshModels).toHaveBeenCalled();
    expect(wrapper.text()).toContain('没有可用模型');
    expect(wrapper.text()).not.toContain('加载中');
  });

  it('首次读取连接失败时不显示空列表，用户重试后恢复', async () => {
    const read = vi.mocked(api.getSettings).mockClear().mockRejectedValueOnce(new Error('网络中断'));
    const wrapper = mount(ConnectionProfilesSection);
    expect(wrapper.find('.sv-skeleton').exists()).toBe(true);
    expect(wrapper.text()).not.toContain('暂无连接');
    expect(read).toHaveBeenCalledOnce();
    await flushPromises();
    expect(wrapper.text()).toContain('加载连接配置失败');
    expect(wrapper.text()).not.toContain('暂无连接');
    await wrapper.get('button[aria-label="重新加载连接"]').trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('测试连接');
    expect(wrapper.text()).not.toContain('加载连接配置失败');
    expect(read).toHaveBeenCalledTimes(2);
    expect(wrapper.find('.sv-skeleton').exists()).toBe(false);
  });
});

describe('前端细节：综合设置键盘操作', () => {
  it('自动聚焦、首尾 Tab 循环、Esc 关闭并恢复入口焦点', async () => {
    const {store,section} = settingsHarness(); store.openSettingsAt('about');
    const trigger = document.createElement('button'); document.body.append(trigger); trigger.focus();
    const wrapper = section(); await flushPromises();
    const dialog = wrapper.get('[role="dialog"]');
    expect(dialog.attributes('aria-modal')).toBe('true');
    expect(wrapper.find('button[aria-label="上一级"]').exists()).toBe(true);
    const first = dialog.get<HTMLButtonElement>('button[aria-label="上一级"]');
    expect(document.activeElement).toBe(first.element);
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true, cancelable: true }));
    expect(document.activeElement).toBe(wrapper.get('[data-last]').element);
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
    expect(document.activeElement).toBe(first.element);
    trigger.focus(); expect(document.activeElement).toBe(first.element);
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    expect(store.settingsOpen).toBe(false);
    wrapper.unmount(); expect(document.activeElement).toBe(trigger);
  });
});
