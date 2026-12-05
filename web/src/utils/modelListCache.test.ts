import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  filterModelOptions,
  getCachedModels,
  removeCachedModels,
  setCachedModels,
} from './modelListCache';

const mem = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => mem.get(k) ?? null,
  setItem: (k: string, v: string) => void mem.set(k, String(v)),
  removeItem: (k: string) => void mem.delete(k),
  clear: () => mem.clear(),
  key: (i: number) => [...mem.keys()][i] ?? null,
  get length() {
    return mem.size;
  },
});

describe('modelListCache', () => {
  beforeEach(() => mem.clear());

  it('按连接 ID 持久缓存模型列表，baseUrl 变更时自动失效', () => {
    setCachedModels('c1', 'https://gcli.ggchan.dev/v1/', ['gemini-4', 'deepseek-v4', 'gemini-4']);
    expect(getCachedModels('c1', 'https://gcli.ggchan.dev/v1')).toEqual(['gemini-4', 'deepseek-v4']);
    expect(getCachedModels('c1', 'https://other.example/v1')).toEqual([]);
    removeCachedModels('c1');
    expect(getCachedModels('c1')).toEqual([]);
  });

  it('filterModelOptions 按关键词筛选并始终保留当前已选模型', () => {
    const out = filterModelOptions(['gemini-2.5-flash', 'deepseek-chat', 'claude-4'], 'gemini-2.5-flash', 'deep');
    expect(out).toEqual(['gemini-2.5-flash', 'deepseek-chat']);
  });
});
