import { describe, expect, it, vi } from 'vitest';
import {
  checkForAppUpdate,
  compareVersionTuples,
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
    const mockFetch = vi.fn().mockResolvedValue({
      ok: true,
      status: 200,
      json: async () => manifest,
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

    const mockFetch = vi
      .fn()
      .mockResolvedValueOnce({ ok: false, status: 404 })
      .mockResolvedValueOnce({ ok: true, status: 200, json: async () => combined }) as unknown as typeof fetch;

    const res = await checkForAppUpdate('0.4.5+st.1', { isAndroid: true, fetchImpl: mockFetch });
    expect(res.status).toBe('up-to-date');
    if (res.status === 'up-to-date') {
      expect(res.file.sha256).toBe('apksha');
    }
  });
});
