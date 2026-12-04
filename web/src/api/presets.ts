// 多预设库 + ST 完整 messages[] 装配预览 + 会话级作者注 API 封装。
import { request } from './client';
import type {
  AssembledMessagePreview,
  AuthorNoteConfig,
  PresetLibraryEntry,
  PresetLibraryMeta,
  PromptInjectConfig,
  StPresetDocument,
} from './types';

export interface PresetListResponse {
  ok: boolean;
  active_id: string | null;
  presets: PresetLibraryMeta[];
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
  return request<PresetListResponse>('/api/presets');
}

export async function getPreset(id: string): Promise<PresetLibraryEntry> {
  const res = await request<{ ok: boolean; preset: PresetLibraryEntry }>(
    `/api/presets/${encodeURIComponent(id)}`,
  );
  return res.preset;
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
  return request<PresetImportResponse>('/api/presets/import', {
    method: 'POST',
    body: fd,
  });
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
  return request(`/api/presets/${encodeURIComponent(id)}`, {
    method: 'PUT',
    body: JSON.stringify(patch),
  });
}

export async function deletePreset(
  id: string,
): Promise<{ ok: boolean; active_id: string | null; presets: PresetLibraryMeta[] }> {
  return request(`/api/presets/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export async function activatePreset(id: string): Promise<{
  ok: boolean;
  preset: PresetLibraryEntry;
  presets: PresetLibraryMeta[];
  config: PromptInjectConfig;
}> {
  return request(`/api/presets/${encodeURIComponent(id)}/activate`, { method: 'POST' });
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
  return request(`/api/presets/${encodeURIComponent(id)}/apply-sampling`, { method: 'POST' });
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
  return request<PresetPreviewResponse>(`/api/presets/preview${tail}`);
}

export async function getAuthorNote(sessionId: string): Promise<AuthorNoteConfig> {
  const res = await request<{ ok: boolean; author_note: AuthorNoteConfig }>(
    `/api/chat/sessions/${encodeURIComponent(sessionId)}/author-note`,
  );
  return res.author_note;
}

export async function saveAuthorNote(
  sessionId: string,
  authorNote: AuthorNoteConfig,
): Promise<AuthorNoteConfig> {
  const res = await request<{ ok: boolean; author_note: AuthorNoteConfig }>(
    `/api/chat/sessions/${encodeURIComponent(sessionId)}/author-note`,
    {
      method: 'PUT',
      body: JSON.stringify({ author_note: authorNote }),
    },
  );
  return res.author_note;
}
