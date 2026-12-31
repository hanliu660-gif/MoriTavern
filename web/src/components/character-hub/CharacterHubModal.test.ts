// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import { getCharacterOverview } from '../../api/characterHub';
import { requestTopDialogClose } from '../../composables/useDialogFocus';
import * as files from '../../exportFile';
import { exportCardJson, exportHubSession } from './hubExports';
import * as feedback from '../../composables/useFeedback';
import * as sessions from '../../api/sessions';
import CharacterHubModal from './CharacterHubModal.vue';
import CharacterTags from './CharacterTags.vue';
import {
  formatPlaytime,
  formatRelativeTime,
  formatStorageBytes,
  formatWordCount,
} from './hubFormat';

const mockOverview = {
  character_id: 'c1',
  tags: ['深海', '奇幻'],
  embedded_worldbook_entries: 4,
  greeting_count: 2,
  stats: {
    playtime_seconds: 53 * 60,
    tracked_playtime_seconds: 1800,
    estimated_playtime_seconds: 1380,
    total_chars: 101_021,
    assistant_chars: 100_000,
    user_chars: 1_021,
    assistant_ratio: 99,
    user_ratio: 1,
    message_count: 58,
    assistant_messages: 29,
    user_messages: 29,
    session_count: 1,
    total_bytes: 1_572_864,
    last_active_at: new Date().toISOString(),
  },
  sessions: [
    {
      id: 's1',
      title: '塞壬 - 2026-12-06@15h',
      created_at: '2026-12-06T15:00:00Z',
      updated_at: new Date(Date.now() - 2 * 3600 * 1000).toISOString(),
      message_count: 31,
      char_count: 54_000,
      assistant_chars: 53_000,
      user_chars: 1_000,
      storage_bytes: 1_572_864,
      last_excerpt: '夜潮退去，灯塔的暖光落在湿润的礁石边。',
      last_role: 'assistant' as const,
      is_latest: true,
      parent_session_id: null,
      branch_label: '',
      starred: false,
    },
  ],
};

vi.mock('../../api/characterHub', () => ({
  getCharacterOverview: vi.fn(async () => structuredClone(mockOverview)),
  recordCharacterPlaytime: vi.fn(async () => ({ tracked_seconds: 60, updated_at: '' })),
  duplicateCharacter: vi.fn(async () => ({
    id: 'c2',
    name: '塞壬（副本）',
    chara_name: '塞壬（副本）',
    description: '海之歌者',
    file_path: 'c2.json',
    avatar_path: null,
    created_at: '2026-12-08T00:00:00Z',
  })),
  downloadCharacterPng: vi.fn(async () => undefined),
}));

vi.mock('../../api/presets', () => ({
  listPresets: vi.fn(async () => ({ presets: [], active_id: '', character_bindings: {} })),
  bindCharacterPreset: vi.fn(async () => ({ character_bindings: {} })),
}));

vi.mock('../../api/phase3', () => ({
  fetchCleanChatExport: vi.fn(async () => '# 干净阅读版'),
}));

vi.mock('../../api/sessions', () => ({
  exportChatJsonl: vi.fn(),
  deleteSession: vi.fn(async () => undefined),
}));

vi.mock('../../composables/useUserPersona', () => ({
  useUserPersona: () => ({
    config: { value: { enabled: true, default_persona_id: 'p1', character_bindings: {} } },
    personas: { value: [{ id: 'p1', name: '千夏', description: '旅人', visual_tags: '' }] },
    load: vi.fn(async () => undefined),
    bindCharacter: vi.fn(async () => true),
  }),
}));

describe('hubFormat 格式化纯函数', () => {
  it('正确格式化游玩时长、字数、存储体积与相对时间', () => {
    expect(formatPlaytime(0)).toBe('尚无记录');
    expect(formatPlaytime(40)).toBe('不足1分钟');
    expect(formatPlaytime(53 * 60)).toBe('53分钟');
    expect(formatPlaytime(135 * 60)).toBe('2小时15分');

    expect(formatWordCount(1_021)).toBe('1,021字');
    expect(formatWordCount(54_000)).toBe('5.4万字');
    expect(formatWordCount(101_021)).toBe('10万字');

    expect(formatStorageBytes(512)).toBe('512 B');
    expect(formatStorageBytes(1_572_864)).toBe('1.5 MB');

    const now = Date.parse('2026-12-08T12:00:00Z');
    expect(formatRelativeTime('2026-12-08T11:59:30Z', now)).toBe('刚刚');
    expect(formatRelativeTime('2026-12-08T10:00:00Z', now)).toBe('2 小时前');
  });
});

describe('CharacterHubModal 角色档案中心', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    Element.prototype.scrollIntoView = vi.fn();
  });

  function setupHub() {
    const store = useAppStore();
    store.characters = [
      {
        id: 'c1',
        name: 'siren',
        chara_name: '塞壬',
        description: '海之歌者',
        file_path: 'c1.json',
        avatar_path: null,
        created_at: '2026-12-01T00:00:00Z',
      },
    ];
    store.currentCharacterId = 'c1';
    store.currentSessionId = 's1';
    store.openCharacterHub('c1', 'stats');
    vi.spyOn(store, 'fetchCharacterDetail').mockResolvedValue(store.characters[0]);
    vi.spyOn(store, 'loadWorldBooks').mockResolvedValue(undefined);
    return store;
  }


  it('重复、超限和输入法确认不误提交，24 个 Unicode 字符可完整保存', async () => {
    const store = setupHub();
    const update = vi.spyOn(store, 'updateCharacterPrompt').mockResolvedValue(undefined);
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      await wrapper.get('.kd-hub-tag-add').trigger('click');
      const input = wrapper.get<HTMLInputElement>('.kd-hub-tag-input');
      await input.setValue('  深海   ');
      await input.trigger('keydown', { key: 'Enter' });
      expect(wrapper.get('[role=alert]').text()).toContain('已有');
      await input.setValue('🌿'.repeat(25));
      await input.trigger('keydown', { key: 'Enter' });
      expect(wrapper.get('[role=alert]').text()).toContain('24');
      await input.setValue('🌿'.repeat(24));
      await input.trigger('keydown', { key: 'Enter', isComposing: true });
      await input.trigger('blur');
      expect(update).not.toHaveBeenCalled();
      await input.trigger('keydown', { key: 'Enter' });
      await flushPromises();
      expect(update).toHaveBeenCalledExactlyOnceWith('c1', { tags: ['深海', '奇幻', '🌿'.repeat(24)] });
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });

  it('超过 20 项或导入卡含过长标签时禁止静默删改原数据', async () => {
    const store = setupHub();
    const update = vi.spyOn(store, 'updateCharacterPrompt').mockResolvedValue(undefined);
    const tags = Array.from({ length: 20 }, (_, i) => '编号' + i);
    vi.mocked(getCharacterOverview).mockResolvedValueOnce({ ...mockOverview, tags });
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      await wrapper.get('.kd-hub-tag-add').trigger('click');
      await wrapper.get('.kd-hub-tag-input').setValue('超限');
      await wrapper.get('.kd-hub-tag-input').trigger('keydown', { key: 'Enter' });
      expect(wrapper.get('[role=alert]').text()).toContain('20');
      expect(update).not.toHaveBeenCalled();
      vi.mocked(getCharacterOverview).mockResolvedValueOnce({ ...mockOverview, tags: ['超长'.repeat(15), '第二个'] });
      await wrapper.get('.kd-hub-tag-input').trigger('keydown', { key: 'Escape' });
      await vi.waitFor(() => expect(wrapper.find('.kd-hub-scan-btn').exists()).toBe(true), { timeout: 5000 });
      await wrapper.get('.kd-hub-scan-btn').trigger('click');
      await flushPromises();
      await wrapper.get('[aria-label="移除标签 第二个"]').trigger('click');
      expect(wrapper.get('[role=alert]').text()).toContain('24');
      expect(update).not.toHaveBeenCalled();
      await wrapper.get('.kd-hub-tag-rm').trigger('click');
      expect(update).toHaveBeenCalledExactlyOnceWith('c1', { tags: ['第二个'] });
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });

  it('标签保存中阻止重复，失败可原样重试，切档案不能把草稿写入另一角色', async () => {
    const store = setupHub();
    let reject: (reason?: unknown) => void = () => {};
    const update = vi.spyOn(store, 'updateCharacterPrompt')
      .mockReturnValueOnce(new Promise<void>((_, fail) => { reject = fail; }))
      .mockResolvedValue(undefined);
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      await wrapper.get('.kd-hub-tag-add').trigger('click');
      await wrapper.get('.kd-hub-tag-input').setValue(' 蓝羽 ');
      await wrapper.get('.kd-hub-tag-save').trigger('click');
      await wrapper.get('.kd-hub-tag-save').trigger('click');
      expect(update).toHaveBeenCalledOnce();
      reject(new Error('写入失败'));
      await flushPromises();
      expect(wrapper.get<HTMLInputElement>('.kd-hub-tag-input').element.value).toBe(' 蓝羽 ');
      expect(wrapper.get('[role=alert]').text()).toContain('重试');
      await wrapper.get('.kd-hub-tag-save').trigger('click');
      await flushPromises();
      expect(wrapper.find('[aria-label="移除标签 蓝羽"]').exists()).toBe(true);
      await wrapper.get('.kd-hub-tag-add').trigger('click');
      await wrapper.get('.kd-hub-tag-input').setValue('不应保存');
      const second = { ...store.characters[0], id: 'c2' };
      store.characters.push(second);
      vi.mocked(getCharacterOverview).mockResolvedValueOnce({ ...mockOverview, character_id: 'c2', tags: ['第二张'] });
      vi.mocked(store.fetchCharacterDetail).mockResolvedValueOnce(second);
      store.openCharacterHub('c2', 'stats');
      await flushPromises();
      expect(wrapper.find('.kd-hub-tag-input').exists()).toBe(false);
      expect(wrapper.get('.kd-hub-tags-row').text()).toContain('第二张');
      expect(update).toHaveBeenCalledTimes(2);
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });


  it('多项超限的导入卡允许逐个选择后一次保存，取消时不丢旧标签', async () => {
    const store = setupHub();
    const update = vi.spyOn(store, 'updateCharacterPrompt').mockResolvedValue(undefined);
    const tags = Array.from({ length: 22 }, (_, i) => '原标签' + i);
    vi.mocked(getCharacterOverview).mockResolvedValueOnce({ ...mockOverview, tags });
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      await wrapper.get('.kd-hub-tag-review').trigger('click');
      await wrapper.get('[aria-label="移除标签 原标签0"]').trigger('click');
      await wrapper.get('.kd-hub-review-cancel').trigger('click');
      expect(wrapper.findAll('.kd-hub-tag-pill')).toHaveLength(22);
      await wrapper.get('.kd-hub-tag-review').trigger('click');
      await wrapper.get('[aria-label="移除标签 原标签1"]').trigger('click');
      expect(wrapper.get('.kd-hub-review-save').attributes('disabled')).toBeDefined();
      await wrapper.get('[aria-label="移除标签 原标签3"]').trigger('click');
      expect(update).not.toHaveBeenCalled();
      await wrapper.get('.kd-hub-review-save').trigger('click');
      expect(update).toHaveBeenCalledExactlyOnceWith('c1', { tags: tags.filter((_, i) => i !== 1 && i !== 3) });
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });


  it.each(['android','escape'])('%s 返回逐层退出菜单和标签编辑，不触发保存，归焦后再关闭档案', async mode => {
    const store = setupHub();
    const update = vi.spyOn(store, 'updateCharacterPrompt').mockResolvedValue(undefined);
    const wrapper = mount(CharacterHubModal, { attachTo: document.body });
    const back = async () => {
      if (mode === 'android') expect(requestTopDialogClose()).toBe(true);
      else document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
      await flushPromises();
    };
    try {
      await flushPromises();
      for (const item of wrapper.findAll('.kd-hub-dropdown-wrap > button')) {
        await item.trigger('click');
        expect(wrapper.find('[role=menu]').exists()).toBe(true);
        await back();
        expect(store.characterHubOpen).toBe(true);
        expect(wrapper.find('[role=menu]').exists()).toBe(false);
        expect(document.activeElement).toBe(item.element);
      }
      await wrapper.get('.kd-hub-tag-add').trigger('click');
      await wrapper.get('.kd-hub-tag-input').setValue('不应保存');
      await back();
      expect(wrapper.find('.kd-hub-tag-input').exists()).toBe(false);
      expect(store.characterHubOpen).toBe(true);
      expect(update).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(wrapper.get('.kd-hub-tag-add').element);
      await back();
      expect(store.characterHubOpen).toBe(false);
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });

  it('档案读取失败时阻止替换标签，重试后可恢复', async () => {
    setupHub();
    vi.mocked(getCharacterOverview).mockRejectedValueOnce(new Error('不可用'));
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      expect(wrapper.find('.kd-hub-tag-add').exists()).toBe(false);
      expect(wrapper.get('[role=alert]').text()).toContain('重试');
      await wrapper.get('[role=alert] button').trigger('click');
      await flushPromises();
      expect(wrapper.get('.kd-hub-tags-row').text()).toContain('深海');
      expect(wrapper.find('[role=alert]').exists()).toBe(false);
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });

  it('详情失败不能用删减的列表字段编辑或导出 JSON；重试后只导出完整最新卡片', async () => {
    const store = setupHub();
    const save = vi.spyOn(files,'saveExportFile').mockResolvedValue({ saved: false, fileName: '', locationLabel: '', via: 'browser' });
    vi.mocked(store.fetchCharacterDetail).mockResolvedValue(null);
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      await wrapper.get('#kd-hub-tab-overview').trigger('click');
      await flushPromises();
      expect(wrapper.find('.kd-ov-meta-row button').exists()).toBe(false);
      const exportCard = async () => {
        await wrapper.get('.kd-hub-dropdown-wrap button').trigger('click');
        await wrapper.get('.kd-hub-menu-item:nth-child(2)').trigger('click');
        await flushPromises();
      };
      await exportCard();
      expect(save).not.toHaveBeenCalled();
      vi.mocked(store.fetchCharacterDetail).mockResolvedValue({ ...store.characters[0], data_raw: { tags: ['陈旧'] } });
      await wrapper.get('[role=alert] button').trigger('click');
      await vi.waitFor(() => expect(wrapper.find('.kd-ov-meta-row button').exists()).toBe(true));
      const raw = { name: '塞壬', tags: ['现有'], greeting: '随卡内容' };
      vi.mocked(store.fetchCharacterDetail).mockResolvedValue({ ...store.characters[0], data_raw: raw });
      await exportCard();
      expect(save).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('.json'), JSON.stringify(raw,null,2));
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });

  it('删除角色等待确认时切到另一档案又切回，旧确认不能继续', async () => {
    const store = setupHub();
    store.characters.push({ ...store.characters[0], id: 'c2', chara_name: '旅人' });
    let decide: ((value:boolean)=>void) | undefined;
    const confirmation = new Promise<boolean>(resolve => { decide = resolve; });
    const ask = vi.spyOn(feedback,'askConfirm').mockReturnValue(confirmation);
    const remove = vi.spyOn(store,'deleteCharacter').mockResolvedValue();
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      const button = wrapper.get('.kd-hub-act-btn.danger');
      await button.trigger('click');
      await button.trigger('click');
      expect(ask).toHaveBeenCalledOnce();
      store.openCharacterHub('c2');
      store.openCharacterHub('c1');
      decide?.(true);
      await flushPromises();
      expect(remove).not.toHaveBeenCalled();
      expect(store.characterHubOpen).toBe(true);
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });

  it('角色删除中防止重复操作，旧删除成功不得关掉新档案或报错', async () => {
    const store = setupHub();
    store.characters.push({ ...store.characters[0], id: 'c2', chara_name: '旅人' });
    let done: (()=>void) | undefined;
    const pending = new Promise<void>(resolve => { done = resolve; });
    vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    const toast = vi.spyOn(feedback,'showToast').mockReturnValue(0);
    const remove = vi.spyOn(store,'deleteCharacter').mockReturnValue(pending);
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      const button = wrapper.get('.kd-hub-act-btn.danger');
      await button.trigger('click');
      await flushPromises();
      expect(button.attributes('disabled')).toBeDefined();
      expect(wrapper.get('.kd-hub-foot .primary').attributes('disabled')).toBeDefined();
      await button.trigger('click');
      expect(remove).toHaveBeenCalledExactlyOnceWith('c1');
      store.openCharacterHub('c2');
      done?.();
      await flushPromises();
      expect(store.characterHubOpen).toBe(true);
      expect(store.characterHubTargetId).toBe('c2');
      expect(toast).not.toHaveBeenCalledWith(expect.stringContaining('删除角色'),expect.anything());
      expect(button.attributes('disabled')).toBeUndefined();
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });

  it('角色删除失败可原地重试，仅当前档案在成功后关闭', async () => {
    const store = setupHub();
    vi.spyOn(feedback,'askConfirm').mockResolvedValue(true);
    vi.spyOn(feedback,'showToast').mockReturnValue(0);
    const remove = vi.spyOn(store,'deleteCharacter').mockRejectedValueOnce(new Error('删除失败')).mockImplementation(async () => {
      store.characters = [];
      store.currentCharacterId = null;
    });
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      const button = wrapper.get('.kd-hub-act-btn.danger');
      await button.trigger('click');
      await flushPromises();
      expect(store.characterHubOpen).toBe(true);
      expect(button.attributes('disabled')).toBeUndefined();
      await button.trigger('click');
      await flushPromises();
      expect(remove).toHaveBeenCalledTimes(2);
      expect(store.characterHubOpen).toBe(false);
    } finally { wrapper.unmount(); vi.restoreAllMocks(); }
  });

  it('当前及其他角色的存档都走删除锁，拒绝后不提示成功也不关闭档案', async () => {
    const store = setupHub();
    const remove = vi.spyOn(store, 'deleteSession').mockResolvedValue(false);
    const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    const toast = vi.spyOn(feedback, 'showToast').mockReturnValue(0);
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      const button = wrapper.get('[aria-label="删除此存档"]');
      await button.trigger('click');
      await flushPromises();
      expect(toast).not.toHaveBeenCalledWith(expect.anything(), 'success');
      store.currentCharacterId = 'c2';
      store.currentSessionId = 's2';
      store.generating = true;
      await button.trigger('click');
      expect(confirm).toHaveBeenCalledOnce();
      store.generating = false;
      await button.trigger('click');
      await flushPromises();
      expect(remove).toHaveBeenCalledTimes(2);
      expect(sessions.deleteSession).not.toHaveBeenCalled();
      expect(store.characterHubOpen).toBe(true);
    } finally {
      wrapper.unmount();
      vi.restoreAllMocks();
    }
  });

  it('当前存档打开失败后再次点存档触发重试，仍失败则保留入口', async () => {
    const store = setupHub();
    const retry = vi.spyOn(store, 'retryDataLoad').mockResolvedValue(undefined);
    store.chatLoadFailure = 'history';
    const wrapper = mount(CharacterHubModal);
    try {
      await flushPromises();
      await vi.waitFor(() => expect(wrapper.find('.kd-hub-sess-body-btn').exists()).toBe(true), { timeout: 5000 });
      await wrapper.get('.kd-hub-sess-body-btn').trigger('click');
      await flushPromises();
      expect(retry).toHaveBeenCalledOnce();
      expect(store.characterHubOpen).toBe(true);
      retry.mockImplementationOnce(async () => { store.chatLoadFailure = null; });
      await wrapper.get('.kd-hub-sess-body-btn').trigger('click');
      await flushPromises();
      expect(store.characterHubOpen).toBe(false);
    } finally {
      wrapper.unmount();
      vi.restoreAllMocks();
    }
  });

  it('展示游玩统计、字数占比与会话摘录，并支持收藏、切页签与跳转存档', async () => {
    const store = setupHub();
    const switchSpy = vi.spyOn(store, 'switchSession').mockResolvedValue(undefined);
    const updateSpy = vi.spyOn(store, 'updateCharacterPrompt').mockResolvedValue(undefined);
    const dupSpy = vi.spyOn(store, 'duplicateCharacter').mockResolvedValue({
      ...store.characters[0],
      id: 'c2',
      chara_name: '塞壬（副本）',
    });

    const wrapper = mount(CharacterHubModal);
    await flushPromises();

    // 1. 统计 KPI 与比例条
    const text = wrapper.text();
    expect(text).toContain('塞壬');
    expect(text).toContain('53分钟');
    expect(text).toContain('10万字');
    expect(text).toContain('58 条消息');
    expect(text).toContain('角色 99%');
    expect(text).toContain('用户 1%');
    expect(text).toContain('夜潮退去，灯塔的暖光落在湿润的礁石边。');
    expect(text).toContain('31 条消息');
    expect(text).toContain('1.5 MB');

    // 2. 收藏与置顶合一
    const favBtn = wrapper.findAll('.kd-hub-act-btn').find((b) => b.text().includes('收藏'))!;
    await favBtn.trigger('click');
    expect(store.pinnedCharacterIds).toContain('c1');

    // 3. 复制角色卡
    const dupBtn = wrapper.findAll('.kd-hub-act-btn').find((b) => b.text().includes('复制'))!;
    await dupBtn.trigger('click');
    expect(dupSpy).toHaveBeenCalledWith('c1');

    // 4. 移除标签持久化
    await wrapper.find('.kd-hub-tag-rm').trigger('click');
    expect(updateSpy).toHaveBeenCalledWith('c1', { tags: ['奇幻'] });

    // 5. 键盘方向键切换页签（次级页签为异步懒加载，等待 chunk 就绪）
    const tabs = wrapper.findAll('[role="tab"]');
    expect(tabs[0].attributes('aria-selected')).toBe('true');
    await tabs[0].trigger('keydown', { key: 'ArrowRight' });
    expect(tabs[1].attributes('aria-selected')).toBe('true');
    await vi.waitFor(() => {
      expect(wrapper.text()).toContain('角色卡内嵌世界书');
    });

    // 切回存档页并点开会话
    await tabs[0].trigger('click');
    await vi.waitFor(() => expect(wrapper.find('.kd-hub-sess-body-btn').exists()).toBe(true), { timeout: 5000 });
    await wrapper.find('.kd-hub-sess-body-btn').trigger('click');
    await flushPromises();
    expect(store.characterHubOpen).toBe(false);
    expect(switchSpy).not.toHaveBeenCalled(); // 已是当前会话 s1，不冗余重切
  });
});

it('编辑标签时输入法组合回车不应提前提交，确认后按原角色提交一次', async () => {
  setActivePinia(createPinia());
  const update = vi.spyOn(useAppStore(), 'updateCharacterPrompt').mockResolvedValue(undefined);
  const tags = mount(CharacterTags, { props: { id: 'a', tags: ['夏'], disabled: false, saving: false } });
  await tags.get('.kd-hub-tag-add').trigger('click');
  await tags.get('input').setValue(' 冬 ');
  await tags.get('input').trigger('keydown.enter', { isComposing: true });
  expect(update).not.toHaveBeenCalled();
  await tags.get('input').trigger('keydown.enter');
  await flushPromises();
  expect(update).toHaveBeenCalledExactlyOnceWith('a', { tags: ['夏', '冬'] });
  expect(tags.emitted('saved')).toEqual([[['夏', '冬']]]);
  tags.unmount();
});

it('档案导出模块按已选会话保存 JSONL，取回角色详情前切目标则停止导出', async () => {
  const save = vi.spyOn(files, 'saveExportFile').mockResolvedValue({ saved:false, fileName:'', locationLabel:'', via:'browser' });
  const jsonl = vi.spyOn(files, 'saveJsonlFile').mockResolvedValue({ saved:false, fileName:'', locationLabel:'', via:'browser' });
  const text = vi.spyOn(sessions, 'exportChatJsonl').mockResolvedValue('合成会话');
  try {
    await exportHubSession({id:'s1',character_name:'林中',title:'海边'},'jsonl');
    expect(text).toHaveBeenCalledWith('s1');
    expect(jsonl).toHaveBeenCalledExactlyOnceWith('林中-海边.jsonl','合成会话');
    const card = { id:'c1', name:'林中', chara_name:'林中', description:'', file_path:'', avatar_path:null, created_at:'' };
    let active = true;
    const load = async () => {
      active = false;
      return {...card, data_raw:{name:'旧卡'}};
    };
    await exportCardJson(card,load,()=>active);
    expect(save).not.toHaveBeenCalled();
  } finally { vi.restoreAllMocks(); }
});
