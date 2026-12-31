import { paletteId } from '../theme';
// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../store';
import CharacterHubModal from './character-hub/CharacterHubModal.vue';
vi.mock('../api/characterHub', () => ({ getCharacterOverview: vi.fn(async () => ({ character_id:'c1', sessions:[], stats:{}, tags:[] })) }));
import * as api from '../api';
import { mountReaderForTest } from './reader/readerHarness.test-helpers';
import * as feedback from '../composables/useFeedback';

vi.mock('../api', async (original) => ({
  ...await original<typeof import('../api')>(),
  listAllSessions: vi.fn(),
  deleteSession: vi.fn(),
  listSessions: vi.fn().mockResolvedValue([]),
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
  paletteId.value = 'dusk';
  localStorage.clear();
  setActivePinia(createPinia());
  stubNarrowMatchMedia(true);
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('移动端酒馆 UI 减法与重排回归测试', () => {
  it('阅读器手机端单行输入、参数抽屉、快速回复和系统返回共用同一会话', async () => {
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    const { wrapper } = await mountReaderForTest();
    expect(wrapper.get('#draft').attributes('rows')).toBe('1');
    expect(wrapper.find('[aria-label="添加附件"]').exists()).toBe(true);
    expect(wrapper.find('.drawer').exists()).toBe(false);
    await wrapper.get('[aria-label="生成参数"]').trigger('click');
    const drawer = wrapper.get('.readerSection[data-section=api]');
    expect(drawer.text()).not.toContain('快速回复');
    expect(drawer.text()).toContain('思考强度');
    await drawer.get('[data-mode="agent"]').trigger('click');
    expect(store.agentMode).toBe('agent');
    expect(drawer.text()).toContain('酒馆工具');
    expect(drawer.text()).not.toContain('工具权限');
    await drawer.get('[data-effort="high"]').trigger('click');
    expect(store.reasoningEffort).toBe('high');
    await drawer.get('[aria-label="关闭"]').trigger('click');
    store.openSettingsAt('quickReplies');
    await vi.waitFor(() => expect(wrapper.find('[data-use]').exists()).toBe(true), {timeout:5000});
    expect(wrapper.get('.qr-manager').text()).toContain('继续剧情');
    expect(wrapper.findAll('[role=dialog]')).toHaveLength(1);
    await wrapper.get('[data-use]').trigger('click');
    await flushPromises();
    expect(wrapper.get<HTMLTextAreaElement>('#draft').element.value).toBe('请继续往下写');
    expect(wrapper.find('.drawer').exists()).toBe(false);
    await wrapper.get('[aria-label="生成参数"]').trigger('click');
    await flushPromises();
    wrapper.get<HTMLButtonElement>('[data-model-tab=api]').element.focus();
    const back = new Event('kedai:back', { cancelable: true });
    window.dispatchEvent(back);
    await flushPromises();
    expect(back.defaultPrevented).toBe(true);
    expect(store.settingsOpen).toBe(false);
    expect(wrapper.find('.drawer').exists()).toBe(false);
  });

  it('会话抽屉直接切换，档案支持新建、编辑重命名与删除会话', async () => {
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

    const { wrapper } = await mountReaderForTest();
    await wrapper.get('[aria-label="切换会话"]').trigger('click');
    const rows = wrapper.findAll('.row.sess');
    expect(rows).toHaveLength(2);
    expect(rows[0].classes()).toContain('selected');
    await rows[1].trigger('click');
    expect(switchSpy).toHaveBeenCalledWith('s2');
    vi.mocked(api.listAllSessions).mockResolvedValue(store.sessions);
    const hub = await mountArchive();
    const entries = hub.findAll('.kd-hub-sess-card');
    expect(entries).toHaveLength(2);
    await entries[0].get('[aria-label="重命名存档"]').trigger('click');
    await flushPromises();
    expect(renameSpy).toHaveBeenCalledWith('s1', '星夜重逢');
    await entries[1].get('[aria-label="删除此存档"]').trigger('click');
    await flushPromises();
    expect(deleteSpy).toHaveBeenCalledWith('s2');
    await hub.get('[data-action="new"]').trigger('click');
    expect(newSpy).toHaveBeenCalledOnce();
  });
});

async function mountArchive() {
  const store = useAppStore();
  store.openCharacterHub('c1');
  store.characters = [{ id: 'c1', name: '示例' }] as typeof store.characters;
  vi.spyOn(store, 'fetchCharacterDetail').mockResolvedValue(store.characters[0]);
  const hub = mount(CharacterHubModal);
  await flushPromises();
  await vi.waitFor(() => expect(hub.find('[data-scope=all]').exists()).toBe(true));
  await hub.get('[data-scope=all]').trigger('click');
  await flushPromises();
  return hub;
}

it('生成中保留会话抽屉并解释禁用原因，结束后切换完成才收起', async () => {
  const store = useAppStore();
  store.currentCharacterId = 'c1';
  store.currentSessionId = 's1';
  store.sessions = [{ id: 's2', character_id: 'c1', title: '另一段对话', updated_at: '', created_at: '' }];
  store.generating = true;
  const switchSession = vi.spyOn(store, 'switchSession').mockImplementation(async id => { store.currentSessionId = id; });
  const { wrapper } = await mountReaderForTest();
  await wrapper.get('[aria-label="切换会话"]').trigger('click');
  const button = wrapper.get('.row.sess');
  await button.trigger('click');
  expect(switchSession).not.toHaveBeenCalled();
  expect(button.attributes('disabled')).toBeDefined();
  expect(wrapper.get('.page-sessions').text()).toContain('生成');
  store.generating = false;
  await flushPromises();
  await button.trigger('click');
  await flushPromises();
  expect(switchSession).toHaveBeenCalledWith('s2');
  expect(wrapper.find('.page-sessions').exists()).toBe(false);
});

describe('会话删除反馈', () => {
  const rows = ['s1', 's2'].map((id) => ({
    id, character_id: 'c1', title: id, created_at: '2026-12-26', updated_at: '2026-12-26',
  }));
  beforeEach(() => {
    vi.clearAllMocks();
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    store.currentSessionId = 's1';
    store.sessions = [...rows];
    vi.mocked(api.listAllSessions).mockResolvedValue(rows);
    vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    vi.spyOn(feedback, 'showToast').mockReturnValue(0);
  });

  it('抽屉从确认起禁用重复删除，时间线拒绝时保留列表且不报成功', async () => {
    const store = useAppStore();
    const remove = vi.spyOn(store, 'deleteSession').mockResolvedValue(false);
    let confirm!: (ok: boolean) => void;
    vi.mocked(feedback.askConfirm).mockReturnValueOnce(new Promise((resolve) => { confirm = resolve; }));
    const sheet = await mountArchive();
    const button = sheet.get('[aria-label="删除此存档"]');
    await button.trigger('click');
    await button.trigger('click');
    expect(feedback.askConfirm).toHaveBeenCalledOnce();
    expect(button.attributes('disabled')).toBeDefined();
    confirm(true);
    await flushPromises();
    expect(remove).toHaveBeenCalledOnce();
    expect(feedback.showToast).toHaveBeenCalledWith(expect.stringContaining('稍后'), 'info');
    expect(feedback.showToast).not.toHaveBeenCalledWith(expect.anything(), 'success');
    expect(store.characterHubOpen).toBe(true);
    expect(button.attributes('disabled')).toBeUndefined();
  });

  it('角色档案生成中不确认或删除当前及其他会话，结束后由 store 决定是否刷新', async () => {
    const store = useAppStore();
    store.generating = true;
    store.openCharacterHub('c1');
    store.characters = [{ id: 'c1', name: '示例' }] as typeof store.characters;
    vi.spyOn(store,'fetchCharacterDetail').mockResolvedValue(store.characters[0]);
    const remove = vi.spyOn(store, 'deleteSession').mockResolvedValueOnce(false).mockResolvedValue(true);
    vi.spyOn(store, 'selectCharacter').mockResolvedValue(undefined);
    const modal = mount(CharacterHubModal);
    await flushPromises();
    await vi.waitFor(() => expect(modal.find('[data-scope=all]').exists()).toBe(true));
    await modal.get('[data-scope=all]').trigger('click');
    await flushPromises();
    const buttons = modal.findAll('.kd-hub-op-btn.danger');
    expect(buttons).toHaveLength(2);
    for (const button of buttons) await button.trigger('click');
    await flushPromises();
    expect(feedback.askConfirm).not.toHaveBeenCalled();
    expect(feedback.showToast).toHaveBeenCalledWith(expect.stringContaining('生成'), 'info');
    store.generating = false;
    await buttons[0].trigger('click');
    await flushPromises();
    expect(remove).toHaveBeenCalledWith('s1');
    expect(api.listAllSessions).toHaveBeenCalledOnce();
    expect(store.characterHubOpen).toBe(true);
    await buttons[1].trigger('click');
    await flushPromises();
    expect(remove).toHaveBeenCalledWith('s2');
    expect(api.listAllSessions).toHaveBeenCalledTimes(2);
    expect(api.deleteSession).not.toHaveBeenCalled();
    expect(store.selectCharacter).not.toHaveBeenCalled();
  });
});

describe('移动端抽屉的焦点边界', () => {
  it.each(['切换会话', '酒馆工具箱'])('%s 连续开合，Tab 首尾循环，外层弹窗优先处理返回', async name => {
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(40);
    const { wrapper } = await mountReaderForTest();
    const trigger = wrapper.get<HTMLButtonElement>(`[aria-label="${name}"]`);
    const press = (key: string, shiftKey = false) =>
      document.dispatchEvent(new KeyboardEvent('keydown', { key, shiftKey, cancelable: true }));
    for (let round = 0; round < 2; round++) {
      trigger.element.focus();
      await trigger.trigger('click');
      await flushPromises();
      const drawer = wrapper.get('.drawer');
      const first = drawer.get('.panelHead button').element;
      expect(document.activeElement).toBe(first);
      const controls = drawer.findAll('button:not(:disabled), input').map(b => b.element as HTMLElement);
      press('Tab', true);
      expect(document.activeElement).toBe(controls.at(-1));
      press('Tab');
      expect(document.activeElement).toBe(controls[0]);
      trigger.element.focus();
      expect(document.activeElement).toBe(first);
      const upper = document.createElement('div');
      upper.className = 'sv-modal-mask';
      Object.defineProperty(upper, 'getClientRects', { value: () => [new DOMRect(0, 0, 120, 80)] });
      document.body.appendChild(upper);
      await flushPromises();
      press('Escape');
      await flushPromises();
      expect(wrapper.find('.drawer').exists()).toBe(true);
      upper.remove();
      await flushPromises();
      press('Escape');
      await flushPromises();
      expect(wrapper.find('.drawer').exists()).toBe(false);
      expect(document.activeElement).toBe(trigger.element);
    }
  });
});

it.each(['Escape', '返回键'])('模型与回复关闭前按 %s 只关闭上层，原工具箱与焦点保留', async key => {
  const { wrapper, frame, store } = await mountReaderForTest();
  const open = vi.spyOn(store, 'openSettingsAt');
  await wrapper.get('[aria-label="酒馆工具箱"]').trigger('click');
  const trigger = wrapper.get<HTMLButtonElement>('.page-tools [data-entry="model"]');
  trigger.element.focus();
  await trigger.trigger('click');
  expect(open).toHaveBeenCalledWith('connections');
  const upper = document.createElement('section');
  upper.className = 'sv-modal-mask readerSectionMask';
  Object.defineProperty(upper, 'getClientRects', { value: () => [new DOMRect(0, 0, 120, 80)] });
  document.body.appendChild(upper);
  await flushPromises();
  if (key === 'Escape') document.dispatchEvent(new KeyboardEvent('keydown', { key }));
  else {
    (frame.element as HTMLIFrameElement).focus();
    window.dispatchEvent(new Event('kedai:back', { cancelable: true }));
  }
  await flushPromises();
  expect(wrapper.find('.page-tools').exists()).toBe(true);
  upper.remove();
  store.settingsOpen = false;
  await flushPromises();
  expect(wrapper.find('.page-tools').exists()).toBe(true);
  expect(document.activeElement).toBe(trigger.element);
});
