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
  updateGroupChat: vi.fn(),
}));

describe('GroupChatBar', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    store.currentSessionId = 'sg-1';
  });

  const group = (session_id: string) => ({
    group: {
      session_id, name: session_id, member_ids: ['c1', 'c2'], muted_ids: [],
      strategy: 'natural' as const, next_speaker_id: null, last_speaker_id: null, updated_at: '',
    },
    members: [{ id: 'c1', name: session_id, chara_name: session_id, avatar_file: null, muted: false }],
  });

  it.each(['成员读取', '点将'])('%s 的旧回包不覆盖后来打开的群聊', async mode => {
    const store = useAppStore();
    let release!: (value: ReturnType<typeof group>) => void;
    const delayed = new Promise<ReturnType<typeof group>>(resolve => { release = resolve; });
    vi.mocked(api.getSessionGroupChat).mockImplementation(async id => group(id));
    if (mode === '成员读取') vi.mocked(api.getSessionGroupChat).mockReturnValueOnce(delayed);
    else vi.mocked(api.setGroupNextSpeaker).mockReturnValueOnce(delayed);
    const bar = mount(GroupChatBar);
    try {
      await flushPromises();
      if (mode === '点将') await bar.get('.kd-gbar-pill').trigger('click');
      store.chatRevision++;
      store.currentSessionId = 'sg-2';
      await flushPromises();
      release(group('sg-1'));
      await flushPromises();
      expect(bar.get('.kd-gbar-name').text()).toBe('sg-2');
    } finally { bar.unmount(); }
  });

  it('会话不可用时拒绝点将、背景切换和接话，再次可用后恢复操作', async () => {
    const store = useAppStore();
    vi.mocked(api.getSessionGroupChat).mockResolvedValue(group('sg-1'));
    store.chatLoadFailure = 'history';
    const reply = vi.spyOn(store, 'triggerGroupReply').mockResolvedValue({ accepted: true });
    const bar = mount(GroupChatBar);
    try {
      await flushPromises();
      for (const item of bar.findAll('.kd-gbar-pill, .kd-gbar-role, .kd-gbar-act.primary')) {
        expect(item.attributes('disabled')).toBeDefined();
      }
      expect(reply).not.toHaveBeenCalled();
      store.chatLoadFailure = null;
      await flushPromises();
      expect(bar.get('.kd-gbar-pill').attributes('disabled')).toBeUndefined();
    } finally { bar.unmount(); }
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

    // Quick toggle c2 to 仅背景 directly from the bar
    vi.mocked(api.updateGroupChat).mockResolvedValue({
      group: { ...group, muted_ids: ['c2'], next_speaker_id: null },
      members: [members[0], { ...members[1], muted: true }],
    });
    const roleBtns = wrapper.findAll('.kd-gbar-role');
    await roleBtns[1].trigger('click');
    await flushPromises();
    expect(api.updateGroupChat).toHaveBeenCalledWith(
      'sg-1',
      expect.objectContaining({ muted_ids: ['c2'], generation_mode: 'append_disabled' }),
    );
  });
});
