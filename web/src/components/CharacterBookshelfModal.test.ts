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
});
