// 多端增量同步 API 客户端（Phase 2.2：局域网直连配对 + 标准 WebDAV）。
import { request } from './client';

export interface SyncConfigView {
  webdav_url: string;
  webdav_username: string;
  has_password: boolean;
  sync_media: boolean;
  device_name: string;
  last_sync_at?: string | null;
  last_sync_summary: string;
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
  webdav_url: string;
  webdav_username: string;
  webdav_password?: string;
  clear_password?: boolean;
  sync_media: boolean;
  device_name: string;
}

export type SyncDirection = 'both' | 'push' | 'pull';

export async function getSyncConfig(): Promise<{ config: SyncConfigView; lan: LanHostStatus }> {
  const res = await request<{ ok: boolean; config: SyncConfigView; lan: LanHostStatus }>('/sync/config');
  return { config: res.config, lan: res.lan };
}

export async function saveSyncConfig(payload: UpdateSyncConfigPayload): Promise<SyncConfigView> {
  const res = await request<{ ok: boolean; config: SyncConfigView }>('/sync/config', {
    method: 'PUT',
    body: JSON.stringify(payload),
  });
  return res.config;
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
