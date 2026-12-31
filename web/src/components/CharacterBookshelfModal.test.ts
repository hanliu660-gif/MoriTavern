// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import CharacterBookshelfModal from './CharacterBookshelfModal.vue';
import { useAppStore } from '../store';
import * as api from '../api/phase3';

vi.mock('../api/phase3', () => ({
  getCharacterBookshelf: vi.fn(),
}));

describe('CharacterBookshelfModal', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    const store = useAppStore();
    store.characters = [
      {
        id: 'c1',
        name: 'cornflower',
        chara_name: '矢车菊',
        description: '温柔的蓝眸少女',
        file_path: '',
        avatar_path: null,
        created_at: '2026-12-05T10:00:00Z',
      },
    ];
    vi.mocked(api.getCharacterBookshelf).mockResolvedValue([
      {
        character_id: 'c1',
        session_count: 3,
        message_count: 42,
        total_chars: 18500,
        last_played_at: '2026-12-05T12:00:00Z',
        tags: ['奇幻', '日常'],
      },
    ]);
  });

  it('renders cover cards with word stats and tag filters', async () => {
    const wrapper = mount(CharacterBookshelfModal);
    await flushPromises();

    expect(wrapper.text()).toContain('矢车菊');
    expect(wrapper.text()).toContain('1.9万字');
    expect(wrapper.text()).toContain('3线');
    expect(wrapper.text()).toContain('奇幻');
  });

  it('展示所有标签，优先采用最新编辑的列表并去除失效筛选', async () => {
    const store = useAppStore();
    const tags = Array.from({ length: 20 }, (_, i) => '标签' + (i + 1));
    store.characters[0].tags = [...tags, '  标签20 ', ''];
    store.characters.push({ ...store.characters[0], id: 'c2', tags: ['蓝羽'] });
    const wrapper = mount(CharacterBookshelfModal);
    await flushPromises();
    try {
      const filters = wrapper.findAll('.kd-bs-tag');
      expect(filters).toHaveLength(22);
      expect(wrapper.text()).not.toContain('奇幻');
      const last = filters.find(b => b.text() === '标签20');
      expect(last).toBeDefined();
      await last?.trigger('click');
      expect(wrapper.findAll('.kd-bs-card')).toHaveLength(1);
      expect(wrapper.get('.kd-bs-card-tags').text()).toContain('标签20');
      store.characters[0].tags = ['新标签'];
      await flushPromises();
      expect(wrapper.findAll('.kd-bs-card')).toHaveLength(2);
      expect(wrapper.text()).toContain('新标签');
    } finally { wrapper.unmount(); }
  });

  it('书架统计加载失败可重试，保留可用角色且不显示假零值', async () => {
    vi.mocked(api.getCharacterBookshelf).mockRejectedValueOnce(new Error('读取失败'));
    const wrapper = mount(CharacterBookshelfModal);
    await flushPromises();
    try {
      expect(wrapper.text()).toContain('矢车菊');
      expect(wrapper.text()).not.toMatch(/新开档|尚未开聊|0线/);
      expect(wrapper.get('[role=alert]').text()).toContain('重试');
      await wrapper.get('[role=alert] button').trigger('click');
      await flushPromises();
      expect(wrapper.text()).toContain('1.9万字');
      expect(wrapper.find('[role=alert]').exists()).toBe(false);
    } finally { wrapper.unmount(); }
  });

  it('键盘可达的角色入口在生成中不可切换，失败时保留书架并可重试', async () => {
    const store = useAppStore();
    store.generating = true;
    const select = vi.spyOn(store, 'selectCharacter').mockRejectedValueOnce(new Error('失败')).mockImplementation(async () => {
      store.currentCharacterId = 'c1';
    });
    const close = vi.spyOn(store, 'closeBookshelf');
    const wrapper = mount(CharacterBookshelfModal);
    await flushPromises();
    try {
      const open = wrapper.get('button.kd-bs-open');
      expect(open.attributes('disabled')).toBeDefined();
      expect(open.attributes('aria-label')).toContain('矢车菊');
      store.generating = false;
      await flushPromises();
      await open.trigger('click');
      await flushPromises();
      expect(close).not.toHaveBeenCalled();
      expect(wrapper.get('[role=alert]').text()).toContain('重试');
      await open.trigger('click');
      await flushPromises();
      expect(select).toHaveBeenCalledTimes(2);
      expect(close).toHaveBeenCalledOnce();
    } finally { wrapper.unmount(); }
  });
});
