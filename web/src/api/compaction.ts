// 会话压缩高级 API 客户端：状态与摘要查看、副 API/策略偏好、人工纠偏编辑、大总结归档、单步回退。
import { request } from './client';

export interface CompactionPrefs {
  connection_id: string;
  model_override: string;
  context_window?: number;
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
  edit_backups?: Array<Omit<CompactionLatest, 'segment_count' | 'char_count'>>;
}

type SummaryRecord = Omit<CompactionLatest, 'segment_count' | 'char_count'>;
type SummaryUpdate = { latest: SummaryRecord };

function validRecord(value: SummaryRecord): boolean {
  return Number.isSafeInteger(value?.upto_message_id) && typeof value?.summary === 'string'
    && typeof value?.created_at === 'string' && typeof value?.model === 'string';
}

async function confirmed<T extends object>(
  path: string, init: RequestInit, complete: (response: T) => boolean,
): Promise<T & { ok: boolean }> {
  const response = await request<T & { ok: boolean }>(path, init);
  if (response?.ok !== true || !complete(response)) {
    throw new Error('压缩操作回执缺失或与提交内容不符，请先核对当前状态。');
  }
  return response;
}

export async function getCompactionStatus(sessionId: string): Promise<CompactionStatus> {
  const q = sessionId ? `?session_id=${encodeURIComponent(sessionId)}` : '';
  const status = await request<CompactionStatus & { ok: boolean }>(`/chat/compact/status${q}`);
  const p = status?.prefs;
  if (status?.ok !== true || !p || !['off', 'manual', 'auto'].includes(status.mode)
      || ![status.threshold, status.keep_recent, p.auto_consolidate_segments, p.context_window ?? 0].every(Number.isFinite)
      || ![p.connection_id, p.model_override, p.custom_prompt, p.consolidate_prompt].every(v => typeof v === 'string')
      || typeof p.strip_tags !== 'boolean' || typeof p.disable_rp_snip !== 'boolean'
      || (status.latest !== null && !validRecord(status.latest)) || !Array.isArray(status.history)
      || (status.edit_backups !== undefined && (!Array.isArray(status.edit_backups) || !status.edit_backups.every(validRecord)))) {
    throw new Error('压缩状态回执不完整，未覆盖原有内容。');
  }
  return status;
}

export async function saveCompactionPrefs(prefs: CompactionPrefs): Promise<CompactionPrefs> {
  const res = await request<{ ok: boolean; prefs: CompactionPrefs }>('/chat/compact/prefs', {
    method: 'PUT',
    body: JSON.stringify(prefs),
  });
  const saved = res?.prefs;
  // 服务端会修剪字符串、限制自动归档段数。只接受与提交值一致的完整回执。
  const expected = {
    connection_id: prefs.connection_id.trim(),
    model_override: prefs.model_override.trim(),
    context_window: prefs.context_window ?? 0,
    custom_prompt: prefs.custom_prompt.trim(),
    consolidate_prompt: prefs.consolidate_prompt.trim(),
    disable_rp_snip: prefs.disable_rp_snip,
    strip_tags: prefs.strip_tags,
    auto_consolidate_segments: Math.min(50, prefs.auto_consolidate_segments),
  };
  if (res?.ok !== true || !saved || Object.entries(expected).some(([key, value]) =>
    (key === 'context_window' ? saved.context_window ?? 0 : saved[key as keyof CompactionPrefs]) !== value,
  )) {
    throw new Error('压缩偏好回执不完整或与提交内容不符，请核对后重试。');
  }
  return saved;
}

export interface CompactionProgress {
  phase: 'idle' | 'indexing' | 'summarizing' | 'checking';
  done: number;
  total: number;
}

export function getCompactionProgress(sessionId: string, signal: AbortSignal): Promise<CompactionProgress> {
  return request(`/chat/compact/progress?session_id=${encodeURIComponent(sessionId)}`, { signal });
}

export async function runCompactionNow(
  sessionId: string,
  keepRecent?: number,
): Promise<{ ok: boolean; compacted: boolean; indexed_segments: number }> {
  return confirmed<{ compacted: boolean; indexed_segments: number }>('/chat/compact', {
    method: 'POST',
    body: JSON.stringify({
      session_id: sessionId,
      keep_recent: keepRecent,
    }),
  }, result => typeof result.compacted === 'boolean' && Number.isSafeInteger(result.indexed_segments)
    && result.indexed_segments >= 0);
}

export async function updateCompactionSummary(
  sessionId: string,
  summary: string,
  expected?: CompactionLatest,
): Promise<{ ok: boolean } & SummaryUpdate> {
  return confirmed<SummaryUpdate>('/chat/compact', {
    method: 'PUT',
    body: JSON.stringify({ session_id: sessionId, summary, expected }),
  }, ({ latest }) => validRecord(latest) && latest.summary === summary.trim()
    && (!expected || latest.upto_message_id === expected.upto_message_id));
}

export async function consolidateCompaction(
  sessionId: string,
): Promise<{ ok: boolean } & SummaryUpdate> {
  return confirmed<SummaryUpdate>('/chat/compact/consolidate', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId }),
  }, ({ latest }) => validRecord(latest));
}

export async function rollbackCompaction(sessionId: string): Promise<{ ok: boolean; rolled_back: boolean; index_only?: boolean }> {
  return confirmed<{ rolled_back: boolean; index_only?: boolean }>('/chat/compact/rollback', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId }),
  }, result => typeof result.rolled_back === 'boolean' &&
    (result.index_only === undefined || typeof result.index_only === 'boolean'));
}

export async function clearCompaction(sessionId: string): Promise<{ ok: boolean; cleared: boolean }> {
  return confirmed<{ cleared: boolean }>('/chat/compact/clear', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId }),
  }, result => typeof result.cleared === 'boolean');
}
