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

export interface ZipUploadProgress {
  uploaded: number;
  total: number;
  percent: number;
}

const ZIP_UPLOAD_CHUNK_BYTES = 8 * 1024 * 1024;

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

/**
 * 从响应头 `Content-Disposition` 解析文件名：
 * 优先解析 RFC 5987 `filename*=UTF-8''...`（完整保留中文与 Unicode），
 * 其次回退传统 `filename="..."`，均缺省时用 fallback。
 */
export function parseContentDispositionFilename(res: Response, fallback: string): string {
  const disp = res.headers.get('content-disposition') ?? '';
  const extMatch = /filename\*\s*=\s*(?:UTF-8''|utf-8'')([^;\r\n]+)/i.exec(disp);
  if (extMatch?.[1]) {
    const raw = extMatch[1].trim().replace(/^"|"$/g, '');
    try {
      const decoded = decodeURIComponent(raw).trim();
      if (decoded) return decoded;
    } catch {
      if (raw) return raw;
    }
  }
  const match = /filename\s*=\s*"?([^";\r\n]+)"?/i.exec(disp);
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
    fileName: parseContentDispositionFilename(res, fallbackName),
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

/** POST /api/st-migrate/import-zip：执行 ST 官方备份 ZIP 7 类一键迁入（兼容小包直传） */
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

/** DELETE /api/st-migrate/upload/{id}：清理暂存的大体积备份 ZIP 临时文件 */
export async function cleanupUploadedStZip(uploadId: string): Promise<void> {
  if (!uploadId) return;
  try {
    await retryOnUnauthorized(() =>
      authorizedFetch(
        `${BASE}/st-migrate/upload/${encodeURIComponent(uploadId)}`,
        { method: 'DELETE' },
        false,
      ),
    );
  } catch {
    /* 清理失败不阻塞主流程，服务端另有 2 小时自动过期回收 */
  }
}

/** 分片流式上传大体积 ZIP（默认 8MB/片直写磁盘，避免 2GB+ SillyDroid 备份 OOM 闪退） */
export async function uploadStBackupZipChunked(
  file: File,
  onProgress?: (progress: ZipUploadProgress) => void,
  signal?: AbortSignal,
): Promise<string> {
  const initData = await request<{ ok: boolean; upload_id: string }>('/st-migrate/upload/init', {
    method: 'POST',
    body: JSON.stringify({ filename: file.name, total_bytes: file.size }),
    signal,
  });
  const uploadId = initData.upload_id;
  const total = file.size;
  onProgress?.({ uploaded: 0, total, percent: total === 0 ? 100 : 0 });

  try {
    for (let offset = 0; offset < total; offset += ZIP_UPLOAD_CHUNK_BYTES) {
      if (signal?.aborted) {
        throw new DOMException('上传已取消', 'AbortError');
      }
      const end = Math.min(offset + ZIP_UPLOAD_CHUNK_BYTES, total);
      const chunk = file.slice(offset, end);
      const res = await retryOnUnauthorized(() =>
        authorizedFetch(
          `${BASE}/st-migrate/upload/${encodeURIComponent(uploadId)}/chunk`,
          {
            method: 'POST',
            headers: { 'Content-Type': 'application/octet-stream' },
            body: chunk,
            signal,
          },
          false,
        ),
      );
      if (!res.ok) await parseError(res);
      onProgress?.({
        uploaded: end,
        total,
        percent: Math.min(100, Math.round((end / total) * 100)),
      });
    }
    return uploadId;
  } catch (err) {
    void cleanupUploadedStZip(uploadId);
    throw err;
  }
}

/** POST /api/st-migrate/scan-uploaded：按需流式扫描已分片落盘的 ZIP 备份 */
export async function scanUploadedStZip(uploadId: string, filename: string): Promise<StScanReport> {
  const data = await request<{ ok: boolean; scan: StScanReport }>('/st-migrate/scan-uploaded', {
    method: 'POST',
    body: JSON.stringify({ upload_id: uploadId, filename }),
  });
  return data.scan;
}

/** POST /api/st-migrate/import-uploaded：复用已落盘的 ZIP 直接流式迁入（无需二次上传） */
export async function importUploadedStZip(
  uploadId: string,
  filename: string,
  options: StMigrateOptions,
): Promise<StMigrateReport> {
  const data = await request<{ ok: boolean; report: StMigrateReport }>('/st-migrate/import-uploaded', {
    method: 'POST',
    body: JSON.stringify({ upload_id: uploadId, filename, options }),
  });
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
