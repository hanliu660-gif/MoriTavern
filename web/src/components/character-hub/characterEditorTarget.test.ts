// @vitest-environment jsdom
import { createPinia, setActivePinia } from 'pinia';
import { mount, flushPromises } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import { useAppStore } from '../../store';
import * as api from '../../api';
import CharacterHubModal from './CharacterHubModal.vue';
import ScriptsModal from '../ScriptsModal.vue';
import WorldBooksModal from '../WorldBooksModal.vue';

vi.mock('../../api', async (load) => ({
  ...await load<typeof import('../../api')>(),
  getCharacterWorldEntries: vi.fn(async () => []), getScriptTree: vi.fn(async () => []),
  checkWorldBookAutoAssign: vi.fn(async () => ({ checks: [] })),
  getRegexScripts: vi.fn(async () => []), getActivePresetRegexScripts: vi.fn(async () => []),
}));
vi.mock('../../api/characterHub', async (load) => ({
  ...await load<typeof import('../../api/characterHub')>(),
  getCharacterOverview: vi.fn(async () => ({ character_id: 'b', tags: [], sessions: [], stats: {
    session_count: 0, message_count: 0, total_chars: 0, total_bytes: 0, playtime_seconds: 0,
    assistant_ratio: 0, user_ratio: 0, assistant_chars: 0, user_chars: 0,
  } })),
}));

beforeEach(() => {
  setActivePinia(createPinia());
  vi.clearAllMocks();
});

it.each(['worldBooksOpen', 'scriptsOpen'] as const)(
  '从档案进入 %s 后编辑器绑定所选角色，关闭后从酒馆重新打开仍绑定当前聊天', async flag => {
    const store = useAppStore();
    store.characters = ['a', 'b'].map(id => ({
      id, name: id, chara_name: '角色' + id, description: '', created_at: '', file_path: id + '.json', avatar_path: null,
    }));
    store.currentCharacterId = 'a';
    store.currentSessionId = 'a1';
    vi.spyOn(store, 'fetchCharacterDetail').mockResolvedValue(null);
    vi.spyOn(store, 'loadWorldBooks').mockResolvedValue(undefined);
    store.openBookshelf();
    store.openCharacterHub('b', flag === 'worldBooksOpen' ? 'worldbook' : 'stats');
    const activate = (event: Event) => {
      if ((event as CustomEvent<string>).detail === flag) store[flag] = true;
    };
    window.addEventListener('kedai:open-modal', activate);
    const hub = mount(CharacterHubModal, {
      global: { stubs: { CharacterWorldBookTab: { template: '<button class="to-world" @click="$emit(\'open-worldbooks\')">打开世界书管理</button>' } } },
    });
    try {
      await flushPromises();
      const action = (name: string) => hub.findAll('button').find(el => el.text().includes(name))!;
      if (flag !== 'worldBooksOpen') await action('更多').trigger('click');
      expect(hub.text()).not.toContain('契约编辑');
      await action(({ worldBooksOpen: '打开世界书管理', scriptsOpen: '脚本' })[flag]).trigger('click');
      await flushPromises();
      expect(store[flag]).toBe(true);
      expect(store.bookshelfOpen).toBe(false);
      expect(store.characterHubOpen).toBe(false);
      expect(store.currentCharacterId).toBe('a');
      expect(store.currentSessionId).toBe('a1');
      for (const id of ['b', 'a']) {
        store[flag] = true;
        const editor = flag === 'worldBooksOpen' ? mount(WorldBooksModal) : mount(ScriptsModal);
        try {
          await flushPromises();
          if (flag === 'worldBooksOpen') expect(api.getCharacterWorldEntries).toHaveBeenLastCalledWith(id);
          if (flag === 'scriptsOpen') {
            expect(api.getScriptTree).toHaveBeenCalledWith('character', id);
            if (id === 'b') expect(api.getActivePresetRegexScripts).not.toHaveBeenCalled();
          }
          if (id === 'b') {
            await editor.get('.sv-modal-head button').trigger('click');
            await flushPromises();
            expect(store[flag]).toBe(false);
            expect(store.bookshelfOpen).toBe(true);
            expect(store.characterHubOpen).toBe(true);
            expect(store.characterHubTargetId).toBe('b');
            expect(store.characterHubTab).toBe(flag === 'worldBooksOpen' ? 'worldbook' : 'stats');
            store.closeCharacterHub();
            store.closeBookshelf();
          }
        } finally {
          store[flag] = false;
          editor.unmount();
        }
      }
    } finally {
      window.removeEventListener('kedai:open-modal', activate);
      hub.unmount();
    }
  },
);

it('查看其他角色脚本时显示作用对象，禁止用当前聊天开启面板', async () => {
  const store = useAppStore();
  store.characters = ['a', 'b'].map(id => ({
    id, name: id, chara_name: '角色' + id, description: '', created_at: '', file_path: id + '.json', avatar_path: null,
  }));
  store.currentCharacterId = 'a';
  store.scriptsOpen = true;
  const { useCharacterEditor } = await import('../../stores/characterEditor');
  useCharacterEditor().open('scriptsOpen', 'b');
  vi.mocked(api.getScriptTree).mockResolvedValueOnce([
    { id: 'one', type: 'script', name: '面板示例', content: 'void 0', enabled: true },
  ]);
  const wrapper = mount(ScriptsModal);
  try {
    await flushPromises();
    expect(wrapper.get('.sv-script-row button').attributes('disabled')).toBeDefined();
    expect(wrapper.text()).toContain('「角色b」');
    expect(store.currentCharacterId).toBe('a');
  } finally { wrapper.unmount(); }
});

it('脚本树读取失败不能把空白覆盖到后端，重试成功解除锁定', async () => {
  const store = useAppStore();
  store.currentCharacterId = 'a';
  vi.mocked(api.getScriptTree).mockRejectedValueOnce(new Error('断开'));
  const wrapper = mount(ScriptsModal);
  try {
    await flushPromises();
    await wrapper.findAll('.sv-scripts-tabs button')[2].trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('断开');
    expect(wrapper.get('.sv-modal-foot .primary').attributes('disabled')).toBeDefined();
    const retry = wrapper.findAll('button').find(b => b.text().includes('重试'));
    if (!retry) throw new Error('缺少脚本树重试按钮');
    await retry.trigger('click');
    await flushPromises();
    expect(wrapper.get('.sv-modal-foot .primary').attributes('disabled')).toBeUndefined();
  } finally { wrapper.unmount(); }
});
