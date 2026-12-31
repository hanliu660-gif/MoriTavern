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
  it('安卓包名中的独立构建号不当成第四段版本号，仍可接收同基线补丁', async () => {
    const filename = 'MoriTavern-0.5.4-5004-arm64-v8a-rescue.apk';
    expect(parseVersionTuple(filename)).toEqual([0, 5, 4, 0]);
    expect(formatVersionLabel(filename)).toBe('0.5.4');
    expect(parseVersionTuple('MoriTavern-0.5.4.2-5006-arm64-v8a.apk')).toEqual([0, 5, 4, 2]);
    expect(parseVersionTuple('MoriTavern-0.5.4-st.3-5006-arm64.apk')).toEqual([0, 5, 4, 3]);
    const check = (version: string, patch: boolean) =>
      checkForAppUpdate(version, { isAndroid: true, fetchImpl: async (url) => Response.json({
        files: String(url).includes('WebPatch')
          ? (patch ? [{ name: 'MoriTavern-0.5.4.1-webpatch.zip' }] : [])
          : [{ name: filename }],
      }) });
    expect(await check('0.5.4', false)).toMatchObject({ status: 'up-to-date' });
    expect(await check('0.5.3', false)).toMatchObject({ status: 'update-available', updateKind: 'full' });
    expect(await check('0.5.4', true)).toMatchObject({ status: 'update-available', updateKind: 'web-patch' });
  });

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
    const mockFetch: typeof fetch = vi.fn(async (input) => {
      if (String(input).includes('WebPatch')) return new Response(null, { status: 404 });
      return new Response(JSON.stringify(manifest), { status: 200 });
    });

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

    const mockFetch: typeof fetch = vi.fn(async (input) => {
      if (String(input).includes('MoriTavern.json')) {
        return new Response(JSON.stringify(combined), { status: 200 });
      }
      return new Response(null, { status: 404 });
    });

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
    const mockFetch: typeof fetch = vi.fn(async (input) => {
      if (String(input).includes('WebPatch')) {
        return new Response(JSON.stringify(patches), { status: 200 });
      }
      return new Response(JSON.stringify(full0471), { status: 200 });
    });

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
    const ghFetch: typeof fetch = vi.fn(async () =>
      new Response(
        JSON.stringify([
          {
            sha: 'abc123456789',
            html_url: 'https://github.com/hanliu660-gif/MoriTavern/commit/abc1234',
            commit: { message: 'feat(st-compat): 实时更新测试\n\n细节', author: { date: '2026-12-08T02:20:00Z' } },
          },
        ]),
        { status: 200 },
      ),
    );

    const live = await fetchLiveChangelog({ fetchImpl: ghFetch });
    expect(live.source).toBe('github');
    expect(live.items[0]).toMatchObject({
      tag: 'abc1234',
      title: 'feat(st-compat): 实时更新测试',
      date: '2026-12-08 02:20',
    });

    const failingFetch: typeof fetch = vi.fn(async () => {
      throw new Error('network');
    });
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

describe('跨平台整包隔离', () => {
  it('Linux 不请求 Windows 渠道，混合清单只选 Linux 整包', async () => {
    vi.stubGlobal('navigator', { userAgent: 'Mozilla/5.0 (X11; Linux x86_64)' });
    const fetchImpl = vi.fn(async (input: RequestInfo | URL) => Response.json({ files:
      String(input).includes('WebPatch') ? [] : [
        { name: 'MoriTavern-v1.0.3-win64.zip' }, { name: 'MoriTavern-v1.0.2-linux.AppImage' },
      ],
    }));
    try {
      const result = await checkForAppUpdate('1.0.1', { fetchImpl });
      expect(fetchImpl.mock.calls.some(([url]) => String(url).includes('Windows'))).toBe(false);
      expect(result).toMatchObject({ status: 'update-available', file: { name: 'MoriTavern-v1.0.2-linux.AppImage' } });
    } finally { vi.unstubAllGlobals(); }
  });
  it('无匹配整包时不跨平台回退，仍检查同一基础版本的界面补丁', async () => {
    const fetchImpl = vi.fn(async (input: RequestInfo | URL) => Response.json({
      files: [{ name: String(input).includes('WebPatch') ? 'MoriTavern-v0.4.7.3-webpatch.zip' : 'MoriTavern-v0.4.9-win64.zip' }],
    }));
    const result = await checkForAppUpdate('0.4.7', { isAndroid: true, fetchImpl });
    expect(result).toMatchObject({ status: 'update-available', updateKind: 'web-patch' });
  });
});
