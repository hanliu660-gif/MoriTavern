// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import CharacterHubModal from './CharacterHubModal.vue';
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

  it('展示游玩统计、字数占比与会话摘录，并支持收藏、切页签与跳转存档', async () => {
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
    await wrapper.find('.kd-hub-sess-body-btn').trigger('click');
    await flushPromises();
    expect(store.characterHubOpen).toBe(false);
    expect(switchSpy).not.toHaveBeenCalled(); // 已是当前会话 s1，不冗余重切
  });
});
