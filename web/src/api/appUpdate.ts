// 应用内手动更新 API 客户端（Windows 便携版热替换重启 / Android 系统覆盖安装）
import { request } from './client';

export type UpdatePlatform =
  | 'windows'
  | 'android'
  | 'macos'
  | 'linux'
  | 'ios'
  | 'harmony_os'
  | 'unsupported';
export type UpdatePhase =
  | 'idle'
  | 'downloading'
  | 'verifying'
  | 'ready'
  | 'need_permission'
  | 'applying'
  | 'restarting'
  | 'error';

export interface AppUpdateStatus {
  platform: UpdatePlatform;
  can_apply_in_app: boolean;
  capability_note: string | null;
  phase: UpdatePhase;
  version: string | null;
  file_name: string | null;
  downloaded_bytes: number;
  total_bytes: number | null;
  percent: number;
  speed_bps: number;
  expected_sha256: string | null;
  verified_sha256: string | null;
  message: string | null;
  error: string | null;
}

export interface StartUpdatePayload {
  url: string;
  expected_sha256: string;
  version?: string;
  file_name?: string;
}

export interface ApplyUpdateResponse {
  ok: boolean;
  action: 'restart' | 'install_started' | 'need_permission' | string;
  message: string;
}

export function getAppUpdateStatus(): Promise<AppUpdateStatus> {
  return request<AppUpdateStatus>('/app-update/status');
}

export function startAppUpdateDownload(payload: StartUpdatePayload): Promise<AppUpdateStatus> {
  return request<AppUpdateStatus>('/app-update/start', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function applyAppUpdate(): Promise<ApplyUpdateResponse> {
  return request<ApplyUpdateResponse>('/app-update/apply', {
    method: 'POST',
  });
}

export interface WebPatchStatus {
  active: boolean;
  base_core: string;
  patch_version: string | null;
  sha256: string | null;
  applied_at: string | null;
  file_count: number;
}

export interface ApplyWebPatchPayload {
  url: string;
  expected_sha256: string;
  patch_version: string;
}

export function resetAppUpdate(): Promise<AppUpdateStatus> {
  return request<AppUpdateStatus>('/app-update/reset', {
    method: 'POST',
  });
}

export function getWebPatchStatus(): Promise<WebPatchStatus> {
  return request<WebPatchStatus>('/app-update/web-patch/status');
}

export function applyWebPatch(payload: ApplyWebPatchPayload): Promise<WebPatchStatus> {
  return request<WebPatchStatus>('/app-update/web-patch/apply', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function rollbackWebPatch(): Promise<WebPatchStatus> {
  return request<WebPatchStatus>('/app-update/web-patch/rollback', {
    method: 'POST',
  });
}
