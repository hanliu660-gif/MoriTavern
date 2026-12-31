import { beforeEach, describe, expect, it, vi } from 'vitest';
import { request } from './client';
import {
  DEFAULT_SYNC_SCOPE,
  getSyncConfig,
  runCloudSync,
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

  it('拒绝错误、缺项或范围不符的保存回执，不能替换成默认全选', async () => {
    const scope = { ...DEFAULT_SYNC_SCOPE, chats_and_usage: false };
    const request = { expected_revision: 'r1', scope, sync_media: true };
    const config = { revision: 'r2', scope, sync_media: true };
    for (const result of [
      { ok: false, config },
      { ok: true, config: { ...config, revision: undefined } },
      { ok: true, config: { ...config, scope: { chats_and_usage: false } } },
      { ok: true, config: { ...config, scope: DEFAULT_SYNC_SCOPE } },
      { ok: true, config: { ...config, sync_media: false } },
    ]) {
      mockRequest.mockResolvedValueOnce(result);
      await expect(saveSyncConfig(request)).rejects.toThrow('同步设置');
    }
    mockRequest.mockResolvedValueOnce({ ok: true, config });
    await expect(saveSyncConfig(request)).resolves.toMatchObject(config);
  });

  it('三个镜像通道按推拉方向提交完整的已确认范围及修订号', async () => {
    const confirmation = { revision: 'r2', scope: { ...DEFAULT_SYNC_SCOPE, chats_and_usage: false } };
    mockRequest.mockResolvedValue({ ok: true, report: {} });
    for (const direction of ['push', 'pull'] as const) {
      const body = { direction, mode: 'mirror' as const, confirmation };
      await runWebdavSync(direction, 'mirror', confirmation);
      await runCloudSync(direction, 'mirror', confirmation);
      await runLanSync({ ...body, lan_url: 'http://127.0.0.1', pair_code: '', sync_media: true });
      for (const [, options] of mockRequest.mock.calls.slice(-3)) {
        expect(JSON.parse(String(options?.body))).toMatchObject(body);
      }
    }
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

  it('读取或保存完整 WebDAV 目标时拒收缺失、非字符串及错误类型的地址与状态', async () => {
    const target = { webdav_url: '', webdav_username: '', device_name: 'unit', sync_media: false };
    const payload = { ...target };
    for (const fault of [
      { webdav_url: undefined }, { webdav_username: undefined }, { webdav_url: null },
      { webdav_username: 4 }, { auto_sync_enabled: 'false' }, { cloud_logged_in: 'false' },
      { cloud_logged_in: true, cloud_username: 'unit' }, { cloud_logged_in: true, cloud_url: '   ' },
      { webdav_e2ee_enabled: 'false' }, { device_name: undefined }, { sync_media: undefined },
    ]) {
      const result = { ok: true, config: { ...target, ...fault }, lan: { active: false } };
      mockRequest.mockResolvedValueOnce(result).mockResolvedValueOnce(result);
      await expect(getSyncConfig()).rejects.toThrow('同步设置回执不完整');
      await expect(saveSyncConfig(payload)).rejects.toThrow('同步设置回执不完整');
    }
    mockRequest.mockResolvedValueOnce({ ok: true, config: target, lan: { active: false } });
    await expect(getSyncConfig()).resolves.toMatchObject({ config: target });
  });

  it('完整设置带版本时必须含每项开关，旧版合法空地址和仅范围回执沿用原契约', async () => {
    const config = {
      revision: 'r2', scope: { ...DEFAULT_SYNC_SCOPE }, sync_media: false, device_name: '',
      cloud_logged_in: false, auto_sync_enabled: false, webdav_e2ee_enabled: false,
      webdav_url: '', webdav_username: '',
    };
    for (const field of ['webdav_e2ee_enabled', 'cloud_logged_in', 'auto_sync_enabled']) {
      mockRequest.mockResolvedValueOnce({ ok: true, config: { ...config, [field]: undefined }, lan: { active: false } });
      await expect(getSyncConfig()).rejects.toThrow('同步设置回执不完整');
    }
    mockRequest.mockResolvedValueOnce({ ok: true, config, lan: { active: false } });
    await expect(getSyncConfig()).resolves.toMatchObject({ config });
  });
});
