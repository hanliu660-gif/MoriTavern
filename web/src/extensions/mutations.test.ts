// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../store';
import { useComposerDraftsStore } from '../stores/composerDrafts';
import { askConfirm } from '../composables/useFeedback';
import { captureStory } from './context';
import { applyChange, type Change } from './mutations';

const io = vi.hoisted(() => ({
  createMemory: vi.fn(), updateMemory: vi.fn(), listMemories: vi.fn(),
  getCharacterWorldEntries: vi.fn(), listWorldBooks: vi.fn(async () => []), saveCharacterWorldEntries: vi.fn(),
  request: vi.fn(),
}));
vi.mock('../api/memory', () => io);
vi.mock('../api/worldbooks', () => io);
vi.mock('../api/client', async importOriginal => ({ ...await importOriginal<typeof import('../api/client')>(), request: io.request }));
vi.mock('../composables/useFeedback', () => ({ askConfirm: vi.fn() }));
vi.mock('../utils/sandboxBroadcast', () => ({ broadcastMvuUpdate: vi.fn() }));

const confirm = vi.mocked(askConfirm);
const target = () => captureStory(useAppStore());
const accept = async () => true;
const commit = (op: Change, valid = accept) => applyChange('旅途', op, useAppStore(), target(), valid);
const draft = () => useComposerDraftsStore().chatDraft('a', 's');
beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
  vi.clearAllMocks();
  confirm.mockResolvedValue(true);
  io.getCharacterWorldEntries.mockResolvedValue([{ id: 2, enabled: true, content: '原文', comment: '港口', keys: ['岸'] }]);
  io.listMemories.mockResolvedValue([{ id: 12, content: '记忆', character_id: 'a' }]);
  const app = useAppStore();
  app.characters = [{ id: 'a', name: 'A', chara_name: '舟', description: '', created_at: '', avatar_path: null, file_path: '' }];
  app.currentCharacterId = 'a';
  app.currentSessionId = 's';
  app.sessions = [{ id: 's', character_id: 'a', title: '第一篇', created_at: '', updated_at: '' }];
  app.messages = [{ id: 1, role: 'assistant', content: '原句', extra: { retained: 5 } }];
});
it('仅覆盖确认的草稿，不发送，不覆盖用户在等待期间写下的内容', async () => {
  const op = { type: 'chat.draft' as const, text: '去海边' };
  expect(await commit(op)).toBe(true);
  expect(draft().text).toBe('去海边');
  expect(useAppStore().messages).toHaveLength(1);
  confirm.mockImplementationOnce(async () => { draft().text = '手动编辑'; return true; });
  await expect(commit(op)).rejects.toThrow();
  expect(draft().text).toBe('手动编辑');
});
it('拒绝、加载异常、代次变化、迟到授权均不写入本地数据', async () => {
  const op = { type: 'memory.add' as const, text: '不写' };
  const app = useAppStore();
  confirm.mockResolvedValueOnce(false);
  expect(await commit(op)).toBe(false);
  await expect(commit(op, async () => false)).rejects.toThrow();
  confirm.mockImplementationOnce(async () => { app.chatRevision++; return true; });
  await expect(commit(op)).rejects.toThrow();
  app.chatLoadFailure = 'history';
  await expect(commit(op)).rejects.toThrow();
  expect(io.createMemory).not.toHaveBeenCalled();
});
it('修改消息和角色使用现有宿主动作，仅支持允许的字段', async () => {
  const app = useAppStore();
  const save = vi.spyOn(app, 'updateCharacterPrompt').mockResolvedValue();
  const update = vi.spyOn(app, 'updateMessage').mockImplementation(async (_id, text) => { app.messages[0].content = text; });
  await commit({ type: 'character.update', patch: { name: '林', firstMes: '嗨' } });
  expect(save).toHaveBeenCalledWith('a', { chara_name: '林', first_mes: '嗨' });
  await commit({ type: 'chat.edit', id: 1, text: '新消息' });
  expect(update).toHaveBeenCalledWith(1, '新消息');
  await expect(commit({ type: 'chat.edit', id: 8, text: '错位' })).rejects.toThrow();
  await expect(commit({ type: 'chat.edit', id: 1, text: '<script>work()</script>' })).rejects.toThrow();
  expect(update).toHaveBeenCalledTimes(1);
});
it('记忆和世界书逐条核对角色与旧正文，不改世界书其他属性', async () => {
  await commit({ type: 'memory.add', text: '到达' });
  expect(io.createMemory).toHaveBeenCalledWith('a', '到达');
  await commit({ type: 'memory.update', id: '12', text: '离开' });
  expect(io.updateMemory).toHaveBeenCalledWith(12, { content: '离开' });
  await expect(commit({ type: 'memory.update', id: '13', text: '猜测' })).rejects.toThrow();
  vi.spyOn(useAppStore(), 'refreshCharacterScripts').mockResolvedValue();
  await commit({ type: 'worldbook.update', id: 'card:2', text: '新地点' });
  expect(io.saveCharacterWorldEntries).toHaveBeenCalledWith('a', [expect.objectContaining({ id: 2, keys: ['岸'], content: '新地点' })]);
  io.listMemories.mockResolvedValueOnce([{ id: 12, content: '旧记忆', character_id: 'a' }]);
  await expect(commit({ type: 'memory.update', id: '12', text: '不覆盖' })).rejects.toThrow();
  expect(io.updateMemory).toHaveBeenCalledTimes(1);
});
it('变量写入失败不改变消息或内存，成功后保留额外字段并同步末条快照', async () => {
  const app = useAppStore();
  const change = { type: 'variables.set' as const, key: 'location', value: '海边' };
  io.request.mockResolvedValueOnce({ data: { day: 3 } }).mockRejectedValueOnce(new Error('拒绝写入'));
  await expect(commit(change)).rejects.toThrow();
  expect(app.messages[0].extra).toEqual({ retained: 5 });
  expect(app.mvuVariables.stat_data).toEqual({});
  io.request.mockResolvedValueOnce({ data: { day: 3 } }).mockResolvedValueOnce({ ok: true });
  await commit(change);
  const [path, init] = io.request.mock.calls.at(-1) ?? [];
  expect(path).toBe('/variables');
  const { expected, data } = JSON.parse(init.body);
  expect(expected).toMatchObject({ messageId: 1, characterId: 'a', sessionData: { day: 3 } });
  expect(data.stat_data.day).toBe(3);
  expect(app.messages[0].extra).toMatchObject({ retained: 5, mvu: data });
  expect(app.mvuVariables.stat_data).toEqual(data.stat_data);
});
