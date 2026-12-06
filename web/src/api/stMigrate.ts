// SillyTavern 一键迁入（本地目录只读扫描 / 官方备份 ZIP）+ 7 类原生双向导出 API 封装（L1）。
import {
  ApiError,
  apiErrorMessage,
  authorizedFetch,
  BASE,
  request,
  retryOnUnauthorized,
} from './client';
import type { UserPersonaConfig } from './types';

export interface DetectedStInstall {
  root_path: string;
  data_root: string;
  users: string[];
  default_user: string;
  layout: string;
}

export interface ScanCategorySummary {
  count: number;
  conflicts: number;
  items: string[];
}

export interface StScanReport {
  source_label: string;
  resolved_user_dir: string;
  users: string[];
  active_user: string;
  characters: ScanCategorySummary;
  chats: ScanCategorySummary;
  worldbooks: ScanCategorySummary;
  presets: ScanCategorySummary;
  regex_scripts: ScanCategorySummary;
  quick_replies: ScanCategorySummary;
  personas: ScanCategorySummary;
  unmatched_chats: string[];
  warnings: string[];
  skipped_secrets: boolean;
  skipped_backups: number;
}

export interface StMigrateOptions {
  characters: boolean;
  chats: boolean;
  worldbooks: boolean;
  presets: boolean;
  regex_scripts: boolean;
  quick_replies: boolean;
  personas: boolean;
  conflict: 'skip' | 'copy';
}

export interface MigrateCategoryReceipt {
  imported: number;
  skipped: number;
  failed: number;
  details: string[];
}

export interface StMigrateReport {
  ok: boolean;
  characters: MigrateCategoryReceipt;
  worldbooks: MigrateCategoryReceipt;
  chats: MigrateCategoryReceipt;
  presets: MigrateCategoryReceipt;
  regex_scripts: MigrateCategoryReceipt;
  quick_replies: MigrateCategoryReceipt;
  personas: MigrateCategoryReceipt;
  warnings: string[];
}

export interface DownloadedAsset {
  blob: Blob;
  fileName: string;
}

async function parseError(res: Response): Promise<never> {
  let body: { error?: string; code?: string } = {};
  try {
    body = (await res.json()) as { error?: string; code?: string };
  } catch {
    /* 忽略非 JSON 错误体 */
  }
  const code = body.code ?? (res.status === 401 ? 'UNAUTHORIZED' : undefined);
  throw new ApiError(res.status, code, body.error, apiErrorMessage(res.status, code, body.error));
}

function parseFilename(res: Response, fallback: string): string {
  const disp = res.headers.get('content-disposition') ?? '';
  const match = /filename="?([^";]+)"?/i.exec(disp);
  return match?.[1]?.trim() || fallback;
}

export async function fetchAuthorizedAsset(
  path: string,
  fallbackName: string,
): Promise<DownloadedAsset> {
  const res = await retryOnUnauthorized(() =>
    authorizedFetch(`${BASE}${path}`, { method: 'GET' }, false),
  );
  if (!res.ok) await parseError(res);
  return {
    blob: await res.blob(),
    fileName: parseFilename(res, fallbackName),
  };
}

/** GET /api/st-migrate/detect：自动探测本机 SillyTavern 目录 */
export async function detectLocalStInstalls(): Promise<DetectedStInstall[]> {
  const data = await request<{ ok: boolean; installs: DetectedStInstall[] }>('/st-migrate/detect');
  return data.installs ?? [];
}

/** POST /api/st-migrate/scan：只读扫描本地 ST 目录 */
export async function scanLocalSt(path: string, userHandle?: string): Promise<StScanReport> {
  const data = await request<{ ok: boolean; scan: StScanReport }>('/st-migrate/scan', {
    method: 'POST',
    body: JSON.stringify({ path, user_handle: userHandle || undefined }),
  });
  return data.scan;
}

/** POST /api/st-migrate/scan-zip：只读扫描上传的 ST 官方备份 ZIP */
export async function scanStBackupZip(file: File): Promise<StScanReport> {
  const fd = new FormData();
  fd.append('file', file);
  const res = await retryOnUnauthorized(() =>
    authorizedFetch(`${BASE}/st-migrate/scan-zip`, { method: 'POST', body: fd }, false),
  );
  if (!res.ok) await parseError(res);
  const data = (await res.json()) as { ok: boolean; scan: StScanReport };
  return data.scan;
}

/** POST /api/st-migrate/import：执行本地 ST 目录 7 类一键迁入 */
export async function importLocalSt(
  path: string,
  options: StMigrateOptions,
  userHandle?: string,
): Promise<StMigrateReport> {
  const data = await request<{ ok: boolean; report: StMigrateReport }>('/st-migrate/import', {
    method: 'POST',
    body: JSON.stringify({ path, user_handle: userHandle || undefined, options }),
  });
  return data.report;
}

/** POST /api/st-migrate/import-zip：执行 ST 官方备份 ZIP 7 类一键迁入 */
export async function importStBackupZip(
  file: File,
  options: StMigrateOptions,
): Promise<StMigrateReport> {
  const fd = new FormData();
  fd.append('file', file);
  fd.append('options', JSON.stringify(options));
  const res = await retryOnUnauthorized(() =>
    authorizedFetch(`${BASE}/st-migrate/import-zip`, { method: 'POST', body: fd }, false),
  );
  if (!res.ok) await parseError(res);
  const data = (await res.json()) as { ok: boolean; report: StMigrateReport };
  return data.report;
}

/** 7 类 ST 原生格式导出端点封装 */
export function exportCharacterStPng(id: string): Promise<DownloadedAsset> {
  return fetchAuthorizedAsset(`/characters/${encodeURIComponent(id)}/export`, `character-${id}.png`);
}

export function exportChatStJsonl(sessionId: string): Promise<DownloadedAsset> {
  return fetchAuthorizedAsset(
    `/export/chat/jsonl?session_id=${encodeURIComponent(sessionId)}`,
    `chat-${sessionId}.jsonl`,
  );
}

export function exportWorldBookStJson(id: string): Promise<DownloadedAsset> {
  return fetchAuthorizedAsset(`/world-books/${encodeURIComponent(id)}/export`, `worldbook-${id}.json`);
}

export function exportPresetStJson(id: string): Promise<DownloadedAsset> {
  return fetchAuthorizedAsset(`/presets/${encodeURIComponent(id)}/export`, `preset-${id}.json`);
}

export function exportRegexScriptsStJson(): Promise<DownloadedAsset> {
  return fetchAuthorizedAsset('/regex-scripts/export', 'kedai-regex-scripts.json');
}

export function exportQuickRepliesStJson(): Promise<DownloadedAsset> {
  return fetchAuthorizedAsset('/quick-replies/export', 'kedai-quick-replies.json');
}

export function exportUserPersonaStJson(): Promise<DownloadedAsset> {
  return fetchAuthorizedAsset('/user-persona/export', 'kedai-personas.json');
}

/** POST /api/user-persona/import：独立导入 ST Persona JSON */
export async function importUserPersonaStJson(
  raw: unknown,
): Promise<{ ok: boolean; imported: number; skipped: number; config: UserPersonaConfig }> {
  return request('/user-persona/import', {
    method: 'POST',
    body: JSON.stringify(raw),
  });
}
