// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../store';
import ChatInput from './ChatInput.vue';
import SessionListSheet from './SessionListSheet.vue';
import * as feedback from '../composables/useFeedback';

vi.mock('../api', async (original) => ({
  ...await original<typeof import('../api')>(),
  listSlashCommands: vi.fn().mockResolvedValue([]),
  listQuickReplies: vi.fn().mockResolvedValue([
    { id: 'qr1', name: '继续', label: '继续剧情', content: '请继续往下写', enabled: true },
  ]),
}));

enableAutoUnmount(afterEach);

function stubNarrowMatchMedia(matches: boolean): void {
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    configurable: true,
    value: vi.fn().mockImplementation((query: string) => ({
      matches: query.includes('max-width: 767px') ? matches : false,
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  });
}

beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
  stubNarrowMatchMedia(true);
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('移动端酒馆 UI 减法与重排回归测试', () => {
  it('ChatInput 手机端默认收成单行输入条，点 + 展开抽屉可切模式/思考强度并支持返回键收起', async () => {
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    const wrapper = mount(ChatInput);
    await flushPromises();

    // 常态单行：无桌面双层工具栏，无展开抽屉
    expect(wrapper.find('.sv-mobile-slim-row').exists()).toBe(true);
    expect(wrapper.find('.sv-input-toolbar').exists()).toBe(false);
    expect(wrapper.find('.sv-mobile-composer-drawer').exists()).toBe(false);

    // 点 + 展开折叠抽屉
    await wrapper.get('[aria-label="展开更多输入选项"]').trigger('click');
    await flushPromises();
    const drawer = wrapper.get('.sv-mobile-composer-drawer');
    expect(drawer.text()).toContain('图片 / 文件');
    expect(drawer.text()).toContain('快捷回复');
    expect(drawer.text()).toContain('思考强度');

    // 切到 AGENT 模式自动露出工具权限行
    const agentBtn = drawer.findAll('button.sv-mcd-chip').find((b) => b.text() === 'AGENT');
    expect(agentBtn).toBeDefined();
    if (!agentBtn) return;
    await agentBtn.trigger('click');
    await flushPromises();
    expect(store.agentMode).toBe('agent');
    expect(drawer.text()).toContain('工具权限');

    // 切思考强度到「高」
    const highBtn = drawer.findAll('button.sv-mcd-chip').find((b) => b.text() === '高');
    expect(highBtn).toBeDefined();
    if (!highBtn) return;
    await highBtn.trigger('click');
    expect(store.reasoningEffort).toBe('high');

    // 展开快捷回复并填入输入框后自动收起抽屉
    const qrBtn = drawer.findAll('button.sv-mcd-action-btn').find((b) => b.text().includes('快捷回复'));
    expect(qrBtn).toBeDefined();
    if (!qrBtn) return;
    await qrBtn.trigger('click');
    await flushPromises();
    expect(wrapper.find('.sv-mcd-qr-item').text()).toContain('继续剧情');
    await wrapper.get('.sv-mcd-qr-item').trigger('click');
    await flushPromises();
    expect(wrapper.get('textarea').element.value).toBe('请继续往下写');
    expect(wrapper.find('.sv-mobile-composer-drawer').exists()).toBe(false);

    // 再展开后按 Android 返回键拦截并关闭抽屉
    await wrapper.get('[aria-label="展开更多输入选项"]').trigger('click');
    expect(wrapper.find('.sv-mobile-composer-drawer').exists()).toBe(true);
    const backEv = new Event('kedai:back', { cancelable: true });
    window.dispatchEvent(backEv);
    await flushPromises();
    expect(backEv.defaultPrevented).toBe(true);
    expect(wrapper.find('.sv-mobile-composer-drawer').exists()).toBe(false);
  });

  it('SessionListSheet 支持切换、新建、编辑重命名与删除会话', async () => {
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    store.currentSessionId = 's1';
    store.sessions = [
      { id: 's1', character_id: 'c1', title: '雨夜重逢', created_at: '2026-12-07T10:00:00Z', updated_at: '2026-12-07T14:39:00Z' },
      { id: 's2', character_id: 'c1', title: '旧存档', created_at: '2026-12-07T07:00:00Z', updated_at: '2026-12-07T07:57:00Z' },
    ];
    const switchSpy = vi.spyOn(store, 'switchSession').mockResolvedValue(undefined);
    const renameSpy = vi.spyOn(store, 'renameSession').mockResolvedValue(null);
    const deleteSpy = vi.spyOn(store, 'deleteSession').mockResolvedValue(true);
    const newSpy = vi.spyOn(store, 'newSession').mockResolvedValue(undefined);
    vi.spyOn(feedback, 'askPrompt').mockResolvedValue('星夜重逢');
    vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);

    const wrapper = mount(SessionListSheet, {
      props: { open: true },
      global: { stubs: { Teleport: true } },
    });
    await flushPromises();

    const rows = wrapper.findAll('.sv-sess-row');
    expect(rows).toHaveLength(2);
    expect(rows[0].classes()).toContain('active');

    // 切换到第二条会话
    await rows[1].get('.sv-sess-main').trigger('click');
    expect(switchSpy).toHaveBeenCalledWith('s2');

    // 点击编辑重命名
    await rows[0].get('[aria-label="编辑会话标题"]').trigger('click');
    await flushPromises();
    expect(renameSpy).toHaveBeenCalledWith('s1', '星夜重逢');

    // 点击删除会话
    await rows[1].get('[aria-label="删除此会话"]').trigger('click');
    await flushPromises();
    expect(deleteSpy).toHaveBeenCalledWith('s2');

    // 点击新建会话
    await wrapper.get('.sv-sess-new-btn').trigger('click');
    expect(newSpy).toHaveBeenCalledOnce();
  });
});
