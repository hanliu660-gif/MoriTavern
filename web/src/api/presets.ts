// 多预设库 + ST 完整 messages[] 装配预览 + 会话级作者注 API 封装。
import { ApiError, apiErrorMessage, authorizedFetch, BASE, request, retryOnUnauthorized } from './client';
import { checkedRegexScripts } from './regexResponse';
import type {
  AssembledMessagePreview,
  AuthorNoteConfig,
  PresetLibraryEntry,
  PresetLibraryMeta,
  PromptInjectConfig,
  StPresetDocument,
  StPromptOrderEntry,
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

export async function getPreset(id: string): Promise<PresetLibraryEntry> {
  const { preset } = await request<{ preset: PresetLibraryEntry }>(`/presets/${encodeURIComponent(id)}`);
  return preset;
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
  const result = await res.json() as PresetImportResponse;
  const preset = result?.preset;
  if (result?.ok !== true || !preset?.id || !preset.name || !Array.isArray(preset.document?.prompts) ||
      !Array.isArray(result.presets) || !Number.isInteger(result.imported_regex) || result.imported_regex < 0 ||
      (opts?.activate && (result.active_id !== preset.id || !activePresetMatches(result.config, preset.id)))) {
    throw new Error('服务未确认预设导入结果，请先查看预设库，避免重复导入。');
  }
  return result;
}

export async function updatePreset(
  id: string,
  patch: { name?: string; document?: StPresetDocument } |
    { switches: { character_id: string; updated_at: number; changes: StPromptOrderEntry[] } },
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

function activePresetMatches(config: PromptInjectConfig | null | undefined, id: string): boolean {
  return config?.mode === 'st_preset' && config.active_preset_id === id && Array.isArray(config.st_preset?.prompts);
}

export async function activateDefaultPreset() {
  const result = await request<{
    ok: boolean;
    active_id: string | null;
    presets: PresetLibraryMeta[];
    config: PromptInjectConfig;
  }>('/presets/default', { method: 'POST' });
  if (result?.ok !== true || result.active_id !== null || !Array.isArray(result.presets) ||
      result.config?.mode !== 'st_preset' || result.config.active_preset_id != null ||
      result.config.st_preset != null) {
    throw new Error('未能确认已切回默认预设。');
  }
  return result;
}

export async function activatePreset(id: string) {
  const result = await request<{
    ok: boolean;
    preset: PresetLibraryEntry;
    presets: PresetLibraryMeta[];
    config: PromptInjectConfig;
  }>(`/presets/${encodeURIComponent(id)}/activate`, { method: 'POST' });
  if (result?.ok !== true || result.preset?.id !== id || !result.preset.name ||
      !Array.isArray(result.presets) || !activePresetMatches(result.config, id)) {
    throw new Error('服务未确认切换到所选预设，请重新打开预设库核对。');
  }
  return result;
}

interface SamplingResult {
  ok: boolean;
  applied: string[];
  settings: {
    default_temperature: number;
    default_top_p: number;
    default_max_tokens: number;
    max_context_tokens: number;
  };
}

export async function applyPresetSampling(id: string): Promise<SamplingResult> {
  const result = await request<SamplingResult>(`/presets/${encodeURIComponent(id)}/apply-sampling`, { method: 'POST' });
  const s = result?.settings;
  if (result?.ok !== true || !Array.isArray(result.applied) ||
      !result.applied.every(field => typeof field === 'string') || !s ||
      ![s.default_temperature, s.default_top_p, s.default_max_tokens, s.max_context_tokens].every(Number.isFinite)) {
    throw new Error('服务未确认采样参数已同步，请重新加载设置。');
  }
  return result;
}

export async function getActivePresetRegexScripts(
  characterId?: string | null,
  reportScope?: (name: string | null) => void,
): Promise<import('./types').RegexScript[]> {
  const tail = characterId ? `?character_id=${encodeURIComponent(characterId)}` : '';
  const res = await request<{ ok: boolean; scripts?: import('./types').RegexScript[]; preset_name?: string | null }>(
    `/presets/active-regex${tail}`,
  );
  const rules = checkedRegexScripts(res);
  reportScope?.(typeof res.preset_name === 'string' ? res.preset_name : null);
  return rules;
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
