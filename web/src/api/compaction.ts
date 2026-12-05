// 会话压缩高级 API 客户端：状态与摘要查看、副 API/策略偏好、人工纠偏编辑、大总结归档、单步回退。
import { request } from './client';

export interface CompactionPrefs {
  connection_id: string;
  model_override: string;
  custom_prompt: string;
  consolidate_prompt: string;
  disable_rp_snip: boolean;
  strip_tags: boolean;
  auto_consolidate_segments: number;
}

export interface CompactionLatest {
  upto_message_id: number;
  summary: string;
  model: string;
  created_at: string;
  segment_count: number;
  char_count: number;
}

export interface CompactionHistoryItem {
  upto_message_id: number;
  model: string;
  created_at: string;
  segment_count: number;
  char_count: number;
}

export interface CompactionStatus {
  mode: 'off' | 'manual' | 'auto';
  threshold: number;
  keep_recent: number;
  snip_bytes: number;
  prefs: CompactionPrefs;
  total_messages: number;
  compacted_messages: number;
  kept_messages: number;
  pending_compactable: number;
  latest: CompactionLatest | null;
  history: CompactionHistoryItem[];
}

export async function getCompactionStatus(sessionId: string): Promise<CompactionStatus> {
  const q = sessionId ? `?session_id=${encodeURIComponent(sessionId)}` : '';
  return request<CompactionStatus>(`/chat/compact/status${q}`);
}

export async function saveCompactionPrefs(prefs: CompactionPrefs): Promise<CompactionPrefs> {
  const res = await request<{ ok: boolean; prefs: CompactionPrefs }>('/chat/compact/prefs', {
    method: 'PUT',
    body: JSON.stringify(prefs),
  });
  return res.prefs;
}

export async function runCompactionNow(
  sessionId: string,
  keepRecent?: number,
): Promise<{ ok: boolean; compacted: boolean }> {
  return request('/chat/compact', {
    method: 'POST',
    body: JSON.stringify({
      session_id: sessionId,
      keep_recent: keepRecent,
    }),
  });
}

export async function updateCompactionSummary(
  sessionId: string,
  summary: string,
): Promise<{ ok: boolean; latest: { upto_message_id: number; summary: string; model: string; created_at: string } }> {
  return request('/chat/compact', {
    method: 'PUT',
    body: JSON.stringify({ session_id: sessionId, summary }),
  });
}

export async function consolidateCompaction(
  sessionId: string,
): Promise<{ ok: boolean; latest: { upto_message_id: number; summary: string; model: string; created_at: string } }> {
  return request('/chat/compact/consolidate', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId }),
  });
}

export async function rollbackCompaction(sessionId: string): Promise<{ ok: boolean; rolled_back: boolean }> {
  return request('/chat/compact/rollback', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId }),
  });
}

export async function clearCompaction(sessionId: string): Promise<{ ok: boolean; cleared: boolean }> {
  return request('/chat/compact/clear', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId }),
  });
}
