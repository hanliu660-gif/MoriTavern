// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import BranchTreeModal from './BranchTreeModal.vue';
import { useAppStore } from '../store';
import * as api from '../api/phase3';

vi.mock('../api/phase3', () => ({
  getSessionBranchTree: vi.fn(),
  updateSessionBranchMeta: vi.fn(),
  fetchCleanChatExport: vi.fn(),
}));

describe('BranchTreeModal', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    store.currentSessionId = 's1';
    vi.mocked(api.getSessionBranchTree).mockResolvedValue([
      {
        id: 's1',
        character_id: 'c1',
        title: '主线剧情',
        created_at: '2026-12-05T10:00:00Z',
        updated_at: '2026-12-05T10:00:00Z',
        parent_session_id: null,
        fork_from_message_id: null,
        branch_label: '',
        starred: false,
        depth: 0,
        message_count: 12,
        char_count: 15200,
      },
      {
        id: 's2',
        character_id: 'c1',
        title: '雨夜分支',
        created_at: '2026-12-05T11:00:00Z',
        updated_at: '2026-12-05T11:00:00Z',
        parent_session_id: 's1',
        fork_from_message_id: 6,
        branch_label: '真结局',
        starred: true,
        depth: 1,
        message_count: 18,
        char_count: 23400,
      },
    ]);
    vi.mocked(api.updateSessionBranchMeta).mockResolvedValue({ branch_label: '', starred: true });
  });

  it('renders nested branches, counts, and toggles star', async () => {
    const wrapper = mount(BranchTreeModal);
    await flushPromises();

    expect(wrapper.text()).toContain('主线剧情');
    expect(wrapper.text()).toContain('雨夜分支');
    expect(wrapper.text()).toContain('真结局');
    expect(wrapper.text()).toContain('1.5万字');

    const starBtn = wrapper.findAll('.kd-bt-btn').find((b) => b.text() === '☆');
    if (!starBtn) throw new Error('missing star button');
    await starBtn.trigger('click');
    await flushPromises();
    expect(api.updateSessionBranchMeta).toHaveBeenCalledWith('s1', { starred: true });
  });
});
