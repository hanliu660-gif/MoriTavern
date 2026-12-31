import { beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '../api';
import { importSessionFile } from './chatImport';

vi.mock('../api', () => ({
  createSession: vi.fn(async () => ({ id: 'new' })),
  importChat: vi.fn(async () => ({ imported: 1, ok: true })),
  importChatJsonl: vi.fn(async () => ({ imported: 2, ok: true })),
  isJsonlChatText: (_: string, name: string) => name.endsWith('.jsonl'),
}));
const file = { name: '旧线.json', text: async () => '[{"role":"user","content":"x"}]' };
const owner = { characterId: 'c', name: '甲' };
const target = { ...owner, replace: { id: 'b', title: '支线乙', count: 7 } };

describe('聊天记录导入目标', () => {
  beforeEach(() => vi.clearAllMocks());
  it('默认新建，保留旧会话', async () => {
    await importSessionFile(file, owner, async () => true);
    expect(api.createSession).toHaveBeenCalledWith('c', expect.any(String));
    expect(api.importChat).toHaveBeenCalledWith('new', expect.any(Array));
  });
  it('覆盖要点名目标与消息数，取消不写入', async () => {
    const confirm = vi.fn(async () => false);
    await importSessionFile(file, target, confirm);
    expect(confirm).toHaveBeenCalledWith(expect.objectContaining({ message: expect.stringMatching(/甲.*支线乙.*7 条/) }));
    expect(api.createSession).not.toHaveBeenCalled();
    expect(api.importChat).not.toHaveBeenCalled();
  });
  it('确认后只覆盖选中的会话', async () => {
    await importSessionFile({ ...file, name: '旧线.jsonl' }, target, async () => true);
    expect(api.importChatJsonl).toHaveBeenCalledWith('b', expect.any(String));
    expect(api.createSession).not.toHaveBeenCalled();
  });
  it('空数组和非聊天文件不能抹掉旧消息', async () => {
    for (const body of ['[]', '{}', '[{}]']) {
      await expect(importSessionFile({ ...file, text: async () => body }, target, async () => true)).rejects.toThrow();
    }
    expect(api.importChat).not.toHaveBeenCalled();
  });
});
