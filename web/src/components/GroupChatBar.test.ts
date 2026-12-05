// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import GroupChatBar from './GroupChatBar.vue';
import { useAppStore } from '../store';
import * as api from '../api/phase4';

vi.mock('../api/phase4', () => ({
  getSessionGroupChat: vi.fn(),
  setGroupNextSpeaker: vi.fn(),
}));

describe('GroupChatBar', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    store.currentSessionId = 'sg-1';
  });

  it('renders nothing for non-group sessions', async () => {
    vi.mocked(api.getSessionGroupChat).mockResolvedValue({ group: null, members: [] });
    const wrapper = mount(GroupChatBar);
    await flushPromises();
    expect(wrapper.find('.kd-gbar').exists()).toBe(false);
  });

  it('renders member pills, lets user pick next speaker, and triggers reply', async () => {
    const group: api.GroupChatConfig = {
      session_id: 'sg-1',
      name: '深夜茶话会',
      member_ids: ['c1', 'c2'],
      muted_ids: [],
      strategy: 'natural',
      next_speaker_id: null,
      last_speaker_id: null,
      updated_at: '2026-12-06T01:00:00Z',
    };
    const members: api.GroupMemberView[] = [
      { id: 'c1', name: '林雾', chara_name: '林雾', avatar_file: null, muted: false },
      { id: 'c2', name: '苏棠', chara_name: '苏棠', avatar_file: null, muted: false },
    ];
    vi.mocked(api.getSessionGroupChat).mockResolvedValue({ group, members });
    vi.mocked(api.setGroupNextSpeaker).mockResolvedValue({
      group: { ...group, next_speaker_id: 'c2' },
      members,
    });

    const store = useAppStore();
    const spyTrigger = vi.spyOn(store, 'triggerGroupReply').mockResolvedValue({ accepted: true });

    const wrapper = mount(GroupChatBar);
    await flushPromises();

    expect(wrapper.find('.kd-gbar').exists()).toBe(true);
    expect(wrapper.text()).toContain('群聊 · 2人');
    expect(wrapper.text()).toContain('林雾');
    expect(wrapper.text()).toContain('苏棠');

    const pills = wrapper.findAll('.kd-gbar-pill');
    await pills[1].trigger('click');
    await flushPromises();
    expect(api.setGroupNextSpeaker).toHaveBeenCalledWith('sg-1', 'c2');

    const replyBtn = wrapper.findAll('.kd-gbar-act').find((b) => b.text().includes('接话'));
    if (!replyBtn) throw new Error('missing reply trigger button');
    await replyBtn.trigger('click');
    await flushPromises();
    expect(spyTrigger).toHaveBeenCalledTimes(1);
  });
});
