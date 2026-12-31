// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import * as feedback from '../composables/useFeedback';
import * as sessions from '../api/sessions';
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

  it('分支树不绕过删除锁，拒绝时不刷新也不提示成功', async () => {
    const store = useAppStore();
    const remove = vi.spyOn(store, 'deleteSession').mockResolvedValue(false);
    const direct = vi.spyOn(sessions, 'deleteSession').mockResolvedValue(undefined);
    vi.spyOn(store, 'loadSessions').mockResolvedValue(undefined);
    vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    const toast = vi.spyOn(feedback, 'showToast').mockReturnValue(0);
    const wrapper = mount(BranchTreeModal);
    try {
      await flushPromises();
      await wrapper.findAll('.kd-bt-del')[1].trigger('click');
      await flushPromises();
      expect(remove).toHaveBeenCalledWith('s2');
      expect(direct).not.toHaveBeenCalled();
      expect(api.getSessionBranchTree).toHaveBeenCalledOnce();
      expect(toast).not.toHaveBeenCalledWith(expect.anything(), 'success');
    } finally {
      wrapper.unmount();
      vi.restoreAllMocks();
    }
  });

  it('分支读取失败留在树中，点当前分支重试成功后关闭', async () => {
    const store = useAppStore();
    const close = vi.spyOn(store, 'closeBranchTree');
    const retry = vi.spyOn(store, 'retryDataLoad').mockResolvedValue(undefined);
    store.chatLoadFailure = 'history';
    const panel = mount(BranchTreeModal);
    try {
      await flushPromises();
      await panel.get('.kd-bt-main').trigger('click');
      await flushPromises();
      expect(retry).toHaveBeenCalledOnce();
      expect(close).not.toHaveBeenCalled();
      retry.mockImplementationOnce(async () => { store.chatLoadFailure = null; });
      await panel.get('.kd-bt-main').trigger('click');
      await flushPromises();
      expect(close).toHaveBeenCalledOnce();
    } finally { panel.unmount(); }
  });

  it('换角后不显示原角色的分支，迟到的旧请求不覆盖新树', async () => {
    const store = useAppStore();
    let release!: (nodes: api.BranchTreeNode[]) => void;
    const old = new Promise<api.BranchTreeNode[]>(resolve => { release = resolve; });
    const node = (await api.getSessionBranchTree('c1'))[0];
    vi.mocked(api.getSessionBranchTree).mockReturnValueOnce(old).mockResolvedValueOnce([
      { ...node, id: 'other', character_id: 'c2', title: '另一条线' },
    ]);
    const panel = mount(BranchTreeModal);
    try {
      store.currentCharacterId = 'c2';
      await flushPromises();
      release([node]);
      await flushPromises();
      expect(panel.text()).toContain('另一条线');
      expect(panel.text()).not.toContain('主线剧情');
    } finally { panel.unmount(); }
  });

  it('确认期间更换过会话，即使编号相同也不执行原删除', async () => {
    const store = useAppStore();
    const remove = vi.spyOn(store, 'deleteSession').mockResolvedValue(false);
    const confirm = vi.spyOn(feedback, 'askConfirm').mockImplementation(async () => {
      store.chatRevision += 2;
      return true;
    });
    const panel = mount(BranchTreeModal);
    try {
      await flushPromises();
      await panel.get('.kd-bt-del').trigger('click');
      await flushPromises();
      expect(confirm).toHaveBeenCalledOnce();
      expect(remove).not.toHaveBeenCalled();
    } finally {
      panel.unmount();
      confirm.mockRestore();
    }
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
