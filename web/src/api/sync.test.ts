import { beforeEach, describe, expect, it, vi } from 'vitest';
import { request } from './client';
import {
  DEFAULT_SYNC_SCOPE,
  getSyncConfig,
  runLanSync,
  runWebdavSync,
  saveSyncConfig,
  startLanSyncHost,
  stopLanSyncHost,
  testWebdavSync,
} from './sync';

vi.mock('./client', () => ({
  request: vi.fn(),
}));

const mockRequest = vi.mocked(request);

describe('api/sync', () => {
  beforeEach(() => {
    mockRequest.mockReset();
  });

  it('reads and updates sync config', async () => {
    const config = {
      webdav_url: 'https://dav.example.com/kedai',
      webdav_username: 'qianxia',
      has_password: true,
      sync_media: true,
      device_name: 'PC',
      last_sync_at: null,
      last_sync_summary: '',
    };
    const lan = { active: false, lan_url: '', pair_code: '', expires_at: '' };
    const normalizedConfig = { ...config, scope: { ...DEFAULT_SYNC_SCOPE } };
    mockRequest.mockResolvedValueOnce({ ok: true, config, lan });

    await expect(getSyncConfig()).resolves.toEqual({ config: normalizedConfig, lan });
    expect(mockRequest).toHaveBeenCalledWith('/sync/config');

    mockRequest.mockResolvedValueOnce({ ok: true, config });
    const payload = {
      webdav_url: config.webdav_url,
      webdav_username: config.webdav_username,
      webdav_password: 'secret',
      sync_media: true,
      device_name: 'PC',
    };
    await expect(saveSyncConfig(payload)).resolves.toEqual(normalizedConfig);
    expect(mockRequest).toHaveBeenLastCalledWith('/sync/config', {
      method: 'PUT',
      body: JSON.stringify(payload),
    });
  });

  it('calls WebDAV test and sync endpoints', async () => {
    mockRequest.mockResolvedValueOnce({ ok: true, message: 'WebDAV 连接成功' });
    await expect(testWebdavSync()).resolves.toBe('WebDAV 连接成功');
    expect(mockRequest).toHaveBeenCalledWith('/sync/webdav/test', {
      method: 'POST',
      body: '{}',
    });

    const report = {
      direction: 'both',
      characters_merged: 1,
      sessions_merged: 2,
      messages_merged: 3,
      world_books_merged: 1,
      configs_updated: 2,
      media_uploaded: 1,
      media_downloaded: 0,
      backup_created: true,
      summary: '同步完成',
    };
    mockRequest.mockResolvedValueOnce({ ok: true, report });
    await expect(runWebdavSync('both')).resolves.toEqual(report);
    expect(mockRequest).toHaveBeenLastCalledWith('/sync/webdav/run', {
      method: 'POST',
      body: JSON.stringify({ direction: 'both', mode: 'merge' }),
    });
  });

  it('starts, stops, and executes LAN sync endpoints', async () => {
    const activeLan = {
      active: true,
      lan_url: 'http://192.168.1.5:48123',
      pair_code: '123456',
      expires_at: '2026-12-05T12:20:00Z',
    };
    mockRequest.mockResolvedValueOnce({ ok: true, lan: activeLan });
    await expect(startLanSyncHost()).resolves.toEqual(activeLan);
    expect(mockRequest).toHaveBeenCalledWith('/sync/lan/start', {
      method: 'POST',
      body: '{}',
    });

    const stoppedLan = { active: false, lan_url: '', pair_code: '', expires_at: '' };
    mockRequest.mockResolvedValueOnce({ ok: true, lan: stoppedLan });
    await expect(stopLanSyncHost()).resolves.toEqual(stoppedLan);
    expect(mockRequest).toHaveBeenLastCalledWith('/sync/lan/stop', {
      method: 'POST',
      body: '{}',
    });

    const report = {
      direction: 'pull',
      characters_merged: 0,
      sessions_merged: 1,
      messages_merged: 10,
      world_books_merged: 0,
      configs_updated: 1,
      media_uploaded: 0,
      media_downloaded: 2,
      backup_created: true,
      summary: '拉取完成',
    };
    const lanPayload = {
      lan_url: activeLan.lan_url,
      pair_code: activeLan.pair_code,
      direction: 'pull' as const,
      sync_media: true,
    };
    mockRequest.mockResolvedValueOnce({ ok: true, report });
    await expect(runLanSync(lanPayload)).resolves.toEqual(report);
    expect(mockRequest).toHaveBeenLastCalledWith('/sync/lan/sync', {
      method: 'POST',
      body: JSON.stringify(lanPayload),
    });
  });
});
