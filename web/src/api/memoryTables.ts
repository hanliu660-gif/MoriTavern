// 结构化记忆表格 API 客户端（Phase 3.1）
import { request } from './client';

export interface MemoryTableColumn {
  key: string;
  label: string;
}

export interface MemoryTableSchema {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  inject_to_prompt: boolean;
  inject_to_image: boolean;
  columns: MemoryTableColumn[];
}

export interface MemoryTableConfig {
  enabled: boolean;
  auto_update: boolean;
  connection_id: string;
  model_override: string;
  inject_heading: string;
  custom_extract_prompt?: string;
  tables: MemoryTableSchema[];
}

export type MemoryTableSnapshot = Record<string, string[][]>;

export interface MemoryTableFloorEntry {
  message_id: number;
  floor_index: number;
  preview: string;
}

export interface SessionMemoryTableState {
  session_id: string;
  snapshot: MemoryTableSnapshot;
  source_message_id: number | null;
  floor_index: number | null;
  total_floors: number;
  snapshot_floors?: MemoryTableFloorEntry[];
}

export async function getMemoryTableConfig(): Promise<MemoryTableConfig> {
  const res = await request<{ ok: boolean; config: MemoryTableConfig }>('/memory-tables/config');
  return res.config;
}

export async function saveMemoryTableConfig(config: MemoryTableConfig): Promise<MemoryTableConfig> {
  const res = await request<{ ok: boolean; config: MemoryTableConfig }>('/memory-tables/config', {
    method: 'PUT',
    body: JSON.stringify(config),
  });
  return res.config;
}

export async function getSessionMemoryTables(
  sessionId: string,
  uptoMessageId?: number,
): Promise<SessionMemoryTableState> {
  const q = typeof uptoMessageId === 'number' ? `?upto_message_id=${uptoMessageId}` : '';
  return request<SessionMemoryTableState>(
    `/memory-tables/session/${encodeURIComponent(sessionId)}${q}`,
  );
}

export async function saveSessionMemoryTables(
  sessionId: string,
  snapshot: MemoryTableSnapshot,
  messageId?: number,
): Promise<{ message_id: number; snapshot: MemoryTableSnapshot }> {
  return request<{ ok: boolean; message_id: number; snapshot: MemoryTableSnapshot }>(
    `/memory-tables/session/${encodeURIComponent(sessionId)}`,
    {
      method: 'PUT',
      body: JSON.stringify({ snapshot, message_id: messageId }),
    },
  );
}

export async function extractSessionMemoryTables(
  sessionId: string,
  messageId?: number,
  mode: 'latest' | 'full' = 'latest',
): Promise<{ message_id: number; applied_ops: number; snapshot: MemoryTableSnapshot }> {
  return request<{ ok: boolean; message_id: number; applied_ops: number; snapshot: MemoryTableSnapshot }>(
    `/memory-tables/session/${encodeURIComponent(sessionId)}/extract`,
    {
      method: 'POST',
      body: JSON.stringify({ message_id: messageId, mode }),
    },
  );
}
