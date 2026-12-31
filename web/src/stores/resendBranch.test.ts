import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ref } from 'vue';
import * as api from '../api';
import { createChatMessageOps } from './chatMessageOps';
import { emptyVariables } from '../mvu/variables';

vi.mock('../api', () => ({
  forkSession: vi.fn(), updateMessage: vi.fn(), truncateMessages: vi.fn(),
}));
vi.mock('./storeBridge', () => ({ currentCharacterIdValue: () => 'c1' }));

function setup() {
  const source = Array.from({ length: 6 }, (_, index) => ({
    id: index + 1, session_id: 's1', role: index % 2 ? 'assistant' as const : 'user' as const,
    content: '原文', created_at: '', extra: {}, streaming: false,
  }));
  const branch = { ...source[0], id: 21, session_id: 's2' };
  const deps = {
    currentSessionId: ref<string | null>('s1'), messages: ref(source), generating: ref(false),
    mvuVariables: ref(emptyVariables()), initVarEntries: ref({}), updateContextTokens: vi.fn(),
    isTimelineLocked: vi.fn(() => false), setTimelineLocked: vi.fn(),
    loadHistory: vi.fn(), loadSessions: vi.fn(),
    switchSession: vi.fn(async (id: string) => {
      deps.currentSessionId.value = id;
      deps.messages.value = [branch];
    }),
    rollbackMvuToMessages: vi.fn().mockResolvedValue(true),
    startStream: vi.fn().mockResolvedValue({ accepted: false }),
  };
  vi.mocked(api.forkSession).mockResolvedValue({
    ok: true, session: { id: 's2', character_id: 'c1', title: '分支', created_at: '', updated_at: '' }, message_count: 1,
  });
  vi.mocked(api.updateMessage).mockResolvedValue({ ...branch, role: 'user', content: '改写' });
  return { deps, source, ops: createChatMessageOps(deps) };
}

describe('历史重发保护', () => {
  beforeEach(() => vi.resetAllMocks());
  it.each([undefined, '改写'])('拒收后保留原六条并只重试新分支 %s', async (text) => {
    const { deps, source, ops } = setup();
    await ops.resendMessage(1, text);
    expect(api.forkSession).toHaveBeenCalledWith('s1', { upto_message_id: 1 });
    expect(deps.loadSessions).toHaveBeenCalledWith('c1');
    if (text) expect(api.updateMessage).toHaveBeenCalledWith('s2', 21, text);
    else expect(api.updateMessage).not.toHaveBeenCalled();
    expect(deps.rollbackMvuToMessages).toHaveBeenCalledWith('s2', deps.messages.value, '重发');
    await ops.resendMessage(21);
    expect(deps.startStream).toHaveBeenCalledTimes(2);
    expect(deps.startStream).toHaveBeenLastCalledWith(text ?? '原文', { resendMessageId: 21 });
    expect(api.forkSession).toHaveBeenCalledTimes(1);
    expect(source).toHaveLength(6);
    expect(source[0].content).toBe('原文');
    expect(api.truncateMessages).not.toHaveBeenCalled();
    expect(deps.setTimelineLocked).toHaveBeenLastCalledWith(false);
  });
  it('分支失败时不写原线并解锁', async () => {
    const { deps, ops } = setup();
    vi.mocked(api.forkSession).mockRejectedValue(new Error('分支失败'));
    await expect(ops.resendMessage(1, '改写')).rejects.toThrow('分支失败');
    expect(api.updateMessage).not.toHaveBeenCalled();
    expect(deps.startStream).not.toHaveBeenCalled();
    expect(deps.setTimelineLocked).toHaveBeenLastCalledWith(false);
  });
  it('切入分支未加载到新锚点时不得沿用原会话消息', async () => {
    const { deps, ops } = setup();
    deps.switchSession.mockImplementationOnce(async () => { deps.currentSessionId.value = 's2'; });
    await expect(ops.resendMessage(1, '改写')).rejects.toThrow(/分支/);
    expect(api.updateMessage).not.toHaveBeenCalled();
    expect(deps.startStream).not.toHaveBeenCalled();
  });
  it('创建分支期间离开原会话时停止', async () => {
    const { deps, ops } = setup();
    deps.loadSessions.mockImplementationOnce(() => { deps.currentSessionId.value = 's3'; });
    await ops.resendMessage(1);
    expect(deps.switchSession).not.toHaveBeenCalled();
    expect(deps.startStream).not.toHaveBeenCalled();
    expect(api.truncateMessages).not.toHaveBeenCalled();
  });
  it('末尾消息直接重发，不截断也不创建分支', async () => {
    const { deps, ops } = setup();
    deps.messages.value = deps.messages.value.slice(0, 1);
    await ops.resendMessage(1);
    expect(api.forkSession).not.toHaveBeenCalled();
    expect(api.truncateMessages).not.toHaveBeenCalled();
    expect(deps.startStream).toHaveBeenCalledWith('原文', { resendMessageId: 1 });
  });
});

it('开场缺少前置用户内容时，重生成不能先截断后续消息', async () => {
  vi.resetAllMocks();
  const { deps, ops } = setup();
  deps.messages.value[0].role = 'assistant';
  await ops.regenerateMessage(1);
  expect(api.truncateMessages).not.toHaveBeenCalled();
  expect(deps.messages.value).toHaveLength(6);
  expect(deps.startStream).not.toHaveBeenCalled();
});
