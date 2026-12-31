import { beforeEach, expect, it, vi } from 'vitest';
import { captureStory, collectContext, storyCurrent, type StoryState } from './context';
import * as books from '../api/worldbooks';
import * as memory from '../api/memory';
import { request } from '../api/client';

vi.mock('../api/worldbooks', () => ({
  getCharacterWorldEntries: vi.fn(async () => [{ id: 3, enabled: true, comment: '家', content: '白墙', keys: ['自定义'] }]),
  listWorldBooks: vi.fn(async () => [{ id: 'bound', character_id: 'a', enabled: true, source: 'upload' },
    { id: 'other', character_id: 'b', enabled: true, source: 'upload' },
    { id: 'global', character_id: null, enabled: true, source: 'upload' }]),
  getWorldBookEntries: vi.fn(async () => [{ id: 3, enabled: true, comment: '河', content: '晴' }]),
}));
vi.mock('../api/memory', () => ({ listMemories: vi.fn(async () => [
  { id: 7, character_id: 'a', content: '小船' }, { id: 8, character_id: 'b', content: '不应可见' },
]) }));
vi.mock('../api/client', () => ({ request: vi.fn(async () => ({ data: { mood: '安静', constructor: 3, bad: { prototype: 'hidden' } } })) }));

const appearance = { theme: 'wood', mobile: false, dark: false };
function reader(): StoryState {
  return {
    chatUnavailable: false, chatRevision: 1, generating: false, currentCharacterId: 'a', currentSessionId: 's',
    currentCharacter: { id: 'a', chara_name: '舟', name: '原名', description: '角色简介', first_mes: '你好' },
    sessions: [{ id: 's', character_id: 'a', title: '开头' }],
    messages: Array.from({ length: 240 }, (_, i) => ({
      id: i + 1, role: 'assistant' as const, content: '正文' + i, reasoning: '不应可见', extra: { private: '不应可见' },
    })),
  };
}
beforeEach(() => vi.clearAllMocks());
it('纯主题不会取聊天历史、角色资料或发出敏感数据请求', async () => {
  const app = reader();
  expect(await collectContext(app, captureStory(app), ['theme'], appearance)).toEqual({ appearance });
  expect(memory.listMemories).not.toHaveBeenCalled();
  expect(books.listWorldBooks).not.toHaveBeenCalled();
  expect(request).not.toHaveBeenCalled();
});
it('只读本次授权可见的正文和当前对象，消息按时间保留最近 100 条', async () => {
  const app = reader();
  app.messages.push({ id: -8, role: 'assistant', content: '生成中', streaming: true, extra: {} });
  const c = await collectContext(app, captureStory(app),
    ['character.read', 'worldbook.read', 'memory.read', 'variables.read', 'chat.read'], appearance);
  expect(c.messages?.length).toBe(100);
  expect(c.messages?.[0]).toEqual({ id: 141, role: 'assistant', content: '正文140' });
  expect(c.character?.name).toBe('舟');
  expect(c.entries?.map(e => e.content)).toEqual(['白墙', '晴']);
  expect(c.entries?.[0].id).not.toBe(c.entries?.[1].id);
  expect(c.memories).toEqual([{ id: '7', content: '小船' }]);
  expect(c.variables).toEqual({ mood: '安静' });
  expect(JSON.stringify(c)).not.toMatch(/不应可见|自定义|生成中|隐藏/);
  expect(books.getWorldBookEntries).toHaveBeenCalledTimes(1);
});
it('历史异常不提供旧正文，选择变更后即使切回同一对象也丢弃迟到数据', async () => {
  const app = reader();
  app.chatUnavailable = true;
  expect(await collectContext(app, captureStory(app), ['chat.read', 'variables.read'], appearance)).toEqual({ appearance });
  app.chatUnavailable = false;
  const ticket = captureStory(app);
  const result = collectContext(app, ticket, ['memory.read'], appearance);
  app.chatRevision++;
  expect(storyCurrent(app, ticket)).toBe(false);
  await expect(result).rejects.toThrow();
});
it('32K 大会话按末尾取样并限制 JSON 字节数，超长 Unicode 不产生无效代理对', async () => {
  const app = reader();
  const value = '\n😅'.repeat(10000);
  app.messages = Array.from({ length: 32768 }, (_, i) => ({
    id: i + 1, role: 'assistant', content: value, extra: {},
  }));
  const context = await collectContext(app, captureStory(app), ['chat.read'], appearance);
  expect(context.messages?.at(-1)?.id).toBe(32768);
  expect(new TextEncoder().encode(JSON.stringify(context)).length).toBeLessThanOrEqual(256 * 1024);
});
