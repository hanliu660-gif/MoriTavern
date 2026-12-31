// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useChatStore } from './chat';
import { useCharacterStore } from './character';
import { useComposerDraftsStore } from './composerDrafts';
import { useUiPrefsStore } from './uiPrefs';
import { broadcastCardEvent } from '../utils/sandboxBroadcast';

const io = vi.hoisted(() => ({
  listCharacters: vi.fn(), getCharacter: vi.fn(), listSessions: vi.fn(), fetchHistory: vi.fn(),
  getRegexScripts: vi.fn(), fetchInitVars: vi.fn(), createSession: vi.fn(), streamChat: vi.fn(),
  stopChat: vi.fn(), fetchAgentTrace: vi.fn(), countTokens: vi.fn(), getGlobalTotalTokens: vi.fn(),
  getSessionTotalTokens: vi.fn(), clearMessages: vi.fn(), updateMessage: vi.fn(), deleteMessage: vi.fn(),
  truncateMessages: vi.fn(), saveAssistantVars: vi.fn(), saveMessageVariables: vi.fn(),
  regreetSession: vi.fn(), exportChat: vi.fn(), deleteSession: vi.fn(), forkSession: vi.fn(),
  compactChat: vi.fn(), clearCompactChat: vi.fn(), swipeMessage: vi.fn(), renameSession: vi.fn(),
}));
vi.mock('../api', () => io);
vi.mock('../utils/sandboxBroadcast', () => ({
  broadcastCardEvent: vi.fn(), broadcastMvuUpdate: vi.fn(),
}));

const character = (id: string) => ({ id, name: id, chara_name: id, description: '', first_mes: '', regex_scripts: [] });
const session = (id: string, character_id = 'a') => ({ id, character_id, title: id, created_at: '', updated_at: '' });
const line = (session_id: string, content = session_id) => ({
  id: 1, role: 'user', content, session_id, extra: {},
});
function waitFor<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
async function open(id = 'a') {
  const owner = useCharacterStore();
  await owner.loadCharacters(false);
  await owner.selectCharacter(id);
  return { owner, chat: useChatStore(), ui: useUiPrefsStore() };
}
beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  setActivePinia(createPinia());
  io.listCharacters.mockResolvedValue([character('a'), character('b'), character('blank')]);
  io.getCharacter.mockImplementation(async (id: string) => character(id));
  io.listSessions.mockImplementation(async (id: string) => id === 'blank' ? [] : [session(id + '1', id), session(id + '2', id)]);
  io.fetchInitVars.mockResolvedValue({ seed: '{}' });
  io.getRegexScripts.mockResolvedValue([]);
  io.fetchHistory.mockImplementation(async (id: string) => [line(id)]);
  io.fetchAgentTrace.mockResolvedValue(null);
  io.countTokens.mockResolvedValue(0);
  io.getGlobalTotalTokens.mockResolvedValue(0);
  io.getSessionTotalTokens.mockResolvedValue(0);
  io.stopChat.mockResolvedValue({ ok: true });
  io.createSession.mockImplementation(async (id: string) => session('first', id));
  io.streamChat.mockReturnValue({ controller: { abort: vi.fn() }, accepted: Promise.resolve({ accepted: true }) });
});

describe('首次发送绑定发起时的角色、会话和本次选择', () => {
  it.each(['换角色', '切走再回来', '同角色另选会话'])('%s 时放弃旧发送，草稿与附件仍在原处', async kind => {
    const { owner, chat } = await open('blank');
    const hold = waitFor<ReturnType<typeof session>>();
    io.createSession.mockReturnValueOnce(hold.promise);
    const drafts = useComposerDraftsStore();
    const source = drafts.chatDraft('blank', null);
    drafts.setChatText(source, '只给甲');
    const file = new File(['a'], 'note.txt');
    drafts.setChatAttachments(source, [file]);
    const sending = chat.sendMessage(source.text, [{ name: 'a.png', mime: 'image/png', data_url: 'data:image/png;base64,AA==' }]);
    if (kind === '同角色另选会话') {
      io.listSessions.mockResolvedValueOnce([session('other', 'blank')]);
      await chat.switchSession('other');
    } else {
      await owner.selectCharacter('b');
      if (kind === '切走再回来') await owner.selectCharacter('blank');
    }
    hold.resolve(session('late', 'blank'));
    const result = await sending;
    if (result.accepted) drafts.acceptChatSend(source, source.text, [file]);
    expect(io.streamChat).not.toHaveBeenCalled();
    expect(result.accepted).toBe(false);
    expect(chat.currentSessionId).toBe(kind === '换角色' ? 'b1' : kind === '切走再回来' ? null : 'other');
    expect(source.text).toBe('只给甲');
    expect(source.attachments).toEqual([file]);
    expect(chat.messages.some(m => m.content === '只给甲')).toBe(false);
  });

  it('建好会话但历史未返回时切走，不外发或向新页广播旧事件', async () => {
    const { owner, chat } = await open('blank');
    const history = waitFor<ReturnType<typeof line>[]>();
    io.fetchHistory.mockReturnValueOnce(history.promise);
    const sending = chat.startStream('快捷直发');
    await vi.waitFor(() => expect(chat.currentSessionId).toBe('first'));
    await owner.selectCharacter('a');
    history.resolve([]);
    expect((await sending).accepted).toBe(false);
    expect(io.streamChat).not.toHaveBeenCalled();
    expect(broadcastCardEvent).not.toHaveBeenCalledWith('chat_created');
  });

  it('同一时刻两次首次发送只建一个会话，首条只提交一次', async () => {
    const { chat } = await open('blank');
    const first = chat.sendMessage('第一次');
    const second = chat.sendMessage('第二次');
    expect((await second).accepted).toBe(false);
    expect((await first).accepted).toBe(true);
    expect(io.createSession).toHaveBeenCalledTimes(1);
    expect(io.streamChat).toHaveBeenCalledTimes(1);
    expect(io.streamChat.mock.calls[0][0]).toMatchObject({ character_id: 'blank', session_id: 'first', message: '第一次' });
  });

  it('创建失败重新拉取会话列表，恢复失败只重读历史，都不重新发送', async () => {
    const { owner, chat, ui } = await open('blank');
    io.createSession.mockRejectedValueOnce(new Error('创建失败'));
    expect((await chat.sendMessage('草稿')).accepted).toBe(false);
    expect(ui.dataLoadError).toBeTruthy();
    io.listSessions.mockResolvedValueOnce([session('recovered', 'blank')]);
    io.fetchHistory.mockRejectedValueOnce(new Error('断开'));
    await owner.retryDataLoad();
    expect(chat.chatUnavailable).toBe(true);
    await owner.retryDataLoad();
    expect(chat.currentSessionId).toBe('recovered');
    expect(chat.chatUnavailable).toBe(false);
    expect(io.createSession).toHaveBeenCalledOnce();
    expect(io.streamChat).not.toHaveBeenCalled();
  });
});

describe('会话恢复和并发重试', () => {
  it('失败时旧正文不可见，所有写入口和导出均拒绝，重试确实读取原目标', async () => {
    const { owner, chat, ui } = await open();
    io.fetchHistory.mockRejectedValueOnce(new Error('中途断开'));
    const switching = chat.switchSession('a2');
    expect(chat.messages).toEqual([]);
    await switching;
    expect(chat.currentSessionId).toBe('a2');
    expect(chat.loadingHistory).toBe(false);
    expect(chat.chatUnavailable).toBe(true);
    expect(ui.dataLoadError).toBeTruthy();
    await owner.loadCharacters(false);
    expect(ui.dataLoadError).toBeTruthy();
    await Promise.allSettled([
      chat.sendMessage('拒发'), chat.startStream('直发'), chat.triggerGroupReply(), chat.newSession(),
      chat.updateMessage(1, '编辑'), chat.removeMessage(1), chat.clearCurrentChat(), chat.switchGreeting(0),
      chat.exportCurrentChat(), chat.deleteSession('a2'), chat.forkFromMessage(), chat.swipeMessage(1, 2),
      chat.compactCurrentChat(), chat.clearCurrentCompaction(), chat.renameSession('a2', '修改'),
      chat.resendMessage(1), chat.regenerateMessage(1), chat.continueMessage(1),
    ]);
    for (const method of ['streamChat','createSession','updateMessage','deleteMessage','clearMessages',
      'regreetSession','exportChat','deleteSession','forkSession','swipeMessage','compactChat','clearCompactChat','renameSession'] as const) {
      expect(io[method], method).not.toHaveBeenCalled();
    }
    expect(io.fetchHistory).toHaveBeenCalledTimes(2);
    await owner.retryDataLoad();
    expect(io.fetchHistory).toHaveBeenCalledTimes(3);
    expect(io.fetchHistory).toHaveBeenLastCalledWith('a2');
    expect(chat.messages.map(m => m.content)).toEqual(['a2']);
    expect(ui.dataLoadError).toBeNull();
    expect(chat.chatUnavailable).toBe(false);
  });

  it('目标会话已换过一轮，前次同编号读取结束不解除新请求的等待', async () => {
    const { chat } = await open();
    const old = waitFor<ReturnType<typeof line>[]>();
    const next = waitFor<ReturnType<typeof line>[]>();
    io.fetchHistory.mockReturnValueOnce(old.promise);
    const stale = chat.switchSession('a2');
    await chat.switchSession('a1');
    io.fetchHistory.mockReturnValueOnce(next.promise);
    const latest = chat.switchSession('a2');
    old.resolve([line('a2', '过时')]);
    await stale;
    expect(chat.loadingHistory).toBe(true);
    expect(chat.messages).toEqual([]);
    next.resolve([line('a2', '最新')]);
    await latest;
    expect(chat.messages.map(m => m.content)).toEqual(['最新']);
    expect(chat.loadingHistory).toBe(false);
  });

  it('切到空角色立即释放旧历史锁且旧失败不污染空角色', async () => {
    const { owner, chat, ui } = await open();
    const hold = waitFor<never>();
    io.fetchHistory.mockReturnValueOnce(hold.promise);
    const pending = chat.switchSession('a2');
    await owner.selectCharacter('blank');
    hold.reject(new Error('旧会话失败'));
    await pending;
    expect(chat.loadingHistory).toBe(false);
    expect(ui.dataLoadError).toBeNull();
    expect(chat.currentSessionId).toBeNull();
    expect((await chat.sendMessage('新开场')).accepted).toBe(true);
  });

  it('切角色开始立即清理掉旧正文，列表未能恢复时不把空白视为新会话', async () => {
    const { owner, chat, ui } = await open();
    const pending = waitFor<never>();
    io.listSessions.mockReturnValueOnce(pending.promise);
    const selecting = owner.selectCharacter('b');
    expect(chat.messages).toEqual([]);
    expect(chat.currentSessionId).toBeNull();
    expect(chat.chatUnavailable).toBe(true);
    expect((await chat.sendMessage('禁止发送')).accepted).toBe(false);
    pending.reject(new Error('会话读取失败'));
    await selecting;
    expect(chat.loadingHistory).toBe(false);
    expect(ui.dataLoadError).toContain('会话读取失败');
    expect((await chat.sendMessage('仍禁止')).accepted).toBe(false);
    await owner.retryDataLoad();
    expect(chat.currentSessionId).toBe('b1');
    expect(chat.chatUnavailable).toBe(false);
    expect(ui.dataLoadError).toBeNull();
    expect(io.createSession).not.toHaveBeenCalled();
  });
});

describe('写入只作用于启动时的那次会话选择', () => {
  it('历史加载失败不允许脚本替换空白会话的 MVU', async () => {
    const { chat } = await open();
    io.fetchHistory.mockRejectedValueOnce(new Error('读取失败'));
    await chat.switchSession('a2');
    await chat.replaceMvuVariables({ stat_data: { value: 42 } });
    expect(chat.mvuVariables.stat_data).toEqual({});
    expect(io.saveMessageVariables).not.toHaveBeenCalled();
  });

  it('重生成预读失败，禁止根据缓存正文截断后文', async () => {
    const { chat } = await open();
    io.fetchHistory.mockResolvedValueOnce([
      line('a1'), { ...line('a1'), role: 'assistant', id: 2 }, { ...line('a1'), id: 3 },
    ]);
    await chat.loadHistory('a1');
    io.fetchHistory.mockRejectedValueOnce(new Error('断开'));
    await chat.regenerateMessage(2);
    expect(io.truncateMessages).not.toHaveBeenCalled();
    expect(io.saveAssistantVars).not.toHaveBeenCalled();
    expect(io.streamChat).not.toHaveBeenCalled();
    expect(chat.messages).toHaveLength(3);
  });

  it('分支完成后的列表读取遇到切会话，禁止抢回旧分支', async () => {
    const { chat } = await open();
    const hold = waitFor<ReturnType<typeof session>[]>();
    io.forkSession.mockResolvedValueOnce({ session: session('branch') });
    io.listSessions.mockReturnValueOnce(hold.promise);
    const forking = chat.forkFromMessage(1);
    await vi.waitFor(() => expect(io.listSessions).toHaveBeenCalledTimes(2));
    await chat.switchSession('a2');
    hold.resolve([session('branch')]);
    await forking;
    expect(chat.currentSessionId).toBe('a2');
    expect(chat.messages.map(m => m.content)).toEqual(['a2']);
  });

  it.each(['编辑', '删除', '清空', '切版本', '重发'] as const)('%s 应答晚于同编号重新打开，不覆盖新内容也不重发', async action => {
    const { chat } = await open();
    const hold = waitFor<unknown>();
    const method = ({ 编辑: 'updateMessage', 删除: 'deleteMessage', 清空: 'clearMessages',
      切版本: 'swipeMessage', 重发: 'fetchHistory' } as const)[action];
    io[method].mockReturnValueOnce(hold.promise);
    const pending = action === '编辑' ? chat.updateMessage(1, '过期')
      : action === '删除' ? chat.removeMessage(1)
      : action === '清空' ? chat.clearCurrentChat()
      : action === '切版本' ? chat.swipeMessage(1, 1) : chat.resendMessage(1);
    await chat.switchSession('a2');
    io.fetchHistory.mockResolvedValueOnce([line('a1', '重新载入')]);
    await chat.switchSession('a1');
    hold.resolve(action === '重发' ? [line('a1')] : { ...line('a1', '过期'), swipe_id: 1 });
    await pending;
    expect(io.streamChat).not.toHaveBeenCalled();
    expect(io.saveAssistantVars).not.toHaveBeenCalled();
    expect(chat.messages.map(m => m.content)).toEqual(['重新载入']);
  });

  it('新建期间刷新旧会话不能提前开放二次创建或发送', async () => {
    const { chat } = await open();
    const hold = waitFor<ReturnType<typeof session>>();
    io.createSession.mockReturnValueOnce(hold.promise);
    const creating = chat.newSession();
    await chat.loadHistory('a1');
    expect(chat.chatUnavailable).toBe(true);
    expect((await chat.sendMessage('误发')).accepted).toBe(false);
    await chat.newSession();
    expect(io.createSession).toHaveBeenCalledOnce();
    hold.resolve(session('fresh'));
    await creating;
    expect(chat.currentSessionId).toBe('fresh');
    expect(chat.chatUnavailable).toBe(false);
  });
});

describe('档案指定会话', () => {
  it('跨角色从档案直达指定会话，不先读取另一份可能损坏的旧正文', async () => {
    const { owner, chat } = await open();
    io.fetchHistory.mockClear();
    await owner.selectCharacter('b', { sessionId: 'b2' });
    expect(io.fetchHistory).toHaveBeenCalledOnce();
    expect(io.fetchHistory).toHaveBeenCalledWith('b2');
    expect(chat.currentSessionId).toBe('b2');
    expect(chat.messages.map(m => m.content)).toEqual(['b2']);
  });

  it('明确要新建时，选角不预先创建默认开场', async () => {
    const { owner, chat } = await open();
    const blank = owner.characters.find(c => c.id === 'blank')!;
    blank.first_mes = '默认开场';
    await owner.selectCharacter('blank', { deferFirstSession: true });
    expect(io.createSession).not.toHaveBeenCalled();
    await chat.newSession(1);
    expect(io.createSession).toHaveBeenCalledOnce();
    expect(io.createSession).toHaveBeenCalledWith('blank', undefined, 1);
  });

  it('指定会话失效时不擅自进入其他存档，也不自动创建', async () => {
    const { owner, chat, ui } = await open();
    io.fetchHistory.mockClear();
    await owner.selectCharacter('b', { sessionId: 'gone' });
    expect(chat.currentSessionId).toBeNull();
    expect(chat.chatUnavailable).toBe(true);
    expect(ui.dataLoadError).toBeTruthy();
    expect(io.fetchHistory).not.toHaveBeenCalled();
    expect(io.createSession).not.toHaveBeenCalled();
    io.listSessions.mockResolvedValueOnce([session('b1', 'b'), session('gone', 'b')]);
    await owner.retryDataLoad();
    expect(chat.currentSessionId).toBe('gone');
    expect(chat.chatUnavailable).toBe(false);
  });
});

describe('跨界面跳转复查会话归属', () => {
  it.each(['其他角色', '已消失', '列表断开'])('%s 的未列出会话不能在当前角色下打开', async kind => {
    const { chat } = await open();
    if (kind === '其他角色') io.listSessions.mockResolvedValueOnce([session('b1', 'b')]);
    if (kind === '列表断开') io.listSessions.mockRejectedValueOnce(new Error('断开'));
    await chat.switchSession('b1');
    expect(chat.currentSessionId).toBe('a1');
    expect(chat.messages.map(m => m.content)).toEqual(['a1']);
    expect(io.fetchHistory).not.toHaveBeenCalledWith('b1');
  });

  it('新同步进来的同角色存档经列表复核后可以打开', async () => {
    const { chat } = await open();
    io.listSessions.mockResolvedValueOnce([session('fresh')]);
    await chat.switchSession('fresh');
    expect(io.listSessions).toHaveBeenCalledTimes(2);
    expect(chat.currentSessionId).toBe('fresh');
  });
});

describe('保护会话开场', () => {
  it.each([
    ['user', '开场', { first_mes: true }],
    ['assistant', '改过的开场', { first_mes: true }],
    ['assistant', '开场', {}],
    ['assistant', '开场', { first_mes: true, swipes: ['分支'] }],
    ['assistant', '开场', { first_mes: true, extra_field: 1 }],
  ] as const)('卡片无法用新开场覆盖现有资料 %s %s %j', async (role, content, extra) => {
    const { chat } = await open();
    chat.messages = [{ id: 1, role, content, extra }];
    await expect(chat.switchGreeting(1, ['开场','备用'])).rejects.toThrow(/保留|新建/);
    expect(io.regreetSession).not.toHaveBeenCalled();
    expect(io.createSession).not.toHaveBeenCalled();
    expect(chat.messages[0].content).toBe(content);
  });

  it('开场后已开始对话，脚本不得覆盖或自建会话', async () => {
    const { chat } = await open();
    chat.messages.unshift({ id: 1, role: 'assistant', content: '开场', extra: { first_mes: true } });
    await expect(chat.switchGreeting(1, ['开场','备用'])).rejects.toThrow(/保留|新建/);
    expect(io.regreetSession).not.toHaveBeenCalled();
    expect(io.createSession).not.toHaveBeenCalled();
    expect(chat.messages).toHaveLength(2);
  });

  it.each([false, true])('只对原始开场或空会话提交角色、条数与末条编号。空会话 %s', async empty => {
    const { chat } = await open();
    chat.messages = empty ? [] : [{
      id: 17, role: 'assistant', content: '开场', content_display: '展开文字', extra: { first_mes: true, ts: 9, mvu: {} },
    }];
    io.regreetSession.mockResolvedValueOnce({ ok: false }).mockResolvedValueOnce({ ok: true });
    const revision = chat.chatRevision;
    await expect(chat.switchGreeting(1, ['开场','备用'])).rejects.toThrow();
    expect(chat.chatRevision).toBe(revision);
    expect(chat.messages).toHaveLength(empty ? 0 : 1);
    await chat.switchGreeting(1, ['开场','备用']);
    expect(io.regreetSession).toHaveBeenCalledWith('a1', 1, {
      expected_character_id: 'a', expected_message_count: empty ? 0 : 1, expected_last_message_id: empty ? null : 17,
    });
    expect(io.regreetSession).toHaveBeenCalledTimes(2);
    expect(chat.chatRevision).toBeGreaterThan(revision);
    expect(io.createSession).not.toHaveBeenCalled();
  });
});
