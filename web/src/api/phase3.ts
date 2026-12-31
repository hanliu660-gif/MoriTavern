// Phase 3.3 API 客户端：剧情分支树、角色书架聚合统计、干净阅读版导出
import { authorizedFetch, BASE, request } from './client';

export interface BranchTreeNode {
  id: string;
  character_id: string;
  title: string;
  created_at: string;
  updated_at: string;
  parent_session_id: string | null;
  fork_from_message_id: number | null;
  fork_excerpt?: string;
  branch_label: string;
  starred: boolean;
  depth: number;
  message_count: number;
  char_count: number;
}

export interface CharacterBookshelfStat {
  character_id: string;
  session_count: number;
  message_count: number;
  total_chars: number;
  last_played_at: string | null;
  tags: string[];
}

export async function getSessionBranchTree(characterId: string): Promise<BranchTreeNode[]> {
  const res = await request<{ ok: boolean; nodes: BranchTreeNode[] }>(
    `/chat/sessions/tree?character_id=${encodeURIComponent(characterId)}`,
  );
  return res.nodes ?? [];
}

export async function updateSessionBranchMeta(
  sessionId: string,
  payload: { branch_label?: string; starred?: boolean },
): Promise<{ branch_label: string; starred: boolean }> {
  const res = await request<{ ok: boolean; meta: { branch_label: string; starred: boolean } }>(
    `/chat/sessions/${encodeURIComponent(sessionId)}/meta`,
    {
      method: 'PATCH',
      body: JSON.stringify(payload),
    },
  );
  return res.meta;
}

export async function getCharacterBookshelf(): Promise<CharacterBookshelfStat[]> {
  const res = await request<{ ok: boolean; stats: CharacterBookshelfStat[] }>('/characters/bookshelf');
  if (res?.ok !== true || !Array.isArray(res.stats)) throw new Error('未能读取角色书架。');
  const seen = new Set<string>();
  for (const item of res.stats) {
    if (!item || typeof item.character_id !== 'string' || !item.character_id.trim() || seen.has(item.character_id)
      || !Array.isArray(item.tags) || !item.tags.every(t => typeof t === 'string')
      || ![item.session_count, item.message_count, item.total_chars].every(n => Number.isSafeInteger(n) && n >= 0)) {
      throw new Error('书架数据不完整，请重新读取。');
    }
    seen.add(item.character_id);
  }
  return res.stats;
}

export async function fetchCleanChatExport(
  sessionId: string,
  format: 'md' | 'html',
): Promise<string> {
  const res = await authorizedFetch(
    `${BASE}/export/chat/clean?session_id=${encodeURIComponent(sessionId)}&format=${format}`,
    { method: 'GET' },
    false,
  );
  if (!res.ok) {
    throw new Error(`导出失败（HTTP ${res.status}）`);
  }
  return res.text();
}
