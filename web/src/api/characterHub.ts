// 角色档案与存档统计中心 API 客户端（Character Hub）
// 对应后端：
//   GET  /api/characters/{id}/overview   — 单角色深度统计、游玩时长与全部会话摘录/体积
//   POST /api/characters/{id}/playtime   — 上报前台活跃游玩心跳增量
//   POST /api/characters/{id}/duplicate  — 复制角色卡（含头像与设定）
//   GET  /api/characters/{id}/export     — 导出 ST 兼容 V2/V3 双写 PNG
import { authorizedFetch, BASE, request } from './client';
import { parseContentDispositionFilename } from './stMigrate';
import { sanitizeExportFileName, saveBlobFile, type ExportResult } from '../exportFile';
import type { CharacterRecord } from './types';

export type CharacterHubTab = 'stats' | 'worldbook' | 'persona' | 'overview';

export interface CharacterOverviewStats {
  playtime_seconds: number;
  tracked_playtime_seconds: number;
  estimated_playtime_seconds: number;
  total_chars: number;
  assistant_chars: number;
  user_chars: number;
  assistant_ratio: number;
  user_ratio: number;
  message_count: number;
  assistant_messages: number;
  user_messages: number;
  session_count: number;
  total_bytes: number;
  last_active_at: string | null;
}

export interface CharacterSessionSummary {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
  message_count: number;
  char_count: number;
  assistant_chars: number;
  user_chars: number;
  storage_bytes: number;
  last_excerpt: string;
  last_role: 'user' | 'assistant' | null;
  is_latest: boolean;
  parent_session_id: string | null;
  branch_label: string;
  starred: boolean;
}

export interface CharacterOverview {
  character_id: string;
  tags: string[];
  embedded_worldbook_entries: number;
  greeting_count: number;
  stats: CharacterOverviewStats;
  sessions: CharacterSessionSummary[];
}

export async function getCharacterOverview(id: string): Promise<CharacterOverview> {
  const res = await request<{ ok: boolean; overview: CharacterOverview }>(
    `/characters/${encodeURIComponent(id)}/overview`,
  );
  const data = res?.overview;
  if (res?.ok !== true || !data || data.character_id !== id || !data.stats
    || typeof data.stats !== 'object' || Array.isArray(data.stats)
    || !Array.isArray(data.sessions) || !Array.isArray(data.tags) || !data.tags.every(t => typeof t === 'string')) {
    throw new Error('角色档案未能完整读取，请重新打开。');
  }
  return data;
}

export async function recordCharacterPlaytime(
  id: string,
  payload: { session_id?: string | null; delta_seconds: number },
  opts: { keepalive?: boolean } = {},
): Promise<{ tracked_seconds: number; updated_at: string } | null> {
  const secs = Math.floor(payload.delta_seconds);
  if (!id || secs <= 0) return null;
  if (opts.keepalive) {
    try {
      await authorizedFetch(
        `${BASE}/characters/${encodeURIComponent(id)}/playtime`,
        {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            session_id: payload.session_id ?? undefined,
            delta_seconds: secs,
          }),
          keepalive: true,
        },
        false,
      );
    } catch {
      /* 页面卸载阶段上报失败静默忽略 */
    }
    return null;
  }
  return request<{ ok: boolean; tracked_seconds: number; updated_at: string }>(
    `/characters/${encodeURIComponent(id)}/playtime`,
    {
      method: 'POST',
      body: JSON.stringify({
        session_id: payload.session_id ?? undefined,
        delta_seconds: secs,
      }),
    },
  );
}

export async function duplicateCharacter(id: string): Promise<CharacterRecord> {
  return request<CharacterRecord>(`/characters/${encodeURIComponent(id)}/duplicate`, {
    method: 'POST',
  });
}

export async function downloadCharacterPng(
  id: string,
  fallbackName: string,
): Promise<ExportResult> {
  const res = await authorizedFetch(
    `${BASE}/characters/${encodeURIComponent(id)}/export`,
    { method: 'GET' },
    false,
  );
  if (!res.ok) {
    throw new Error(`导出角色卡失败（HTTP ${res.status}）`);
  }
  const blob = await res.blob();
  const fallback = `${sanitizeExportFileName(fallbackName || 'character', 'character')}.png`;
  const fileName = parseContentDispositionFilename(res, fallback);
  return saveBlobFile(fileName, blob, {
    filterName: '角色卡 PNG',
    extensions: ['png'],
    mimeType: 'image/png',
  });
}
