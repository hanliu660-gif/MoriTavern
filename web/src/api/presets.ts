// 多预设库 + ST 完整 messages[] 装配预览 + 会话级作者注 API 封装。
import { ApiError, apiErrorMessage, authorizedFetch, BASE, request, retryOnUnauthorized } from './client';
import type {
  AssembledMessagePreview,
  AuthorNoteConfig,
  PresetLibraryEntry,
  PresetLibraryMeta,
  PromptInjectConfig,
  StPresetDocument,
} from './types';

export type { PresetLibraryMeta };

export interface PresetListResponse {
  ok: boolean;
  active_id: string | null;
  presets: PresetLibraryMeta[];
  character_bindings?: Record<string, string>;
}

export interface PresetImportResponse {
  ok: boolean;
  preset: PresetLibraryEntry;
  active_id: string | null;
  presets: PresetLibraryMeta[];
  imported_regex: number;
  config?: PromptInjectConfig | null;
}

export interface PresetPreviewResponse {
  ok: boolean;
  preset_name: string;
  count: number;
  messages: AssembledMessagePreview[];
}

export async function listPresets(): Promise<PresetListResponse> {
  return request<PresetListResponse>('/presets');
}

export async function bindCharacterPreset(
  characterId: string,
  presetId: string | null,
): Promise<{ ok: boolean; character_id: string; preset_id: string | null; character_bindings: Record<string, string> }> {
  return request(`/presets/character-binding/${encodeURIComponent(characterId)}`, {
    method: 'PUT',
    body: JSON.stringify({ preset_id: presetId }),
  });
}

export async function importPresetFile(
  file: File,
  opts?: { name?: string; activate?: boolean; importRegex?: '' | 'append' | 'replace' },
): Promise<PresetImportResponse> {
  const fd = new FormData();
  fd.append('file', file);
  if (opts?.name) fd.append('name', opts.name);
  if (opts?.activate !== undefined) fd.append('activate', opts.activate ? 'true' : 'false');
  if (opts?.importRegex) fd.append('import_regex', opts.importRegex);
  const res = await retryOnUnauthorized(() =>
    authorizedFetch(`${BASE}/presets/import`, { method: 'POST', body: fd }, false),
  );
  if (!res.ok) {
    let body: { error?: string; code?: string } = {};
    try {
      body = (await res.json()) as { error?: string; code?: string };
    } catch {
      /* 忽略非 JSON 错误体 */
    }
    const code = body.code ?? (res.status === 401 ? 'UNAUTHORIZED' : undefined);
    throw new ApiError(res.status, code, body.error, apiErrorMessage(res.status, code, body.error));
  }
  return (await res.json()) as PresetImportResponse;
}

export async function updatePreset(
  id: string,
  patch: { name?: string; document?: StPresetDocument },
): Promise<{
  ok: boolean;
  preset: PresetLibraryEntry;
  presets: PresetLibraryMeta[];
  config?: PromptInjectConfig | null;
}> {
  return request(`/presets/${encodeURIComponent(id)}`, {
    method: 'PUT',
    body: JSON.stringify(patch),
  });
}

export async function deletePreset(
  id: string,
): Promise<{ ok: boolean; active_id: string | null; presets: PresetLibraryMeta[] }> {
  return request(`/presets/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export async function activatePreset(id: string): Promise<{
  ok: boolean;
  preset: PresetLibraryEntry;
  presets: PresetLibraryMeta[];
  config: PromptInjectConfig;
}> {
  return request(`/presets/${encodeURIComponent(id)}/activate`, { method: 'POST' });
}

export async function applyPresetSampling(id: string): Promise<{
  ok: boolean;
  applied: string[];
  settings: {
    default_temperature: number;
    default_top_p: number;
    default_max_tokens: number;
    max_context_tokens: number;
  };
}> {
  return request(`/presets/${encodeURIComponent(id)}/apply-sampling`, { method: 'POST' });
}

export async function getActivePresetRegexScripts(
  characterId?: string | null,
): Promise<import('./types').RegexScript[]> {
  const tail = characterId ? `?character_id=${encodeURIComponent(characterId)}` : '';
  const res = await request<{ ok: boolean; scripts?: import('./types').RegexScript[] }>(
    `/presets/active-regex${tail}`,
  );
  return Array.isArray(res.scripts) ? res.scripts : [];
}

export async function previewPresetMessages(params?: {
  sessionId?: string | null;
  characterId?: string | null;
  presetId?: string | null;
}): Promise<PresetPreviewResponse> {
  const qs = new URLSearchParams();
  if (params?.sessionId) qs.set('session_id', params.sessionId);
  if (params?.characterId) qs.set('character_id', params.characterId);
  if (params?.presetId) qs.set('preset_id', params.presetId);
  const tail = qs.toString() ? `?${qs.toString()}` : '';
  return request<PresetPreviewResponse>(`/presets/preview${tail}`);
}

export async function getAuthorNote(sessionId: string): Promise<AuthorNoteConfig> {
  const res = await request<{ ok: boolean; author_note: AuthorNoteConfig }>(
    `/chat/sessions/${encodeURIComponent(sessionId)}/author-note`,
  );
  return res.author_note;
}

export async function saveAuthorNote(
  sessionId: string,
  authorNote: AuthorNoteConfig,
): Promise<AuthorNoteConfig> {
  const res = await request<{ ok: boolean; author_note: AuthorNoteConfig }>(
    `/chat/sessions/${encodeURIComponent(sessionId)}/author-note`,
    {
      method: 'PUT',
      body: JSON.stringify({ author_note: authorNote }),
    },
  );
  return res.author_note;
}
