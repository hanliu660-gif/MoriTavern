// 连接模型列表持久化缓存（localStorage）：
// 按连接 ID 保存上次从 /models 拉取的模型列表，关闭设置或重启应用后秒出下拉，
// 不再要求用户每次点击「从 API 加载」；同时供全局副 API 与压缩面板复用。

const STORAGE_KEY = 'kedai.conn-models-cache.v1';

interface CachedConnModels {
  baseUrl: string;
  models: string[];
  updatedAt: number;
}

type CacheStore = Record<string, CachedConnModels>;

function readStore(): CacheStore {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== 'object') return {};
    return parsed as CacheStore;
  } catch {
    return {};
  }
}

function writeStore(store: CacheStore): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(store));
  } catch {
    // 存储不可用或配额满时静默降级为内存态
  }
}

function normalizeUrl(url?: string): string {
  return (url ?? '').trim().replace(/\/+$/, '');
}

/** 读取某连接的缓存模型列表；若传入 baseUrl 且与缓存时地址不同则忽略旧缓存 */
export function getCachedModels(connId: string, baseUrl?: string): string[] {
  const id = connId.trim();
  if (!id) return [];
  const item = readStore()[id];
  if (!item || !Array.isArray(item.models) || item.models.length === 0) return [];
  if (baseUrl !== undefined && normalizeUrl(baseUrl) && item.baseUrl && normalizeUrl(baseUrl) !== item.baseUrl) {
    return [];
  }
  return item.models.filter((m): m is string => typeof m === 'string' && m.trim().length > 0);
}

/** 写入某连接的模型列表缓存（去重保序） */
export function setCachedModels(connId: string, baseUrl: string, models: string[]): string[] {
  const id = connId.trim();
  const clean = [...new Set(models.map((m) => m.trim()).filter(Boolean))];
  if (!id || clean.length === 0) return clean;
  const store = readStore();
  store[id] = {
    baseUrl: normalizeUrl(baseUrl),
    models: clean,
    updatedAt: Date.now(),
  };
  writeStore(store);
  return clean;
}

/** 删除连接时清理其模型缓存 */
export function removeCachedModels(connId: string): void {
  const id = connId.trim();
  if (!id) return;
  const store = readStore();
  if (!(id in store)) return;
  delete store[id];
  writeStore(store);
}

/** 按关键词过滤模型下拉列表（始终保留当前已选值，防选中项被过滤掉） */
export function filterModelOptions(models: string[], current: string, query: string): string[] {
  const base = [...new Set([current.trim(), ...models].filter(Boolean))];
  const q = query.trim().toLowerCase();
  if (!q) return base;
  const matched = base.filter((m) => m.toLowerCase().includes(q));
  const cur = current.trim();
  if (cur && !matched.includes(cur)) return [cur, ...matched];
  return matched;
}
