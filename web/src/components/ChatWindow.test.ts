// @vitest-environment happy-dom
// ChatWindow 组件测试(阶段 A 补测):424 行,消息画布宿主,此前无测试。
// 覆盖:空态渲染、有消息时的渲染、以及 store 状态驱动的结构变化。
// 组件 onMounted 会 installMvuGlobals + 挂 message 监听,故需 jsdom 环境;
// 脚本沙箱相关模块整体 mock(不启 iframe)。
import { paletteId } from '../theme';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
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

vi.mock('../api', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../api')>();
  return {
    ...orig,
    listModels: vi.fn().mockResolvedValue([]),
    listSlashCommands: vi.fn().mockResolvedValue([]),
    listQuickReplies: vi.fn().mockResolvedValue([]),
    listRegexScripts: vi.fn().mockResolvedValue([]),
    getCharacter: vi.fn(),
    getScriptAuthorization: vi.fn().mockResolvedValue({ authorized: false, current_hash: '', script_authorization_generation: '' }),
    getRegexScripts: vi.fn().mockResolvedValue([]),
  };
});

// 脚本沙箱:避免真实创建 iframe / 沙箱 realm
vi.mock('../cardScriptHost', () => ({
  ensureCardScriptSandbox: vi.fn().mockResolvedValue(undefined),
  cleanupCardScriptSandbox: vi.fn(),
  makeCardScriptRpcExtensions: vi.fn(() => ({})),
}));
vi.mock('../chatMessageScriptScheduler', () => ({
  executeCurrentMessageScripts: vi.fn().mockResolvedValue(undefined),
}));

import { useAppStore } from '../store';
import ChatWindow from './ChatWindow.vue';
import * as resourceFrames from '../composables/useResourceFrames';
function mountWindow() {
  setActivePinia(createPinia());
  const store = useAppStore();
  // 画布的预设来源采用本地测试值。
  // 用不到该数据,替换为 no-op 消除噪声与偶发失败。
  vi.spyOn(store, 'loadPromptInject').mockResolvedValue(undefined);
  return { store, wrapper: mount(ChatWindow) };
}

describe('ChatWindow 组件(阶段 A 补测)', () => {
  beforeEach(() => {
    paletteId.value = 'dusk';
    memStorage.clear();
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { headers: { 'Content-Type': 'application/json' } })));
  });


  it('卡片开场和发送绑定当前画布，聊天未受理的失败会传回脚本', async () => {
    const frames = vi.spyOn(resourceFrames, 'useResourceFrames');
    const { wrapper, store } = mountWindow();
    try {
      store.characters = [{
        id: 'c', name: '甲', chara_name: '甲', description: '', avatar_path: null, file_path: '', created_at: '',
        first_mes: '初见', alternate_greetings: ['重逢'],
      }];
      store.currentCharacterId = 'c';
      store.currentSessionId = 's';
      const callbacks = frames.mock.calls[0][0];
      const send = vi.spyOn(store, 'sendMessage').mockResolvedValue({ accepted: false });
      const change = vi.spyOn(store, 'switchGreeting').mockResolvedValue(undefined);
      await callbacks.onSwitchGreeting?.(1);
      expect(change).toHaveBeenCalledWith(1, ['初见', '重逢']);
      await expect(callbacks.onCardSend?.('不应继续')).rejects.toThrow(/未受理/);
      store.chatRevision++;
      await expect(callbacks.onSwitchGreeting?.(1)).rejects.toThrow();
      await expect(callbacks.onCardSend?.('迟到的文字')).rejects.toThrow();
      expect(send).toHaveBeenCalledTimes(1);
      expect(change).toHaveBeenCalledTimes(1);
    } finally {
      wrapper.unmount();
      frames.mockRestore();
    }
  });

  it('真实互动消息将已挂载的原始行号按顺序交给调度器，回看远端时保留末尾与真实深度', async () => {
    const { executeCurrentMessageScripts } = await import('../chatMessageScriptScheduler');
    const { ScriptRunner } = await import('../scriptRunner');
    const release = vi.spyOn(ScriptRunner.prototype, 'releaseMessage');
    const schedule = vi.mocked(executeCurrentMessageScripts);
    schedule.mockClear();
    const previous = globalThis.IntersectionObserver;
    vi.stubGlobal('IntersectionObserver', class { observe() {} unobserve() {} disconnect() {} });
    const { store, wrapper } = mountWindow();
    try {
      store.currentSessionId = 's';
      store.messages = Array.from({ length: 2048 }, (_, i) => ({
        id: i + 1, role: 'assistant' as const, content: '试读', extra: { hidden: i === 2047 },
      }));
      await flushPromises();
      const call = schedule.mock.calls.at(-1)?.[0];
      if (!call?.mountedRows) throw new Error('缺少已挂载消息列表');
      const current = () => call.mountedRows?.() ?? [];
      expect(current().map(r => r.index)).toEqual(Array.from({ length: 30 }, (_, i) => 2018 + i));
      expect(current().every(r => r.element.classList.contains('sv-msg'))).toBe(true);
      await wrapper.vm.reveal(985, () => true);
      await flushPromises();
      const after = current();
      expect(after.some(row => row.id === 985 && row.index === 984)).toBe(true);
      expect(after.at(-1)?.id).toBe(2048);
      expect(after.map(r => r.index)).toEqual(after.map(r => r.index).sort((a,b) => a-b));
      expect(call.depthOf(call.messages[984],984,2048)).toBe(1062);
      expect(call.depthOf(call.messages[2046],2046,2048)).toBe(0);
      release.mockClear();
      store.messages[984] = { id: 9000, role: 'assistant', content: '另一条记录', extra: {} };
      await flushPromises();
      expect(release).toHaveBeenCalledWith(985);
      expect(release).not.toHaveBeenCalledWith(2048);
    } finally {
      wrapper.unmount();
      release.mockRestore();
      vi.stubGlobal('IntersectionObserver', previous);
    }
  });

  it('消息脚本随安全模式、撤销授权、切换会话及销毁同步回收，恢复时沿用当前授权', async () => {
    const api = await import('../api');
    const { ScriptRunner } = await import('../scriptRunner');
    const { safeModeActive } = await import('../composables/useSafeMode');
    const { executeCurrentMessageScripts } = await import('../chatMessageScriptScheduler');
    const cleanup = vi.spyOn(ScriptRunner.prototype, 'cleanup');
    const card = {
      id: 'c', name: 'c', chara_name: 'c', description: '', avatar_path: null, file_path: '', created_at: '',
      script_authorization_generation: '',
      data_raw: { first_mes: '<html><script>void 0</script></html>' },
    };
    vi.mocked(api.getCharacter).mockResolvedValueOnce(card);
    const { store, wrapper } = mountWindow();
    try {
      store.characters = [card];
      store.currentCharacterId = 'c';
      store.currentSessionId = 'a';
      store.setRenderHtml(true);
      await store.authorizeCurrentCharacterScripts();
      await flushPromises();
      expect(store.currentScriptAuthorized).toBe(true);
      cleanup.mockClear();
      safeModeActive.value = true;
      expect(cleanup).toHaveBeenCalled();
      await flushPromises();
      vi.mocked(executeCurrentMessageScripts).mockClear();
      safeModeActive.value = false;
      await vi.waitFor(() => expect(executeCurrentMessageScripts)
        .toHaveBeenCalledWith(expect.objectContaining({ authorized: true, renderHtml: true })));
      cleanup.mockClear();
      vi.mocked(api.getCharacter).mockResolvedValueOnce(card);
      const refresh = store.resetImportedScriptAuthorizations();
      expect(store.currentScriptAuthorized).toBe(false);
      expect(cleanup).toHaveBeenCalled();
      await refresh;
      cleanup.mockClear();
      store.currentSessionId = 'b';
      await flushPromises();
      expect(cleanup).toHaveBeenCalled();
      cleanup.mockClear();
      wrapper.unmount();
      expect(cleanup).toHaveBeenCalledOnce();
    } finally {
      if (wrapper.exists()) wrapper.unmount();
      safeModeActive.value = false;
      cleanup.mockRestore();
    }
  });

  it('同库被动接收新卡后，在详情返回前同步关闭已挂载的角色沙箱', async () => {
    const api = await import('../api');
    const { cleanupCardScriptSandbox, ensureCardScriptSandbox } = await import('../cardScriptHost');
    const card = {
      id: 'c', name: 'c', chara_name: 'c', description: '', avatar_path: null, file_path: '', created_at: '',
      script_authorization_generation: '',
      data_raw: { extensions: { tavern_helper: { scripts: [
        { id: 's', name: '示例', content: 'void 0', enabled: true, type: 'script' },
      ] } } },
    };
    vi.mocked(api.getCharacter).mockResolvedValueOnce(card);
    const { store, wrapper } = mountWindow();
    try {
      store.characters = [card];
      store.currentCharacterId = 'c';
      store.currentSessionId = 'a';
      await store.authorizeCurrentCharacterScripts();
      await vi.waitFor(() => expect(ensureCardScriptSandbox).toHaveBeenCalled());
      vi.mocked(cleanupCardScriptSandbox).mockClear();
      vi.mocked(ensureCardScriptSandbox).mockClear();
      let release!: (value: typeof card) => void;
      vi.mocked(api.getCharacter).mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
      const task = store.resetImportedScriptAuthorizations();
      expect(store.currentScriptAuthorized).toBe(false);
      expect(cleanupCardScriptSandbox).toHaveBeenCalled();
      await flushPromises();
      release({ ...card, script_authorization_generation: '00000000-1111-4000-8000-000000000001' });
      await task;
      await flushPromises();
      expect(ensureCardScriptSandbox).not.toHaveBeenCalled();
      expect(store.currentScriptAuthorized).toBe(false);
    } finally {
      wrapper.unmount();
    }
  });

  it('插画主题在空会话和有消息时使用同一封面，切换插画保留会话', async () => {
    paletteId.value = 'lodge';
    const { store, wrapper } = mountWindow();
    expect(wrapper.find('.sv-scene-cover').exists()).toBe(true);
    expect(wrapper.get('.sv-scene-welcome').text()).toContain('导入角色卡');
    store.messages = [{ id: 1, role: 'user', content: '测试文本', extra: {} }];
    await flushPromises();
    expect(wrapper.find('.sv-scene-welcome').exists()).toBe(false);
    expect(wrapper.get('.sv-scene-caption').text()).toContain('1 条消息');
    paletteId.value = 'dusk';
    await flushPromises();
    expect(wrapper.find('.sv-scene-cover').exists()).toBe(true);
    expect(wrapper.get('.sv-scene-caption').text()).toContain('1 条消息');
    expect(wrapper.find('.sv-chat-masthead').exists()).toBe(false);
    expect(store.messages).toHaveLength(1);
    wrapper.unmount();
  });

  it('无消息时渲染空态引导卡', () => {
    const { wrapper } = mountWindow();
    expect(wrapper.find('.sv-scene-welcome').exists()).toBe(true);
    expect(wrapper.get('.sv-scene-welcome').attributes('aria-label')).toBe('开始聊天');
    expect(wrapper.text()).toContain('导入角色卡');
  });

  it('无消息时切会话不吸底,空态从顶部开始(移动端标题不被滚出视口)', async () => {
    const { store, wrapper } = mountWindow();
    const canvas = wrapper.find('.sv-canvas').element as HTMLElement;
    canvas.scrollTop = 320;

    store.currentSessionId = 'next-empty-session';
    await flushPromises();
    expect(canvas.scrollTop).toBe(0);
    wrapper.unmount();
  });

  it('有消息时不再显示空态', async () => {
    const { store, wrapper } = mountWindow();
    const before = wrapper.find('.sv-scene-welcome').exists();

    store.messages = [
      { id: 1, role: 'user', content: '你好', extra: {}, streaming: false },
    ];
    await wrapper.vm.$nextTick();

    // 空态消失(无角色时消息区可能仍受其他条件约束,故断言「与初始不同」而非绝对不存在)
    expect(before).toBe(true);
    expect(wrapper.find('.sv-scene-welcome').exists()).toBe(false);
  });

  it('完整显示中英混排的会话标题，代码和数字单位不被拆开', async () => {
    const { store, wrapper } = mountWindow();
    const title = '雾汀岛观测日记：北岸灯塔第 07 封回信（TIDE-07）';
    const when = '2026-01-01T00:00:00Z';
    store.sessions = [{
      id: 'tide', character_id: 'fixture', title, created_at: when, updated_at: when,
    }];
    store.currentSessionId = 'tide';
    store.messages = [{ id: 1, role: 'assistant', content: '北岸回信', extra: {} }];
    await wrapper.vm.$nextTick();

    const heading = wrapper.get('h2');
    expect(heading.text()).toBe(title);
    expect(heading.classes()).not.toContain('truncate');
    expect(heading.findAll('.sv-title-unit').map((unit) => unit.text())).toEqual(['第 07 封', 'TIDE-07']);
    expect(heading.find('wbr').exists()).toBe(true);
    wrapper.unmount();
  });

  it('互动消息画布不重复创建顶栏、输入框或旧导航', () => {
    const { wrapper } = mountWindow();
    expect(wrapper.find('.sv-inputbar, .sv-topbar, .sv-sidebar').exists()).toBe(false);
    expect(wrapper.find('.sv-chat-host').exists()).toBe(true);
    wrapper.unmount();
  });

  it('冷启动挂载自动加载 promptInject，并在切换激活预设时重拉预设正则', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    const loadPromptInject = vi.spyOn(store, 'loadPromptInject').mockResolvedValue(undefined);
    const loadPresetRegexScripts = vi.spyOn(store, 'loadPresetRegexScripts').mockResolvedValue(undefined);
    vi.spyOn(store, 'loadRegexScripts').mockResolvedValue(undefined);
    store.currentCharacterId = 'char-meow';
    store.sessions = [{
      id: 's1', character_id: 'char-meow', title: '测试会话', created_at: '2026-01-01T00:00:00Z', updated_at: '2026-01-01T00:00:00Z',
    }];
    store.currentSessionId = 's1';

    const wrapper = mount(ChatWindow);
    await flushPromises();
    expect(loadPromptInject).toHaveBeenCalled();

    loadPresetRegexScripts.mockClear();
    store.promptInject = {
      mode: 'simple',
      simple: {
        word_count_enabled: false,
        word_count: 800,
        paraphrase_enabled: false,
        dialogue_enabled: false,
        perspective_enabled: false,
        perspective: 'third',
      },
      floors: [],
      active_preset_id: 'preset-meow-219',
    };
    await flushPromises();
    expect(loadPresetRegexScripts).toHaveBeenCalledWith('char-meow');
    wrapper.unmount();
  });
});
