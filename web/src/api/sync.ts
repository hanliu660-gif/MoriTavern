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
  /** 旧后端没有修订号，仅允许普通合并。 */
  revision?: string;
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
  receiving?: boolean;
  receive_revision?: number;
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
  script_authorization_reset_ids?: string[];
  skipped_sessions?: number;
  conflicts?: number;
  remote_copies?: number;
  configs_applied?: boolean;
  forks?: number;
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
  expected_revision?: string;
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

export interface SyncConfirmation {
  revision: string;
  scope: SyncScope;
}

export interface SyncInventoryItem {
  name: string;
  scope: string;
  archive: string;
  note: string;
}

const scopeFields = Object.keys(DEFAULT_SYNC_SCOPE) as Array<keyof SyncScope>;

function incompleteConfig(): Error {
  return Object.assign(new Error('同步设置回执不完整，请重新读取并核对同步范围。'), { requiresSyncReload: true });
}

function checkedSyncConfig(
  reply: { ok: boolean; config: SyncConfigView },
  submitted?: UpdateSyncConfigPayload,
): SyncConfigView {
  const cfg = reply?.config;
  if (reply?.ok !== true || !cfg) throw new Error('服务未确认同步设置，请重新读取。');
  // 仅范围的保存回执可以不含连接字段。读取和写入目标时，缺字段与明确留空的含义不同。
  const full = !submitted || submitted.webdav_url !== undefined || submitted.webdav_username !== undefined
    || submitted.device_name !== undefined || submitted.webdav_e2ee_enabled !== undefined;
  if (full) {
    if (typeof cfg.webdav_url !== 'string' || typeof cfg.webdav_username !== 'string' ||
        typeof cfg.device_name !== 'string' || typeof cfg.sync_media !== 'boolean') throw incompleteConfig();
    if (cfg.cloud_logged_in && (typeof cfg.cloud_url !== 'string' || !cfg.cloud_url.trim())) throw incompleteConfig();
    for (const field of ['auto_sync_enabled', 'cloud_logged_in', 'webdav_e2ee_enabled'] as const) {
      const value = cfg[field];
      if ((cfg.revision != null || value !== undefined) && typeof value !== 'boolean') throw incompleteConfig();
    }
  }
  if (submitted?.expected_revision || cfg.revision != null) {
    if (typeof cfg.revision !== 'string' || !cfg.revision ||
        typeof cfg.sync_media !== 'boolean' ||
        scopeFields.some(key => typeof cfg.scope?.[key] !== 'boolean')) {
      throw incompleteConfig();
    }
  }
  if ((submitted?.scope && scopeFields.some(key => submitted.scope?.[key] !== cfg.scope?.[key])) ||
      (submitted?.sync_media != null && cfg.sync_media !== submitted.sync_media) ||
      (submitted?.auto_sync_enabled != null && cfg.auto_sync_enabled !== submitted.auto_sync_enabled)) {
    throw new Error('同步设置与本次选择不符，请重新读取并核对同步范围。');
  }
  return { ...cfg, scope: { ...DEFAULT_SYNC_SCOPE, ...cfg.scope } };
}

export async function getSyncConfig(): Promise<{ config: SyncConfigView; lan: LanHostStatus; inventory?: SyncInventoryItem[] }> {
  const res = await request<{ ok: boolean; config: SyncConfigView; lan: LanHostStatus; inventory?: SyncInventoryItem[] }>('/sync/config');
  return {
    config: checkedSyncConfig(res),
    lan: res.lan,
    inventory: res.inventory,
  };
}

export async function saveSyncConfig(payload: UpdateSyncConfigPayload): Promise<SyncConfigView> {
  const res = await request<{ ok: boolean; config: SyncConfigView }>('/sync/config', {
    method: 'PUT',
    body: JSON.stringify(payload),
  });
  const cfg = checkedSyncConfig(res, payload);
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
  confirmation?: SyncConfirmation,
): Promise<{ report: SyncReport; meta: CloudVaultMeta }> {
  const res = await request<{ ok: boolean; report: SyncReport; meta: CloudVaultMeta }>('/sync/cloud/run', {
    method: 'POST',
    body: JSON.stringify({ direction, mode, confirmation }),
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
  confirmation?: SyncConfirmation,
): Promise<SyncReport> {
  const res = await request<{ ok: boolean; report: SyncReport }>('/sync/webdav/run', {
    method: 'POST',
    body: JSON.stringify({ direction, mode, confirmation }),
  });
  return res.report;
}

export interface LanReceiveState {
  active: boolean;
  receiving: boolean;
  receive_revision: number;
}

export async function getLanReceiveState(): Promise<LanReceiveState> {
  const state = await request<LanReceiveState>('/sync/config?lan_status_only=true', { cache: 'no-store' });
  if (!state || typeof state.active !== 'boolean' || typeof state.receiving !== 'boolean' ||
      !Number.isSafeInteger(state.receive_revision) || state.receive_revision < 0) {
    throw new Error('局域网接收状态不可用');
  }
  return state;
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
  confirmation?: SyncConfirmation;
  sync_media: boolean;
}): Promise<SyncReport> {
  const res = await request<{ ok: boolean; report: SyncReport }>('/sync/lan/sync', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
  return res.report;
}
