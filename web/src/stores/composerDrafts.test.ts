import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useComposerDraftsStore } from './composerDrafts';

const storage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (key: string) => storage.get(key) ?? null,
  setItem: (key: string, value: string) => { storage.set(key, value); },
  removeItem: (key: string) => storage.delete(key),
  clear: () => storage.clear(),
  key: (i: number) => [...storage.keys()][i] ?? null,
  get length() { return storage.size; },
});

beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
});

function restart() {
  setActivePinia(createPinia());
  return useComposerDraftsStore();
}

describe('输入草稿按用途隔离', () => {
  it('角色与会话隔离，首次分配会话承接未绑定草稿', () => {
    const store = useComposerDraftsStore();
    const unbound = store.chatDraft('c1', null);
    store.setChatText(unbound, '未提交');
    expect(store.chatDraft('c1', 's1')).toBe(unbound);
    expect(store.chatDraft('c2', 's1').text).toBe('');
    expect(store.chatDraft('c1', 's2').text).toBe('');
    // 新建第二个会话不能重新带入第一个会话的文本。
    expect(store.chatDraft('c1', null).text).toBe('');
  });

  it('成功回执仅移除已发送文件，并保留新编辑内容', () => {
    const store = useComposerDraftsStore();
    const draft = store.chatDraft('c1', 's1');
    const sent = new File(['已发送'], 'sent.txt');
    const added = new File(['未发送'], 'added.txt');
    store.setChatText(draft, '下一条');
    store.setChatAttachments(draft, [sent, added]);
    store.acceptChatSend(draft, '上一条', [sent]);
    expect(draft.text).toBe('下一条');
    expect(draft.attachments).toEqual([added]);
    store.acceptChatSend(draft, '下一条', []);
    expect(draft.text).toBe('');
  });

  it('重启仅恢复当前会话的文字，附件与发送状态不落盘，移除任务编辑器', () => {
    const store = useComposerDraftsStore();
    store.setChatText(store.chatDraft('c1', 's1'), '聊天');
    const draft = store.chatDraft('c1', 's1');
    store.setChatAttachments(draft, [new File(['附件正文'], 'note.txt')]);
    store.setSending(draft, true);
    expect('taskDraft' in store).toBe(false);
    setActivePinia(createPinia());
    const next = useComposerDraftsStore();
    expect('taskDraft' in next).toBe(false);
    expect('followupDrafts' in next).toBe(false);
    expect(next.chatDraft('c1', 's1')).toEqual({ text: '聊天', attachments: [], sending: false });
    expect(next.chatDraft('c1', 's2').text).toBe('');
    expect(next.chatDraft('c2', 's1').text).toBe('');
    expect(localStorage.length).toBe(1);
    expect(localStorage.getItem(localStorage.key(0)!)).toBe('聊天');
  });
});

it('未绑定草稿迁移到首个会话，重启后不会再带到其他会话', () => {
  const store = useComposerDraftsStore();
  store.setChatText(store.chatDraft('c1', null), '  第一行\n第二行 ');
  const restored = restart();
  expect(restored.chatDraft('c1', 's1').text).toBe('  第一行\n第二行 ');
  const next = restart();
  expect(next.chatDraft('c1', 's2').text).toBe('');
  expect(next.chatDraft('c1', 's1').text).toBe('  第一行\n第二行 ');
  next.setChatText(next.chatDraft('c1', 's1'), '');
  expect(localStorage.length).toBe(0);
});

it('发送回执只清理已发送的版本，后续输入可跨重启恢复', () => {
  const store = useComposerDraftsStore();
  const draft = store.chatDraft('c1', 's1');
  store.setChatText(draft, '第一版');
  store.setChatText(draft, '下一条');
  store.acceptChatSend(draft, '第一版', []);
  const next = restart();
  expect(next.chatDraft('c1', 's1').text).toBe('下一条');
  next.acceptChatSend(next.chatDraft('c1', 's1'), '下一条', []);
  expect(localStorage.length).toBe(0);
  expect(restart().chatDraft('c1', 's1').text).toBe('');
});

it('本机写入失败不丢内存草稿，提示无法保存', () => {
  const store = useComposerDraftsStore();
  const draft = store.chatDraft('c1', 's1');
  const write = vi.spyOn(localStorage, 'setItem').mockImplementation(() => { throw new Error('存储已满'); });
  try {
    store.setChatText(draft, '继续编辑');
    expect(draft.text).toBe('继续编辑');
    expect(store.draftStorageFailed).toBe(true);
  } finally {
    write.mockRestore();
  }
});

describe('脚本行动回填和发送', () => {
  it('只清理已受理的本次回填，未发送附件继续保留，刷新不复活', async () => {
    const store = useComposerDraftsStore();
    const draft = store.chatDraft('c', 's');
    const file = new File(['图片'], '图.txt');
    store.setChatAttachments(draft, [file]);
    store.fillCardText(draft, ' 出发 ');
    await store.sendCardText(draft, '出发', async () => ({ accepted: true }));
    expect(draft.text).toBe('');
    expect(draft.attachments).toEqual([file]);
    expect(restart().chatDraft('c', 's').text).toBe('');
  });
  it('拒收、直发同文、受理前重新编辑相同内容均不清理', async () => {
    const store = useComposerDraftsStore();
    const draft = store.chatDraft('c', 's');
    store.fillCardText(draft, '甲');
    await store.sendCardText(draft, '甲', async () => ({ accepted: false }));
    expect(draft.text).toBe('甲');
    store.setChatText(draft, '乙');
    await store.sendCardText(draft, '乙', async () => ({ accepted: true }));
    expect(draft.text).toBe('乙');
    store.fillCardText(draft, '甲');
    const pending = store.sendCardText(draft, '甲', async () => ({ accepted: true }));
    store.setChatText(draft, '乙');
    store.setChatText(draft, '甲');
    await pending;
    expect(draft.text).toBe('甲');
  });
});

it('另一窗口已经写了新稿时，旧发送回执不得清除那份新稿', () => {
  const first = useComposerDraftsStore();
  const draft = first.chatDraft('c1', 's1');
  first.setChatText(draft, '已发送');
  const other = restart();
  other.setChatText(other.chatDraft('c1', 's1'), '新稿');
  first.acceptChatSend(draft, '已发送', []);
  expect(draft.text).toBe('');
  expect(restart().chatDraft('c1', 's1').text).toBe('新稿');
});

describe('退出前按实际存储结果核对草稿', () => {
  it('能区分已写入、存储失败和被其他窗口覆盖，附件另报', () => {
    const drafts = useComposerDraftsStore();
    const chat = drafts.chatDraft('c1', 's1');
    expect(drafts.exitDrafts().text).toBe('empty');
    drafts.setChatText(chat, '甲');
    expect(drafts.exitDrafts().text).toBe('saved');
    localStorage.clear();
    expect(drafts.exitDrafts().text).toBe('unsafe');
    const write = vi.spyOn(localStorage, 'setItem').mockImplementationOnce(() => { throw new Error('full'); });
    drafts.setChatText(chat, '乙');
    expect(drafts.exitDrafts().text).toBe('unsafe');
    write.mockRestore();
    drafts.setChatText(chat, '丙');
    drafts.setChatAttachments(chat, [{} as File]);
    expect(drafts.exitDrafts()).toEqual({ text: 'saved', attachments: true });
    expect('setFollowupDraft' in drafts).toBe(false);
    expect('setTaskDraft' in drafts).toBe(false);
  });
});

it('普通发送期间再次编辑相同内容，迟到回执不能清理重写后的草稿', () => {
  const store = useComposerDraftsStore();
  const draft = store.chatDraft('a', 's');
  store.setChatText(draft, '同一句');
  store.setSending(draft, true);
  store.setChatText(draft, '修改');
  store.setChatText(draft, '同一句');
  store.acceptChatSend(draft, '同一句', []);
  store.setSending(draft, false);
  expect(draft.text).toBe('同一句');
  expect(restart().chatDraft('a', 's').text).toBe('同一句');
});

it('遇到已有绑定草稿时，不把未绑定的文字和附件带入下一个无关会话', () => {
  const store = useComposerDraftsStore();
  const bound = store.chatDraft('a', 's');
  store.setChatText(bound, '已经存在');
  const draft = store.chatDraft('a', null);
  store.setChatText(draft, '留给新建会话');
  store.setChatAttachments(draft, [new File(['a'], 'a.txt')]);
  expect(store.chatDraft('a', 's').text).toBe('已经存在');
  expect(store.chatDraft('a', 'other').text).toBe('');
  expect(store.chatDraft('a', 'other').attachments).toHaveLength(0);
  expect(store.chatDraft('a', null)).toBe(draft);
  expect(store.chatDraft('a', 'first', true)).toBe(draft);
});
