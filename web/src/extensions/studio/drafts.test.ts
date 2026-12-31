import { IDBFactory } from 'fake-indexeddb';
import { describe, expect, it, vi } from 'vitest';
import { blankProject } from './files';
import { draftBook, DraftConflict, VERSION_LIMIT, type Work } from './drafts';

const demo = (name: string): Work => ({ ...blankProject(), name, history: [], instruction: '' });

describe('按资料库隔离的版本草稿', () => {
  it('跨库同名项目不互相读取，打开旧快照、另存副本与删除互不影响', async () => {
    const db = new IDBFactory();
    const a = draftBook('lib-a', db);
    const b = draftBook('lib-b', db);
    const v1 = await a.save('note', null, demo('初稿'), '首次保存');
    await b.save('note', null, demo('另一库'), '首次保存');
    const v2 = await a.save('note', v1.revision, demo('终稿'), '手动保存');
    expect((await b.list()).map(m => m.name)).toEqual(['另一库']);
    expect((await a.load('note', v1.revision)).work.name).toBe('初稿');
    const current = await a.load('note');
    expect(current.head).toEqual(v2);
    expect(current.work.name).toBe('终稿');
    await a.save('copy', null, current.work, '另存副本');
    await a.remove('note', v2.revision);
    await expect(a.load('note')).rejects.toThrow();
    expect((await a.list()).map(h => h.id)).toEqual(['copy']);
    expect((await b.load('note')).work.name).toBe('另一库');
  });

  it('并发保存只允许一方成功，陈旧版本不能覆盖或删除数据', async () => {
    const db = new IDBFactory();
    const first = draftBook('lib', db);
    const second = draftBook('lib', db);
    const head = await first.save('note', null, demo('共享'), '保存');
    const results = await Promise.allSettled([
      first.save('note', head.revision, demo('左侧'), '左'),
      second.save('note', head.revision, demo('右侧'), '右'),
    ]);
    expect(results.filter(r => r.status === 'fulfilled')).toHaveLength(1);
    await expect(second.remove('note', head.revision)).rejects.toBeInstanceOf(DraftConflict);
    await expect(second.save('note', null, demo('同名'), '保存')).rejects.toBeInstanceOf(DraftConflict);
    expect((await first.load('note')).head.versions).toHaveLength(2);
  });

  it('AI 采纳前与采纳后同时写入，最近多个版本可恢复，超限淘汰最旧记录', async () => {
    const book = draftBook('mine', new IDBFactory());
    let head = await book.save('draft', null, demo('已采纳'), '采纳 AI', demo('未保存的手写部分'));
    expect(head.versions.map(v => v.label)).toEqual(['采纳 AI', '采纳前']);
    expect((await book.load('draft', head.versions[1].revision)).work.name).toBe('未保存的手写部分');
    for (let n = 0; n < VERSION_LIMIT; n++) head = await book.save('draft', head.revision, demo('草稿 ' + n), '保存');
    expect(head.versions).toHaveLength(VERSION_LIMIT);
    await expect(book.load('draft', 1)).rejects.toThrow();
    expect((await book.load('draft')).head.revision).toBe(VERSION_LIMIT + 2);
  });

  it('文件不合法或创建事务失败时不宣称写入成功', async () => {
    const db = new IDBFactory();
    const book = draftBook('mine', db);
    const head = await book.save('note', null, demo('原文'), '保存');
    await expect(book.save('note', head.revision, { ...demo('无效'), files: [] }, '保存')).rejects.toThrow();
    expect((await book.load('note')).work.name).toBe('原文');
    vi.spyOn(db, 'open').mockImplementationOnce(() => { throw new Error('不可用'); });
    await expect(book.list()).rejects.toThrow(/不可用|草稿/);
    expect((await book.load('note')).work.name).toBe('原文');
  });
});
