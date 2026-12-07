import { describe, expect, it, vi } from 'vitest';
import {
  checkForAppUpdate,
  compareVersionTuples,
  fetchLiveChangelog,
  formatFileSize,
  formatVersionLabel,
  parseVersionTuple,
  pickPlatformFile,
} from './updateChecker';

describe('updateChecker', () => {
  it('parses and compares MoriTavern version tuples across +st.N and -st.N', () => {
    const v1 = parseVersionTuple('0.4.5+st.1');
    const v1File = parseVersionTuple('MoriTavern-v0.4.5-st.1-win64-portable.zip');
    const v2File = parseVersionTuple('MoriTavern-v0.4.5-st.2-android-arm64.apk');
    const vNext = parseVersionTuple('MoriTavern-v0.4.6-win64-portable.zip');

    expect(v1).toEqual([0, 4, 5, 1]);
    expect(v1File).toEqual([0, 4, 5, 1]);
    expect(v2File).toEqual([0, 4, 5, 2]);
    expect(vNext).toEqual([0, 4, 6, 0]);
    if (!v1 || !v1File || !v2File || !vNext) throw new Error('expected tuples');
    expect(compareVersionTuples(v1, v1File)).toBe(0);
    expect(compareVersionTuples(v2File, v1)).toBe(1);
    expect(compareVersionTuples(vNext, v2File)).toBe(1);
    expect(formatVersionLabel('MoriTavern-v0.4.5-st.1-win64-portable.zip')).toBe('0.4.5+st.1');
    expect(formatFileSize(53_717_504)).toBe('51.23 MB');
  });

  it('detects up-to-date and update-available from platform channel JSON', async () => {
    const manifest = {
      name: 'MoriTavern-Windows',
      count: 1,
      latest: {
        name: 'MoriTavern-v0.4.5-st.2-win64-portable.zip',
        size: 52_000_000,
        sha256: 'abcd1234',
        updated_at: '2026-12-06 20:50',
        url: 'https://ota.huyasi.top/dl/Apps/MoriTavern-Windows/MoriTavern-v0.4.5-st.2-win64-portable.zip',
      },
      files: [
        {
          name: 'MoriTavern-v0.4.5-st.2-win64-portable.zip',
          size: 52_000_000,
          sha256: 'abcd1234',
          updated_at: '2026-12-06 20:50',
          url: 'https://ota.huyasi.top/dl/Apps/MoriTavern-Windows/MoriTavern-v0.4.5-st.2-win64-portable.zip',
        },
      ],
    };
    const mockFetch = vi.fn().mockImplementation(async (url: string) => {
      if (String(url).includes('WebPatch')) return { ok: false, status: 404 };
      return { ok: true, status: 200, json: async () => manifest };
    }) as unknown as typeof fetch;

    const newer = await checkForAppUpdate('0.4.5+st.1', { isAndroid: false, fetchImpl: mockFetch });
    expect(newer.status).toBe('update-available');
    if (newer.status === 'update-available') {
      expect(newer.remoteVersion).toBe('0.4.5+st.2');
      expect(newer.file.sha256).toBe('abcd1234');
    }

    const same = await checkForAppUpdate('0.4.5+st.2', { isAndroid: false, fetchImpl: mockFetch });
    expect(same.status).toBe('up-to-date');
  });

  it('falls back to MoriTavern.json and filters files by current platform', async () => {
    const combined = {
      name: 'MoriTavern',
      count: 2,
      latest: null,
      files: [
        {
          name: 'MoriTavern-v0.4.6-win64-portable.zip',
          size: 50_000_000,
          sha256: 'winsha',
          updated_at: '2026-12-06 20:51',
          url: 'https://ota.huyasi.top/dl/Apps/MoriTavern/MoriTavern-v0.4.6-win64-portable.zip',
        },
        {
          name: 'MoriTavern-v0.4.5-st.1-android-arm64.apk',
          size: 46_000_000,
          sha256: 'apksha',
          updated_at: '2026-12-06 20:50',
          url: 'https://ota.huyasi.top/dl/Apps/MoriTavern/MoriTavern-v0.4.5-st.1-android-arm64.apk',
        },
      ],
    };
    expect(pickPlatformFile(combined, true)?.sha256).toBe('apksha');
    expect(pickPlatformFile(combined, false)?.sha256).toBe('winsha');

    const mockFetch = vi.fn().mockImplementation(async (url: string) => {
      if (String(url).includes('MoriTavern.json')) {
        return { ok: true, status: 200, json: async () => combined };
      }
      return { ok: false, status: 404 };
    }) as unknown as typeof fetch;

    const res = await checkForAppUpdate('0.4.5+st.1', { isAndroid: true, fetchImpl: mockFetch });
    expect(res.status).toBe('up-to-date');
    if (res.status === 'up-to-date') {
      expect(res.file.sha256).toBe('apksha');
    }
  });

  it('routes 4-segment hotfix versions (0.4.7.1 -> 0.4.7.2) to web-patch when base matches, and prefers full upgrade when base advances', async () => {
    expect(parseVersionTuple('0.4.7.1')).toEqual([0, 4, 7, 1]);
    expect(parseVersionTuple('0.4.7+1')).toEqual([0, 4, 7, 1]);
    expect(formatVersionLabel('0.4.7+1')).toBe('0.4.7.1');
    expect(formatVersionLabel('MoriTavern-v0.4.7.2-webpatch.zip')).toBe('0.4.7.2');

    const full0471 = {
      name: 'MoriTavern-Android',
      count: 1,
      latest: {
        name: 'MoriTavern-v0.4.7.1-android-arm64.apk',
        size: 49_000_000,
        sha256: 'fullsha',
        updated_at: '2026-12-07 08:00',
        url: 'https://ota.huyasi.top/dl/Apps/MoriTavern-Android/MoriTavern-v0.4.7.1-android-arm64.apk',
      },
      files: [],
    };
    const patches = {
      name: 'MoriTavern-WebPatch',
      count: 2,
      latest: null,
      files: [
        {
          name: 'MoriTavern-v0.4.8.1-webpatch.zip',
          size: 1_400_000,
          sha256: 'otherbasesha',
          updated_at: '2026-12-08 01:00',
          url: 'https://ota.huyasi.top/dl/Apps/MoriTavern-WebPatch/MoriTavern-v0.4.8.1-webpatch.zip',
        },
        {
          name: 'MoriTavern-v0.4.7.2-webpatch.zip',
          size: 1_400_000,
          sha256: 'patch0472sha',
          updated_at: '2026-12-07 09:00',
          url: 'https://ota.huyasi.top/dl/Apps/MoriTavern-WebPatch/MoriTavern-v0.4.7.2-webpatch.zip',
        },
      ],
    };
    const mockFetch = vi.fn().mockImplementation(async (url: string) => {
      if (String(url).includes('WebPatch')) {
        return { ok: true, status: 200, json: async () => patches };
      }
      return { ok: true, status: 200, json: async () => full0471 };
    }) as unknown as typeof fetch;

    // 1. On 0.4.7+1 (same base as full 0.4.7.1): selects compatible 0.4.7.2 web-patch, ignores 0.4.8.1
    const rPatch = await checkForAppUpdate('0.4.7+1', { isAndroid: true, fetchImpl: mockFetch });
    expect(rPatch.status).toBe('update-available');
    if (rPatch.status === 'update-available') {
      expect(rPatch.updateKind).toBe('web-patch');
      expect(rPatch.remoteVersion).toBe('0.4.7.2');
      expect(rPatch.file.sha256).toBe('patch0472sha');
    }

    // 2. Once 0.4.7.2 web-patch is already active: reports up-to-date
    const rDone = await checkForAppUpdate('0.4.7+1', {
      isAndroid: true,
      fetchImpl: mockFetch,
      activeWebPatchVersion: '0.4.7.2',
    });
    expect(rDone.status).toBe('up-to-date');

    // 3. On older 0.4.7 full base when full 0.4.7.1 exists: requires full upgrade first
    const rFull = await checkForAppUpdate('0.4.7', { isAndroid: true, fetchImpl: mockFetch });
    expect(rFull.status).toBe('update-available');
    if (rFull.status === 'update-available') {
      expect(rFull.updateKind).toBe('full');
      expect(rFull.remoteVersion).toBe('0.4.7.1');
    }
  });

  it('fetches live GitHub commits and falls back cleanly to OTA timeline when GitHub is unreachable', async () => {
    const ghFetch = vi.fn().mockResolvedValue({
      ok: true,
      status: 200,
      json: async () => [
        {
          sha: 'abc123456789',
          html_url: 'https://github.com/hanliu660-gif/MoriTavern/commit/abc1234',
          commit: { message: 'feat(st-compat): 实时更新测试\n\n细节', author: { date: '2026-12-08T02:20:00Z' } },
        },
      ],
    }) as unknown as typeof fetch;

    const live = await fetchLiveChangelog({ fetchImpl: ghFetch });
    expect(live.source).toBe('github');
    expect(live.items[0]).toMatchObject({
      tag: 'abc1234',
      title: 'feat(st-compat): 实时更新测试',
      date: '2026-12-08 02:20',
    });

    const failingFetch = vi.fn().mockRejectedValue(new Error('network')) as unknown as typeof fetch;
    const fallback = await fetchLiveChangelog({
      fetchImpl: failingFetch,
      fallbackOta: [
        { id: 'p1', tag: '热补丁 0.4.11.17', title: 'MoriTavern-v0.4.11.17-webpatch.zip', date: '2026-12-08 02:35', kind: 'patch' },
      ],
    });
    expect(fallback.source).toBe('ota');
    expect(fallback.items[0].tag).toBe('热补丁 0.4.11.17');
  });
});
