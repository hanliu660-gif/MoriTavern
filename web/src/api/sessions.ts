// 会话 / 消息 API(含 history / clear / export / import)
import { ApiError, apiErrorMessage, authorizedFetch, BASE, request, retryOnUnauthorized } from './client';
import { rememberHistoryCount } from './historyCount';
import {
  requireArrayField,
  requireNullableObjectField,
  requireStringMapField,
} from './shape';
import type {
  ChatMessage,
  MessageRecord,
  MvuSnapshot,
  SessionInfo,
  SessionWithCharacter,
  StMessage,
} from './types';

export async function listSessions(characterId: string): Promise<SessionInfo[]> {
  const data = await request<unknown>(`/chat/sessions?character_id=${encodeURIComponent(characterId)}`);
  // 形状闸门:调用方直接落列表渲染/计算长度
  return requireArrayField<SessionInfo>(data, 'sessions', '会话列表');
}

/** 全部会话(联表角色名 + 消息数)——角色档案 */
export async function listAllSessions(): Promise<SessionWithCharacter[]> {
  const data = await request<unknown>('/chat/sessions');
  return requireArrayField<SessionWithCharacter>(data, 'sessions', '会话列表');
}

/** 新建会话;greetingIndex 指定开场序号(0=主开场,1..=备用开场;缺省 0) */
export async function createSession(characterId: string, title?: string, greetingIndex?: number): Promise<SessionInfo> {
  return request('/chat/sessions', {
    method: 'POST',
    body: JSON.stringify({
      character_id: characterId,
      title,
      ...(greetingIndex !== undefined ? { greeting_index: greetingIndex } : {}),
    }),
  });
}

interface RegreetGuard {
  expected_character_id: string;
  expected_message_count: number;
  expected_last_message_id: number | null;
}

/** 原位更换空会话或未经修改的开场，服务端在写入前再次核实目标。 */
export async function regreetSession(sessionId: string, greetingIndex: number, guard: RegreetGuard): Promise<{ ok: boolean }> {
  return request<{ ok: boolean }>(`/chat/sessions/${encodeURIComponent(sessionId)}/regreet`, {
    method: 'POST',
    body: JSON.stringify({ greeting_index: greetingIndex, ...guard }),
  });
}

export async function deleteSession(id: string): Promise<void> {
  await request<void>(`/chat/sessions/${id}`, { method: 'DELETE' });
}

/** 重命名会话标题(PATCH /api/chat/sessions/{id}) */
export async function renameSession(
  sessionId: string,
  title: string,
): Promise<{ ok: boolean; session: SessionInfo }> {
  return request(`/chat/sessions/${encodeURIComponent(sessionId)}`, {
    method: 'PATCH',
    body: JSON.stringify({ title }),
  });
}

/** 从指定楼层(或会话末尾)创建分支会话(POST /api/chat/sessions/{id}/fork) */
export async function forkSession(
  sessionId: string,
  body: { upto_message_id?: number; title?: string } = {},
): Promise<{ ok: boolean; session: SessionInfo; message_count: number }> {
  return request(`/chat/sessions/${encodeURIComponent(sessionId)}/fork`, {
    method: 'POST',
    body: JSON.stringify(body),
  });
}

export async function fetchHistory(sessionId: string): Promise<ChatMessage[]> {
  // 展开值等于原文时允许省略。空字符串是有效的宏结果，渲染端只用 ?? 回退。
  const data = await request<unknown>(`/chat/history?session_id=${encodeURIComponent(sessionId)}&compact=true`);
  // 形状闸门:历史消息直接驱动聊天渲染,undefined 会让窗口空白且无从提示
  const messages = requireArrayField<ChatMessage>(data, 'messages', '聊天历史');
  rememberHistoryCount(messages, sessionId, data);
  return messages;
}

/** 角色扮演 Agent 记录(只读):agent_sessions.state/plan/step_index + tool_calls。
 *  无记录时后端返回 trace: null,前端保持空闲态(实跑问题 4)。 */
export interface AgentTrace {
  state: string;
  plan: string[];
  step_index: number;
  tool_calls: Array<{
    id: string;
    name: string;
    input: unknown;
    output: unknown;
    duration_ms: number;
    created_at: string;
    /** 工具来源(`builtin`/`plugin`/`mcp`;PLGM 3.3 起后端按当前注册表回填,已注销工具缺省) */
    origin?: string;
    /** 本次调用成功落库的回退快照 id(批 D-1;非写工具/旧记录/开关关缺省)——
     *  历史重载后「回退到此处」按此精确绑定,不再凭工具名启发式猜测 */
    snapshot_id?: string | null;
  }>;
}

/** GET /api/chat/sessions/{id}/agent/trace:切会话/重启后恢复右侧 Agent 面板记录 */
export async function fetchAgentTrace(sessionId: string): Promise<AgentTrace | null> {
  const data = await request<unknown>(
    `/chat/sessions/${encodeURIComponent(sessionId)}/agent/trace`,
  );
  // 形状闸门:trace 可为 null(无记录是合法状态),但字段缺失属形状异常
  return requireNullableObjectField<AgentTrace>(data, 'trace', 'Agent 记录');
}

export async function updateMessage(sessionId: string, id: number, content: string): Promise<ChatMessage> {
  return request(`/chat/messages/${id}?session_id=${encodeURIComponent(sessionId)}`, {
    method: 'PUT',
    body: JSON.stringify({ content }),
  });
}

export async function deleteMessage(sessionId: string, id: number): Promise<void> {
  await request(`/chat/messages/${id}?session_id=${encodeURIComponent(sessionId)}`, { method: 'DELETE' });
}

/** 切换消息 swipe 版本(阶段六 6f):返回激活版本内容、版本索引与还原后的 extra */
export async function swipeMessage(
  sessionId: string,
  id: number,
  swipeId: number,
): Promise<{ content: string; swipe_id: number; swipes_count: number; extra?: Record<string, unknown> }> {
  return request(`/chat/messages/${id}/swipe?session_id=${encodeURIComponent(sessionId)}`, {
    method: 'POST',
    body: JSON.stringify({ swipe_id: swipeId }),
  });
}

/** 截断:保留 anchorId 消息,删除其后所有消息(供「编辑用户消息后重发」) */
export async function truncateMessages(
  sessionId: string,
  anchorId: number,
): Promise<{ ok: boolean; deleted: number }> {
  return request(`/chat/sessions/${encodeURIComponent(sessionId)}/truncate`, {
    method: 'POST',
    body: JSON.stringify({ anchor_id: anchorId }),
  });
}

export interface MvuTarget {
  character_id: string;
  message_id: number;
  content: string;
  swipe_id: number;
}

function postMvu<T>(sid: string, action: string, body: unknown, signal?: AbortSignal) {
  return request<T>(`/chat/sessions/${encodeURIComponent(sid)}/mvu/${action}`, {
    method: 'POST', body: JSON.stringify(body), signal,
  });
}

export function previewMvuRetry(sid: string, input: MvuTarget & {
  base: Record<string, unknown>;
  model: string;
}, signal?: AbortSignal) {
  return postMvu<{ ok: boolean; stat_data: Record<string, unknown> }>(sid, 'retry-preview', input, signal);
}

export function applyManualMvu(sid: string, input: MvuTarget & {
  operation: 'pin' | 'replay' | 'retry';
  latest_id: number;
  expected: Record<string, unknown> | null;
  next?: MvuSnapshot;
  live?: Record<string, unknown>;
}) {
  return postMvu<{ ok: boolean; mvu: MvuSnapshot & { snapshot?: boolean }; live: boolean }>(sid, 'apply', input);
}

export function compactMvu(sid: string, input: {
  character_id: string; latest_id: number; keep: number; apply: boolean;
}, signal?: AbortSignal) {
  return postMvu<{ ok: boolean; count: number; bytes: number }>(sid, 'compact', input, signal);
}

/** 保存消息 mvu 变量快照到 extra.mvu */
export async function saveMessageVariables(
  sessionId: string,
  id: number,
  snap: MvuSnapshot,
): Promise<MessageRecord> {
  return request<MessageRecord>(`/chat/messages/${id}/variables?session_id=${encodeURIComponent(sessionId)}`, {
    method: 'PATCH',
    body: JSON.stringify(snap),
  });
}

/** 覆盖会话级 mvu 变量树(整树覆写;用于编辑/重发截断后的变量回滚) */
export async function saveAssistantVars(
  sessionId: string,
  statData: Record<string, unknown>,
): Promise<{ ok: boolean }> {
  return request<{ ok: boolean }>(
    `/chat/sessions/${encodeURIComponent(sessionId)}/assistant-vars`,
    {
      method: 'PUT',
      body: JSON.stringify({ stat_data: statData }),
    },
  );
}

/** 获取角色 [InitVar] 初始变量条目 */
export async function fetchInitVars(characterId: string): Promise<Record<string, string>> {
  const data = await request<unknown>(
    `/chat/init-vars?character_id=${encodeURIComponent(characterId)}`,
  );
  // 形状闸门:变量树会被逐键渲染/做模板替换,非对象会让替换逻辑静默失效
  return requireStringMapField(data, 'entries', '初始变量');
}

export async function clearMessages(sessionId: string): Promise<void> {
  await request<{ ok: boolean }>('/chat/clear', { method: 'POST', body: JSON.stringify({ session_id: sessionId }) });
}

export async function exportChat(sessionId: string): Promise<{ session_id: string; messages: StMessage[] }> {
  return request(`/export/chat?session_id=${encodeURIComponent(sessionId)}`);
}

export async function importChat(sessionId: string, messages: StMessage[]): Promise<{ ok: boolean; imported: number }> {
  return request('/import/chat', { method: 'POST', body: JSON.stringify({ session_id: sessionId, messages }) });
}

/** 导出 SillyTavern 标准 `.jsonl` 聊天记录（含 header、swipes、swipe_id、extra） */
export async function exportChatJsonl(sessionId: string): Promise<string> {
  const res = await retryOnUnauthorized(() =>
    authorizedFetch(`${BASE}/export/chat/jsonl?session_id=${encodeURIComponent(sessionId)}`, {}, false),
  );
  if (!res.ok) {
    let body: { error?: string; code?: string } = {};
    try {
      body = (await res.json()) as { error?: string; code?: string };
    } catch {
      /* 非 JSON 错误体 */
    }
    const code = body.code ?? (res.status === 401 ? 'UNAUTHORIZED' : undefined);
    throw new ApiError(res.status, code, body.error, apiErrorMessage(res.status, code, body.error));
  }
  return res.text();
}

/** 导入 SillyTavern 标准 `.jsonl` 聊天记录（原子替换当前会话） */
export async function importChatJsonl(
  sessionId: string,
  jsonl: string,
): Promise<{ ok: boolean; imported: number; user_name?: string; character_name?: string }> {
  return request('/import/chat/jsonl', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId, jsonl }),
  });
}

/** 判断文本/文件名是否为 SillyTavern `.jsonl` 聊天记录（兼容多行 NDJSON 或单行 ST 消息对象） */
export function isJsonlChatText(text: string, fileName?: string): boolean {
  if (fileName && /\.(?:jsonl|ndjson)$/i.test(fileName.trim())) return true;
  const trimmed = text.trim();
  if (!trimmed || trimmed.startsWith('[')) return false;
  const lines = trimmed.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  if (lines.length === 0) return false;
  if (lines.length > 1) {
    try {
      const first = JSON.parse(lines[0]) as unknown;
      return typeof first === 'object' && first !== null && !Array.isArray(first);
    } catch {
      return false;
    }
  }
  try {
    const obj = JSON.parse(lines[0]) as Record<string, unknown>;
    if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return false;
    if (Array.isArray(obj.messages)) return false;
    return 'mes' in obj || 'chat_metadata' in obj || 'character_name' in obj;
  } catch {
    return false;
  }
}
