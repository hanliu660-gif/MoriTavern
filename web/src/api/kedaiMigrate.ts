// 原生 Kedai 整库探测、只读扫描与完整迁入 API 封装（L1）。
import {
  ApiError,
  apiErrorMessage,
  authorizedFetch,
  BASE,
  request,
  retryOnUnauthorized,
} from './client';

export interface DetectedKedaiInstall {
  label: string;
  path: string;
  characters: number;
  sessions: number;
  messages: number;
  global_total_tokens: number;
  db_size_bytes: number;
}

export interface KedaiScanReport {
  source_label: string;
  source_kind: 'local_dir' | 'zip' | 'db_file' | string;
  characters: number;
  sessions: number;
  messages: number;
  world_books: number;
  memory_entries: number;
  skills: number;
  tasks: number;
  quick_replies: number;
  user_scripts: number;
  global_prompt_tokens: number;
  global_completion_tokens: number;
  global_total_tokens: number;
  session_usage_rows: number;
  session_usage_total_tokens: number;
  task_usage_rows: number;
  task_usage_total_tokens: number;
  llm_requests_count: number;
  has_settings_json: boolean;
  config_files: string[];
  asset_file_count: number;
  asset_total_bytes: number;
  db_size_bytes: number;
}

export interface KedaiImportOptions {
  mode: 'merge' | 'replace';
  include_usage: boolean;
  include_configs: boolean;
  include_settings: boolean;
  include_files: boolean;
}

export interface KedaiImportReport {
  mode: string;
  backup_path: string | null;
  tables_imported: number;
  rows_imported: number;
  global_prompt_tokens_after: number;
  global_completion_tokens_after: number;
  global_total_tokens_after: number;
  configs_copied: string[];
  files_copied: number;
  restart_recommended: boolean;
  warnings: string[];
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

export async function detectLocalKedaiInstalls(): Promise<DetectedKedaiInstall[]> {
  const res = await request<{ ok: boolean; installs: DetectedKedaiInstall[] }>(
    '/kedai-migrate/detect',
  );
  return res.installs ?? [];
}

export async function scanLocalKedai(path: string): Promise<KedaiScanReport> {
  const res = await request<{ ok: boolean; scan: KedaiScanReport }>('/kedai-migrate/scan', {
    method: 'POST',
    body: JSON.stringify({ path }),
  });
  return res.scan;
}

export async function scanUploadedKedaiFile(file: File): Promise<KedaiScanReport> {
  const form = new FormData();
  form.append('file', file, file.name);
  const res = await retryOnUnauthorized(() =>
    authorizedFetch(`${BASE}/kedai-migrate/scan-file`, { method: 'POST', body: form }),
  );
  if (!res.ok) await parseError(res);
  const data = (await res.json()) as { ok: boolean; scan: KedaiScanReport };
  return data.scan;
}

export async function importLocalKedai(
  path: string,
  options: KedaiImportOptions,
): Promise<KedaiImportReport> {
  const res = await request<{ ok: boolean; report: KedaiImportReport }>('/kedai-migrate/import', {
    method: 'POST',
    body: JSON.stringify({ path, options }),
  });
  return res.report;
}

export async function importUploadedKedaiFile(
  file: File,
  options: KedaiImportOptions,
): Promise<KedaiImportReport> {
  const form = new FormData();
  form.append('file', file, file.name);
  form.append('options', JSON.stringify(options));
  const res = await retryOnUnauthorized(() =>
    authorizedFetch(`${BASE}/kedai-migrate/import-file`, { method: 'POST', body: form }),
  );
  if (!res.ok) await parseError(res);
  const data = (await res.json()) as { ok: boolean; report: KedaiImportReport };
  return data.report;
}
