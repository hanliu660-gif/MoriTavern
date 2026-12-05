// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import GroupChatModal from './GroupChatModal.vue';
import { useAppStore } from '../store';
import * as api from '../api/phase4';

vi.mock('../api/phase4', () => ({
  listGroupChats: vi.fn(),
  getSessionGroupChat: vi.fn(),
  createGroupChat: vi.fn(),
  updateGroupChat: vi.fn(),
  deleteGroupChat: vi.fn(),
  setGroupNextSpeaker: vi.fn(),
}));

describe('GroupChatModal', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    const store = useAppStore();
    store.characters = [
      { id: 'c1', chara_name: '林雾', name: '林雾', description: '学院侦探', first_mes: '你好', file_path: '', avatar_path: null, created_at: '2026-12-06T01:00:00Z' },
      { id: 'c2', chara_name: '苏棠', name: '苏棠', description: '图书馆管理员', first_mes: '欢迎', file_path: '', avatar_path: null, created_at: '2026-12-06T01:00:00Z' },
    ];
    store.currentCharacterId = 'c1';
    store.currentSessionId = 's1';
    vi.mocked(api.listGroupChats).mockResolvedValue([]);
    vi.mocked(api.getSessionGroupChat).mockResolvedValue({ group: null, members: [] });
    vi.mocked(api.createGroupChat).mockResolvedValue({
      session: { id: 'sg-1', character_id: 'c1', title: '【群聊】晚茶会' },
      group: {
        session_id: 'sg-1',
        name: '晚茶会',
        member_ids: ['c1', 'c2'],
        muted_ids: [],
        strategy: 'natural',
        next_speaker_id: null,
        last_speaker_id: null,
        updated_at: '2026-12-06T01:00:00Z',
      },
      members: [
        { id: 'c1', name: '林雾', chara_name: '林雾', avatar_file: null, muted: false },
        { id: 'c2', name: '苏棠', chara_name: '苏棠', avatar_file: null, muted: false },
      ],
    });
  });

  it('lists characters and enables creating a group once 2+ members are selected', async () => {
    const wrapper = mount(GroupChatModal);
    await flushPromises();

    expect(wrapper.text()).toContain('多角色群聊');
    expect(wrapper.text()).toContain('林雾');
    expect(wrapper.text()).toContain('苏棠');

    const createBtn = wrapper.find('.sv-btn-fill');
    expect(createBtn.attributes('disabled')).toBeDefined();

    const memberBtns = wrapper.findAll('.kd-gc-char');
    expect(memberBtns.length).toBeGreaterThanOrEqual(2);
    // c1 is pre-selected by default when currentCharacterId === 'c1'; pick c2 to reach 2 members
    await memberBtns[1].trigger('click');
    await flushPromises();

    expect(wrapper.find('.sv-btn-fill').attributes('disabled')).toBeUndefined();
  });
});
