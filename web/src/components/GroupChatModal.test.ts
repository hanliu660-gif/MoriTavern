// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import GroupChatModal from './GroupChatModal.vue';
import { useComposerDraftsStore } from '../stores/composerDrafts';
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
    vi.spyOn(store, 'selectCharacter').mockResolvedValue(undefined);
    vi.spyOn(store, 'switchSession').mockResolvedValue(undefined);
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

  const row: api.GroupChatListItem = {
    character_id: 'c2', session_id: 'sg-2', name: '分组二', member_ids: ['c1', 'c2'],
    strategy: 'natural', muted_ids: [], updated_at: '', members: [], next_speaker_id: null, last_speaker_id: null,
  };

  it('有过群聊时先列出可继续的会话，搜索成员后能新建，切页保留选择和名称', async () => {
    vi.mocked(api.listGroupChats).mockResolvedValueOnce([row]);
    const panel = mount(GroupChatModal);
    try {
      await flushPromises();
      expect(panel.get('.kd-gc-row').text()).toContain(row.name);
      const [create, list] = panel.findAll('.kd-gc-tab');
      await create.trigger('click');
      await panel.get('input[aria-label="搜索角色"]').setValue('苏');
      expect(panel.findAll('.kd-gc-char')).toHaveLength(1);
      await panel.get('.kd-gc-char').trigger('click');
      await panel.get('input[aria-label="群聊名称"]').setValue('新茶会');
      await list.trigger('click');
      await create.trigger('click');
      expect((panel.get('input[aria-label="群聊名称"]').element as HTMLInputElement).value).toBe('新茶会');
      expect(panel.findAll('.kd-gc-mute-btn')).toHaveLength(2);
      expect(panel.get('.sv-btn-fill').attributes('disabled')).toBeUndefined();
    } finally { panel.unmount(); }
  });

  it('当前群与新群各自编辑，保留已保存的舞台、发言人以及未提交的改动', async () => {
    const current: api.GroupChatConfig = {
      ...row, session_id: 's1', stage_prompt: '  原有场景  ', next_speaker_id: 'c2', muted_ids: ['c1'],
    };
    vi.mocked(api.getSessionGroupChat).mockResolvedValue({ group: current, members: [] });
    vi.mocked(api.updateGroupChat).mockResolvedValue({ group: current, members: [] });
    const panel = mount(GroupChatModal);
    try {
      await flushPromises();
      const [create, , edit] = panel.findAll('.kd-gc-tab');
      await panel.get('input[aria-label="群聊名称"]').setValue('编辑过的名字');
      await create.trigger('click');
      expect((panel.get('input[aria-label="群聊名称"]').element as HTMLInputElement).value).toBe('');
      expect((panel.get('#kd-gc-stage-create').element as HTMLTextAreaElement).value).toBe('');
      expect(panel.findAll('.kd-gc-mute-btn')).toHaveLength(1);
      await panel.get('input[aria-label="群聊名称"]').setValue('准备新建的群');
      await edit.trigger('click');
      await panel.get('.sv-btn-fill').trigger('click');
      await flushPromises();
      expect(api.updateGroupChat).toHaveBeenCalledWith('s1', expect.objectContaining({
        name: '编辑过的名字', stage_prompt: '  原有场景  ', member_ids: ['c1', 'c2'],
        muted_ids: ['c1'], next_speaker_id: 'c2',
      }));
      expect(api.createGroupChat).not.toHaveBeenCalled();
    } finally { panel.unmount(); }
  });

  it('移除开场角色时改用仍在群内的角色，不会提交已经移除的卡', async () => {
    const store = useAppStore();
    store.characters.push({ ...store.characters[0], id: 'c3', name: '安', chara_name: '安' });
    const panel = mount(GroupChatModal);
    try {
      await flushPromises();
      await panel.get('[aria-label="加入苏棠"]').trigger('click');
      await panel.get('[aria-label="加入安"]').trigger('click');
      await panel.get('select[aria-label="开场白来源"]').setValue('member');
      await panel.get('[aria-label="移除林雾"]').trigger('click');
      await panel.get('.sv-btn-fill').trigger('click');
      expect(api.createGroupChat).toHaveBeenCalledWith(expect.objectContaining({
        member_ids: ['c2', 'c3'], greeting_character_id: 'c2',
      }));
    } finally { panel.unmount(); }
  });

  it('群成员卡缺失时会提示，不静默删除也不提交无效成员', async () => {
    vi.mocked(api.getSessionGroupChat).mockResolvedValue({
      group: { ...row, session_id: 's1', member_ids: ['c1', 'c2', 'c3'] }, members: [],
    });
    const panel = mount(GroupChatModal);
    try {
      await flushPromises();
      expect(panel.text()).toContain('找不到 1 张成员卡');
      expect(panel.get('.sv-btn-fill').attributes('disabled')).toBeDefined();
      await panel.get('[aria-label="移除缺失的成员卡"]').trigger('click');
      expect(panel.get('.sv-btn-fill').attributes('disabled')).toBeUndefined();
      expect(api.updateGroupChat).not.toHaveBeenCalled();
    } finally { panel.unmount(); }
  });

  it('仅背景成员不会被当作可以发言的角色', async () => {
    const panel = mount(GroupChatModal);
    try {
      await flushPromises();
      await panel.get('[aria-label="加入苏棠"]').trigger('click');
      for (const mute of panel.findAll('.kd-gc-mute-btn')) await mute.trigger('click');
      expect(panel.text()).toContain('至少让 1 位角色发言');
      expect(panel.get('.sv-btn-fill').attributes('disabled')).toBeDefined();
      await panel.get('.kd-gc-mute-btn').trigger('click');
      expect(panel.get('.sv-btn-fill').attributes('disabled')).toBeUndefined();
    } finally { panel.unmount(); }
  });

  it('群聊直达指定会话，失败后保留原界面，没有第二次切换', async () => {
    const store = useAppStore();
    vi.mocked(api.listGroupChats).mockResolvedValueOnce([row]);
    vi.mocked(store.selectCharacter).mockImplementationOnce(async () => {
      store.currentCharacterId = 'c2';
      store.currentSessionId = 'sg-2';
      store.chatLoadFailure = 'history';
    });
    const close = vi.spyOn(store, 'closeGroupChat');
    const panel = mount(GroupChatModal);
    try {
      await flushPromises();
      await panel.findAll('.kd-gc-tab')[1].trigger('click');
      await panel.get('.kd-gc-row').trigger('click');
      await flushPromises();
      expect(store.selectCharacter).toHaveBeenCalledWith('c2', { sessionId: 'sg-2' });
      expect(store.switchSession).not.toHaveBeenCalled();
      expect(close).not.toHaveBeenCalled();
    } finally { panel.unmount(); }
  });

  it('群聊资料未加载时不可保存当前空表单，失败后显示重试入口', async () => {
    vi.mocked(api.getSessionGroupChat).mockRejectedValueOnce(new Error('断开'));
    const panel = mount(GroupChatModal);
    try {
      await flushPromises();
      await panel.findAll('.kd-gc-tab')[1].trigger('click');
      expect(panel.text()).not.toContain('还没有创建过群聊');
      const retry = panel.findAll('button').find(b => b.text().includes('重试'));
      if (!retry) throw new Error('缺少重试按钮');
      await retry.trigger('click');
      await flushPromises();
      expect(api.getSessionGroupChat).toHaveBeenCalledTimes(2);
    } finally { panel.unmount(); }
  });

  it('确认删除群聊时切换过会话，旧确认失效', async () => {
    const store = useAppStore();
    const feedback = await import('../composables/useFeedback');
    const confirm = vi.spyOn(feedback, 'askConfirm').mockImplementation(async () => {
      store.chatRevision++;
      return true;
    });
    vi.mocked(api.listGroupChats).mockResolvedValueOnce([row]);
    const panel = mount(GroupChatModal);
    try {
      await flushPromises();
      await panel.findAll('.kd-gc-tab')[1].trigger('click');
      await panel.get('.kd-gc-del-btn').trigger('click');
      await flushPromises();
      expect(confirm).toHaveBeenCalledOnce();
      expect(api.deleteGroupChat).not.toHaveBeenCalled();
    } finally { panel.unmount(); confirm.mockRestore(); }
  });

  it.each([true, false])('删除群配置后按实际会话删除结果 %s 处理草稿和提示', async deleted => {
    const drafts = useComposerDraftsStore();
    drafts.setChatText(drafts.chatDraft('c2', 'sg-2'), '待发草稿');
    const feedback = await import('../composables/useFeedback');
    const confirm = vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    const toast = vi.spyOn(feedback, 'showToast').mockReturnValue(0);
    vi.mocked(api.listGroupChats).mockResolvedValueOnce([row]);
    vi.mocked(api.deleteGroupChat).mockResolvedValueOnce({ removed: true, session_deleted: deleted });
    const panel = mount(GroupChatModal);
    try {
      await flushPromises();
      await panel.findAll('.kd-gc-tab')[1].trigger('click');
      await panel.get('.kd-gc-del-btn').trigger('click');
      await flushPromises();
      expect(api.deleteGroupChat).toHaveBeenCalledWith('sg-2', undefined, true);
      expect(drafts.chatDraft('c2', 'sg-2').text).toBe(deleted ? '' : '待发草稿');
      expect(toast).toHaveBeenCalledWith(expect.any(String), deleted ? 'success' : 'error');
    } finally { panel.unmount(); confirm.mockRestore(); toast.mockRestore(); }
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

    // Mark c2 as 仅背景 (worldbook/background card), fill stage_prompt, toggle merge_worldbooks off
    const muteBtns = wrapper.findAll('.kd-gc-mute-btn');
    expect(muteBtns.length).toBe(2);
    await muteBtns[1].trigger('click');
    await flushPromises();
    expect(muteBtns[1].text()).toContain('仅背景');

    await wrapper.find('#kd-gc-stage-create').setValue('午后甜品店包厢聚会');
    await wrapper.find('.kd-gc-wb-toggle input[type="checkbox"]').setValue(false);
    await flushPromises();

    await wrapper.find('.sv-btn-fill').trigger('click');
    await flushPromises();
    expect(api.createGroupChat).toHaveBeenCalledWith(
      expect.objectContaining({
        member_ids: ['c1', 'c2'],
        muted_ids: ['c2'],
        strategy: 'ensemble',
        generation_mode: 'append_disabled',
        stage_prompt: '午后甜品店包厢聚会',
        merge_worldbooks: false,
      }),
    );
  });

  it('lets user choose which single character to keep when converting group chat to single chat', async () => {
    vi.mocked(api.getSessionGroupChat).mockResolvedValue({
      group: {
        session_id: 's1',
        name: '合卡测试群',
        member_ids: ['c1', 'c2'],
        muted_ids: [],
        strategy: 'ensemble',
        generation_mode: 'append_disabled',
        next_speaker_id: null,
        last_speaker_id: null,
        updated_at: '2026-12-06T01:00:00Z',
      },
      members: [
        { id: 'c1', name: '林雾', chara_name: '林雾', avatar_file: null, muted: false },
        { id: 'c2', name: '苏棠', chara_name: '苏棠', avatar_file: null, muted: false },
      ],
    });
    vi.mocked(api.deleteGroupChat).mockResolvedValue({ removed: true, character_id: 'c2' });
    const drafts = useComposerDraftsStore();
    const draft = drafts.chatDraft('c1', 's1');
    drafts.setChatText(draft, '保留的文字');
    drafts.setChatAttachments(draft, [new File(['a'], '附件.txt')]);

    const wrapper = mount(GroupChatModal);
    await flushPromises();

    const openConvertBtn = wrapper.findAll('button').find((b) => b.text().includes('转为单人聊'));
    if (!openConvertBtn) throw new Error('missing convert button');
    await openConvertBtn.trigger('click');
    await flushPromises();

    const keepSelect = wrapper.find('.kd-gc-convert-box select');
    await keepSelect.setValue('c2');
    const confirmBtn = wrapper.find('.kd-gc-convert-box .sv-btn.primary');
    await confirmBtn.trigger('click');
    await flushPromises();

    expect(api.deleteGroupChat).toHaveBeenCalledWith('s1', 'c2');
    expect(drafts.chatDraft('c2', 's1')).toBe(draft);
    expect(drafts.chatDraft('c1', 's1').text).toBe('');
    expect(draft.attachments).toHaveLength(1);
  });
});
