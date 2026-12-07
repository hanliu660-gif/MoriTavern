// 多端增量同步 API 客户端（自建零知识 E2EE 云账号 + 局域网直连配对 + 标准/加密 WebDAV）。
import { request } from './client';

export interface SyncScope {
  characters_worldbooks: boolean;
  chats_and_usage: boolean;
  memory: boolean;
  configs: boolean;
  avatars: boolean;
  gallery_images: boolean;
}

export const DEFAULT_SYNC_SCOPE: SyncScope = {
  characters_worldbooks: true,
  chats_and_usage: true,
  memory: true,
  configs: true,
  avatars: true,
  gallery_images: false,
};

export interface SyncConfigView {
  webdav_url: string;
  webdav_username: string;
  has_password: boolean;
  webdav_e2ee_enabled: boolean;
  has_webdav_e2ee_passphrase: boolean;
  sync_media: boolean;
  device_name: string;
  cloud_url: string;
  cloud_username: string;
  cloud_logged_in: boolean;
  cloud_last_rev: number;
  auto_sync_enabled: boolean;
  scope: SyncScope;
  last_sync_at?: string | null;
  last_sync_summary: string;
}

export interface CloudServerInfo {
  service: string;
  version: string;
  e2ee: boolean;
  register_mode: 'open' | 'invite_only' | 'closed' | string;
  default_quota_bytes: number;
  max_snapshot_bytes: number;
  max_media_bytes: number;
  max_total_bytes: number;
}

export interface CloudVaultMeta {
  user_id?: string;
  username: string;
  rev: number;
  snapshot_bytes: number;
  media_bytes: number;
  media_count: number;
  used_bytes: number;
  quota_bytes: number;
  max_snapshot_bytes?: number;
  max_media_bytes?: number;
  active_media_ids?: string[];
  updated_at?: string;
}

export interface CloudAuthResponse {
  config: SyncConfigView;
  recovery_key?: string | null;
  quota: {
    quota_bytes: number;
    used_bytes: number;
    snapshot_bytes: number;
    media_bytes: number;
    rev: number;
  };
}

export interface CloudMediaClearResult {
  deleted_count: number;
  freed_bytes: number;
  used_bytes: number;
}

export interface LanHostStatus {
  active: boolean;
  lan_url: string;
  lan_urls?: string[];
  pair_code: string;
  expires_at: string;
}

export interface DiscoveredLanPeer {
  host_id: string;
  device_name: string;
  ip: string;
  port: number;
  url: string;
  same_machine: boolean;
}

export type SyncMode = 'merge' | 'mirror';

export interface SyncReport {
  direction: string;
  mode?: SyncMode | string;
  characters_merged: number;
  sessions_merged: number;
  messages_merged: number;
  world_books_merged: number;
  memory_merged?: number;
  usage_synced?: boolean;
  configs_updated: number;
  media_uploaded: number;
  media_downloaded: number;
  characters_deleted?: number;
  sessions_deleted?: number;
  world_books_deleted?: number;
  media_deleted?: number;
  backup_created: boolean;
  backup_path?: string | null;
  summary: string;
}

export interface UpdateSyncConfigPayload {
  webdav_url?: string;
  webdav_username?: string;
  webdav_password?: string;
  clear_password?: boolean;
  webdav_e2ee_enabled?: boolean;
  webdav_e2ee_passphrase?: string;
  clear_webdav_e2ee_passphrase?: boolean;
  sync_media?: boolean;
  device_name?: string;
  cloud_url?: string;
  auto_sync_enabled?: boolean;
  scope?: SyncScope;
}

export type SyncDirection = 'both' | 'push' | 'pull';

export async function getSyncConfig(): Promise<{ config: SyncConfigView; lan: LanHostStatus }> {
  const res = await request<{ ok: boolean; config: SyncConfigView; lan: LanHostStatus }>('/sync/config');
  return {
    config: {
      ...res.config,
      scope: { ...DEFAULT_SYNC_SCOPE, ...(res.config.scope ?? {}) },
    },
    lan: res.lan,
  };
}

export async function saveSyncConfig(payload: UpdateSyncConfigPayload): Promise<SyncConfigView> {
  const res = await request<{ ok: boolean; config: SyncConfigView }>('/sync/config', {
    method: 'PUT',
    body: JSON.stringify(payload),
  });
  const cfg = {
    ...res.config,
    scope: { ...DEFAULT_SYNC_SCOPE, ...(res.config.scope ?? {}) },
  };
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent('mori:sync-config-updated', { detail: cfg }));
  }
  return cfg;
}

export async function getCloudInfo(cloudUrl: string): Promise<CloudServerInfo> {
  const qs = new URLSearchParams({ cloud_url: cloudUrl.trim() });
  const res = await request<{ ok: boolean; info: CloudServerInfo }>(`/sync/cloud/info?${qs.toString()}`);
  return res.info;
}

export async function registerCloudAccount(payload: {
  cloud_url: string;
  username: string;
  password: string;
  invite_code?: string;
}): Promise<CloudAuthResponse> {
  const res = await request<{ ok: boolean } & CloudAuthResponse>('/sync/cloud/register', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent('mori:sync-config-updated', { detail: res.config }));
  }
  return { config: res.config, recovery_key: res.recovery_key, quota: res.quota };
}

export async function loginCloudAccount(payload: {
  cloud_url: string;
  username: string;
  password: string;
}): Promise<CloudAuthResponse> {
  const res = await request<{ ok: boolean } & CloudAuthResponse>('/sync/cloud/login', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent('mori:sync-config-updated', { detail: res.config }));
  }
  return { config: res.config, recovery_key: res.recovery_key, quota: res.quota };
}

export async function recoverCloudAccount(payload: {
  cloud_url: string;
  username: string;
  recovery_key: string;
  new_password: string;
}): Promise<CloudAuthResponse> {
  const res = await request<{ ok: boolean } & CloudAuthResponse>('/sync/cloud/recover', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent('mori:sync-config-updated', { detail: res.config }));
  }
  return { config: res.config, quota: res.quota };
}

export async function logoutCloudAccount(): Promise<SyncConfigView> {
  const res = await request<{ ok: boolean; config: SyncConfigView }>('/sync/cloud/logout', {
    method: 'POST',
    body: JSON.stringify({}),
  });
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent('mori:sync-config-updated', { detail: res.config }));
  }
  return res.config;
}

export async function getCloudMeta(): Promise<CloudVaultMeta> {
  const res = await request<{ ok: boolean; meta: CloudVaultMeta }>('/sync/cloud/meta');
  return res.meta;
}

export async function runCloudSync(
  direction: SyncDirection,
  mode: SyncMode = 'merge',
): Promise<{ report: SyncReport; meta: CloudVaultMeta }> {
  const res = await request<{ ok: boolean; report: SyncReport; meta: CloudVaultMeta }>('/sync/cloud/run', {
    method: 'POST',
    body: JSON.stringify({ direction, mode }),
  });
  return { report: res.report, meta: res.meta };
}

export async function clearCloudMedia(): Promise<CloudMediaClearResult> {
  const res = await request<{ ok: boolean; result: CloudMediaClearResult }>('/sync/cloud/media', {
    method: 'DELETE',
  });
  return res.result;
}

export async function testWebdavSync(): Promise<string> {
  const res = await request<{ ok: boolean; message: string }>('/sync/webdav/test', {
    method: 'POST',
    body: JSON.stringify({}),
  });
  return res.message;
}

export async function runWebdavSync(
  direction: SyncDirection,
  mode: SyncMode = 'merge',
): Promise<SyncReport> {
  const res = await request<{ ok: boolean; report: SyncReport }>('/sync/webdav/run', {
    method: 'POST',
    body: JSON.stringify({ direction, mode }),
  });
  return res.report;
}

export async function startLanSyncHost(): Promise<LanHostStatus> {
  const res = await request<{ ok: boolean; lan: LanHostStatus }>('/sync/lan/start', {
    method: 'POST',
    body: JSON.stringify({}),
  });
  return res.lan;
}

export async function stopLanSyncHost(): Promise<LanHostStatus> {
  const res = await request<{ ok: boolean; lan: LanHostStatus }>('/sync/lan/stop', {
    method: 'POST',
    body: JSON.stringify({}),
  });
  return res.lan;
}

export async function discoverLanSyncPeers(): Promise<DiscoveredLanPeer[]> {
  const res = await request<{ ok: boolean; peers: DiscoveredLanPeer[] }>('/sync/lan/discover');
  return res.peers ?? [];
}

export async function runLanSync(payload: {
  lan_url: string;
  pair_code: string;
  direction: SyncDirection;
  mode?: SyncMode;
  sync_media: boolean;
}): Promise<SyncReport> {
  const res = await request<{ ok: boolean; report: SyncReport }>('/sync/lan/sync', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  return res.report;
}
