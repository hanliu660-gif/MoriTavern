import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { UiMessage } from '../sseReducer';
import { emptyVariables } from '../mvu/variables';
import { unwrapStatTree } from '../mvu/unwrap';
import { runManualMvu } from './manualMvu';

const fx = vi.hoisted(() => ({
  character: { currentCharacterId: 'role', currentScriptAuthorized: true, currentScriptHash: 'rev' },
  chat: vi.fn(), safe: { value: false }, toast: vi.fn(), broadcast: vi.fn(), notify: vi.fn(),
  api: { fetchInitVars: vi.fn(), saveMessageVariables: vi.fn(), saveAssistantVars: vi.fn(),
    applyManualMvu: vi.fn(), getSettings: vi.fn(), previewMvuRetry: vi.fn(), compactMvu: vi.fn() },
}));
vi.mock('./character', () => ({ useCharacterStore: () => fx.character }));
vi.mock('./chat', () => ({ useChatStore: fx.chat }));
vi.mock('../composables/useSafeMode', () => ({ safeModeActive: fx.safe }));
vi.mock('../composables/useFeedback', () => ({ showToast: fx.toast }));
vi.mock('../utils/sandboxBroadcast', () => ({ broadcastMvuUpdate: fx.broadcast }));
vi.mock('../mvu/host', () => ({ emitMvuEvent: fx.notify, MVU_EVENTS: { VARIABLE_UPDATE_ENDED: 'updated' } }));
vi.mock('../api', () => fx.api);

function sample() {
  const stats = { hero: { hp: 8, score: 2 } };
  const messages: UiMessage[] = [
    { id: 1, role: 'assistant', content: '', extra: { mvu: { stat_data: stats } } },
    { id: 2, role: 'user', content: '', extra: {} },
    { id: 3, role: 'assistant', content: '<UpdateVariable>_.add("hero.hp", -2);</UpdateVariable>', extra: { swipe_id: 1 } },
  ];
  return {
    currentSessionId: 'chat', chatRevision: 1, chatUnavailable: false, generating: false, stopping: false,
    sessions: [{ id: 'chat', character_id: 'role' }], messages,
    initVarEntries: { '[initvar]': 'hero: { hp: 1 }' },
    mvuVariables: { ...emptyVariables(), stat_data: { hero: { hp: 8, score: 9 } } },
  };
}
let chat: ReturnType<typeof sample>;
beforeEach(() => {
  vi.resetAllMocks();
  fx.character.currentScriptAuthorized = true;
  fx.character.currentCharacterId = 'role';
  fx.safe.value = false;
  chat = sample();
  fx.chat.mockReturnValue(chat);
  fx.api.fetchInitVars.mockResolvedValue({ '[initvar]': 'hero: { hp: 3, food: 4 }' });
  fx.api.saveMessageVariables.mockImplementation(async (session_id, id, snap) => ({
    ...chat.messages.find(m => m.id === id), session_id, extra: { mvu: snap },
  }));
  fx.api.saveAssistantVars.mockResolvedValue({ ok: true });
});

describe('手动变量操作', () => {
  it('只重算末条助手指令，保留其他进度，重复点击不会再次扣减', async () => {
    chat.messages.push({ id: 4, role: 'user', content: '', extra: {} });
    await runManualMvu('reprocess');
    expect(unwrapStatTree(chat.mvuVariables.stat_data)).toEqual({ hero: { hp: 6, score: 9 } });
    expect(chat.messages[0].extra.mvu).toEqual({ stat_data: { hero: { hp: 8, score: 2 } } });
    expect(chat.messages[2].extra).toMatchObject({ swipe_id: 1, mvu: { stat_data: chat.mvuVariables.stat_data } });
    expect(fx.api.saveMessageVariables).toHaveBeenCalledWith('chat', 3, expect.any(Object));
    expect(fx.api.saveAssistantVars).toHaveBeenCalledWith('chat', chat.mvuVariables.stat_data);
    expect(fx.broadcast).toHaveBeenCalledOnce();
    expect(fx.toast).toHaveBeenLastCalledWith(expect.any(String), 'success');
    await runManualMvu('reprocess');
    expect(unwrapStatTree(chat.mvuVariables.stat_data)).toEqual({ hero: { hp: 6, score: 9 } });
  });

  it('只按最新初始值补缺，不把角色恢复到初始数值', async () => {
    await runManualMvu('read-init');
    expect(fx.api.fetchInitVars).toHaveBeenCalledWith('role');
    expect(chat.initVarEntries['[initvar]']).toContain('food');
    expect(unwrapStatTree(chat.mvuVariables.stat_data)).toEqual({ hero: { hp: 8, score: 9, food: 4 } });
    expect(fx.api.saveAssistantVars).toHaveBeenCalledWith('chat', chat.mvuVariables.stat_data);
    expect(fx.broadcast).toHaveBeenCalledOnce();
  });

  it('末条无指令时不向前找旧指令', async () => {
    chat.messages.push({ id: 4, role: 'assistant', content: '无更新', extra: {} });
    await runManualMvu('reprocess');
    expect(fx.api.saveMessageVariables).not.toHaveBeenCalled();
    expect(fx.toast).toHaveBeenCalledWith(expect.stringContaining('指令'), 'info');
  });

  it('目标值另有进度时停止，不按旧快照覆盖', async () => {
    chat.mvuVariables.stat_data.hero.hp = 11;
    await runManualMvu('reprocess');
    expect(chat.mvuVariables.stat_data.hero.hp).toBe(11);
    expect(fx.api.saveMessageVariables).not.toHaveBeenCalled();
    expect(fx.toast).not.toHaveBeenCalledWith(expect.any(String), 'success');
  });

  it('授权已撤销、处于安全模式或正在生成时不开始', async () => {
    fx.character.currentScriptAuthorized = false;
    await runManualMvu('read-init');
    fx.character.currentScriptAuthorized = true;
    fx.safe.value = true;
    await runManualMvu('reprocess');
    fx.safe.value = false;
    chat.generating = true;
    await runManualMvu('reprocess');
    expect(fx.api.fetchInitVars).not.toHaveBeenCalled();
    expect(fx.api.saveMessageVariables).not.toHaveBeenCalled();
  });

  it('读取期间切走再返回，迟到结果不写进新会话', async () => {
    const done = runManualMvu('read-init');
    chat.chatRevision++;
    await done;
    expect(fx.api.saveMessageVariables).not.toHaveBeenCalled();
    expect(chat.initVarEntries).toEqual(sample().initVarEntries);
    expect(fx.broadcast).not.toHaveBeenCalled();
  });

  it('相同操作在途不重复写，快照落库时切换角色不再写会话', async () => {
    const pending = runManualMvu('reprocess');
    const again = runManualMvu('reprocess');
    fx.character.currentCharacterId = 'new-role';
    await Promise.all([pending, again]);
    expect(fx.api.saveMessageVariables).toHaveBeenCalledOnce();
    expect(fx.api.saveAssistantVars).not.toHaveBeenCalled();
    expect(fx.broadcast).not.toHaveBeenCalled();
  });


  it('空白变量树从首楼初始化和更新指令重建，卡片默认值仅补缺', async () => {
    chat.messages = [{ id: 3, role: 'assistant', extra: {},
      content: '<UpdateVariable><initvar>hero: { hp: 8, score: 9 }</initvar>_.add("hero.hp", -2);</UpdateVariable>' }];
    Object.assign(chat.mvuVariables, emptyVariables());
    await runManualMvu('reprocess');
    expect(unwrapStatTree(chat.mvuVariables.stat_data)).toEqual({ hero: { hp: 6, score: 9 } });
    expect(fx.api.saveAssistantVars).toHaveBeenCalledOnce();
  });

  it('重新读取后初始变量已移除，不再沿用旧播种缓存，也不清空当前进度', async () => {
    fx.api.fetchInitVars.mockResolvedValue({});
    await runManualMvu('read-init');
    expect(chat.initVarEntries).toEqual({});
    expect(chat.mvuVariables).toEqual(sample().mvuVariables);
    expect(fx.api.saveMessageVariables).not.toHaveBeenCalled();
  });

  it('读取期间切换消息版本，未写入旧版本结果', async () => {
    const pending = runManualMvu('read-init');
    chat.messages[2].extra.swipe_id = 2;
    await pending;
    expect(fx.api.saveMessageVariables).not.toHaveBeenCalled();
    expect(fx.broadcast).not.toHaveBeenCalled();
  });

  it('已有初始值全部保留，刷新缓存不重复落库', async () => {
    fx.api.fetchInitVars.mockResolvedValue({ '[initvar]': 'hero: { hp: 7, score: 0 }' });
    await runManualMvu('read-init');
    expect(chat.initVarEntries['[initvar]']).toContain('score');
    expect(chat.mvuVariables).toEqual(sample().mvuVariables);
    expect(fx.api.saveMessageVariables).not.toHaveBeenCalled();
  });

  it.each(['snapshot', 'session', 'read'])('保存或读取失败不修改本地变量，不提示成功（%s）', async (phase) => {
    if (phase === 'snapshot') fx.api.saveMessageVariables.mockResolvedValue({ id: 4 });
    if (phase === 'session') fx.api.saveAssistantVars.mockResolvedValue({ ok: false });
    if (phase === 'read') fx.api.fetchInitVars.mockRejectedValue(new Error('failure'));
    await runManualMvu('read-init');
    expect(chat).toEqual(sample());
    expect(fx.broadcast).not.toHaveBeenCalled();
    expect(fx.toast).toHaveBeenLastCalledWith(expect.any(String), 'error');
  });
});

describe('旧卡的历史变量入口', () => {
  async function open(action: 'pin' | 'replay' | 'compact' | 'retry') {
    const { mvuDialog } = await import('../composables/useMvuDialog');
    const done = runManualMvu(action);
    await vi.waitFor(() => expect(mvuDialog.value).not.toBeNull());
    const dialog = mvuDialog.value!;
    const controller = new AbortController();
    return {
      preview: (end = 2) => dialog.preview({ start: 0, end, keep: 10 }, controller.signal),
      abort: () => controller.abort(),
      async close() { dialog.close(); await done; },
    };
  }

  beforeEach(() => {
    fx.api.getSettings.mockResolvedValue({ mvu_model: 'mvu-local', model: 'main' });
    fx.api.previewMvuRetry.mockResolvedValue({ ok: true, stat_data: { hero: { hp: 5, score: 9 } } });
    fx.api.compactMvu.mockResolvedValue({ ok: true, count: 2, bytes: 1234 });
    fx.api.applyManualMvu.mockImplementation(async (_sid, body) => ({
      ok: true, mvu: body.next ?? { stat_data: body.expected, snapshot: true },
      live: body.operation !== 'pin' && body.message_id === 3,
    }));
  });

  it('保护历史楼层不改当前进度，授权撤销后不允许提交', async () => {
    const old = chat.mvuVariables;
    const ui = await open('pin');
    try {
      const result = await ui.preview(0);
      expect(fx.api.applyManualMvu).not.toHaveBeenCalled();
      await result.save!();
      expect(chat.messages[0].extra.mvu).toMatchObject({ snapshot: true });
      expect(chat.mvuVariables).toBe(old);
      expect(fx.broadcast).not.toHaveBeenCalled();
    } finally { await ui.close(); }
    const other = await open('pin');
    try {
      fx.character.currentScriptAuthorized = false;
      await expect(other.preview(0)).rejects.toThrow('授权');
      expect(fx.api.applyManualMvu).toHaveBeenCalledOnce();
    } finally { await other.close(); }
  });

  it('重演只预览差异，保存后不会再次应用正文中的减量', async () => {
    const ui = await open('replay');
    try {
      const result = await ui.preview();
      expect(result.changes).toContainEqual({ path: 'hero / hp', from: '8', to: '6' });
      expect(fx.api.applyManualMvu).not.toHaveBeenCalled();
      await result.save!();
      expect(unwrapStatTree(chat.mvuVariables.stat_data)).toEqual({ hero: { hp: 6, score: 9 } });
      await expect(result.save!()).rejects.toThrow('变化');
      expect(fx.broadcast).toHaveBeenCalledOnce();
      expect(fx.api.previewMvuRetry).not.toHaveBeenCalled();
    } finally { await ui.close(); }
  });

  it('模型按钮先展示费用说明。请求只读，取消、迟到的结果均不保存', async () => {
    const ui = await open('retry');
    try {
      expect(fx.api.previewMvuRetry).not.toHaveBeenCalled();
      const result = await ui.preview();
      const [sid, body] = fx.api.previewMvuRetry.mock.calls[0];
      expect(sid).toBe('chat');
      expect(body).toMatchObject({ message_id: 3, model: 'mvu-local' });
      expect(unwrapStatTree(body.base)).toMatchObject({ hero: { hp: 6 } });
      ui.abort();
      await expect(result.save!()).rejects.toThrow('变化');
      expect(fx.api.applyManualMvu).not.toHaveBeenCalled();
      expect(fx.broadcast).not.toHaveBeenCalled();
    } finally { await ui.close(); }
  });

  it('模型结果明确确认后写入一次，保留聊天原文', async () => {
    const original = chat.messages[2].content;
    const ui = await open('retry');
    try {
      const result = await ui.preview();
      await result.save!();
      expect(fx.api.applyManualMvu).toHaveBeenCalledOnce();
      expect(chat.messages[2].content).toBe(original);
      expect(chat.mvuVariables.stat_data.hero).toEqual({ hp: 5, score: 9 });
      expect(fx.broadcast).toHaveBeenCalledOnce();
    } finally { await ui.close(); }
  });

  it('只估算清理空间，切换回复版本使确认失效', async () => {
    const ui = await open('compact');
    try {
      const result = await ui.preview();
      expect(fx.api.compactMvu).toHaveBeenCalledWith('chat', expect.objectContaining({ apply: false }), expect.anything());
      chat.messages[2].extra.swipe_id = 2;
      await expect(result.save!()).rejects.toThrow('变化');
      expect(fx.api.compactMvu).toHaveBeenCalledOnce();
    } finally { await ui.close(); }
  });
});
