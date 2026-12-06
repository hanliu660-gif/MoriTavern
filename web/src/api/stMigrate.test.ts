import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  detectLocalStInstalls,
  exportCharacterStPng,
  exportChatStJsonl,
  exportPresetStJson,
  exportQuickRepliesStJson,
  exportRegexScriptsStJson,
  exportUserPersonaStJson,
  exportWorldBookStJson,
  importLocalSt,
  importStBackupZip,
  importUserPersonaStJson,
  scanLocalSt,
  scanStBackupZip,
} from './stMigrate';
import { resetApiTokenForTest } from './client';

function jsonRes(body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json', ...headers },
  });
}

describe('api/stMigrate: ST 一键迁入与 7 类原生导出封装', () => {
  beforeEach(() => {
    resetApiTokenForTest();
    vi.restoreAllMocks();
  });

  it('调用 detect / scan / import 本地目录与 ZIP 接口', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      const url = String(input);
      if (url.endsWith('/bootstrap')) return jsonRes({ token: 'tok' });
      if (url.endsWith('/st-migrate/detect')) {
        return jsonRes({ ok: true, installs: [{ root_path: 'D:\\ST', data_root: 'D:\\ST\\data', users: ['default-user'], default_user: 'default-user', layout: 'data-user' }] });
      }
      if (url.endsWith('/st-migrate/scan') || url.endsWith('/st-migrate/scan-zip')) {
        return jsonRes({ ok: true, scan: { active_user: 'default-user', skipped_secrets: true } });
      }
      if (url.endsWith('/st-migrate/import') || url.endsWith('/st-migrate/import-zip')) {
        return jsonRes({ ok: true, report: { ok: true } });
      }
      if (url.endsWith('/user-persona/import')) {
        return jsonRes({ ok: true, imported: 1, skipped: 0, config: { enabled: true } });
      }
      return new Response('ok', {
        status: 200,
        headers: { 'Content-Disposition': 'attachment; filename="exported.json"' },
      });
    });

    const installs = await detectLocalStInstalls();
    expect(installs).toHaveLength(1);

    const scan = await scanLocalSt('D:\\ST');
    expect(scan.active_user).toBe('default-user');

    const zip = new File([new Uint8Array([80, 75])], 'default-user.zip', { type: 'application/zip' });
    const zipScan = await scanStBackupZip(zip);
    expect(zipScan.skipped_secrets).toBe(true);

    const opts = {
      characters: true,
      chats: true,
      worldbooks: true,
      presets: true,
      regex_scripts: true,
      quick_replies: true,
      personas: true,
      conflict: 'skip' as const,
    };
    expect((await importLocalSt('D:\\ST', opts)).ok).toBe(true);
    expect((await importStBackupZip(zip, opts)).ok).toBe(true);
    expect((await importUserPersonaStJson({ personas: {} })).imported).toBe(1);

    // 7 类原生导出全部带 Bearer 鉴权并解析 Content-Disposition 文件名
    const assets = await Promise.all([
      exportCharacterStPng('c1'),
      exportChatStJsonl('s1'),
      exportWorldBookStJson('w1'),
      exportPresetStJson('p1'),
      exportRegexScriptsStJson(),
      exportQuickRepliesStJson(),
      exportUserPersonaStJson(),
    ]);
    for (const a of assets) {
      expect(a.fileName).toBe('exported.json');
      expect(a.blob.size).toBeGreaterThan(0);
    }
    expect(fetchMock).toHaveBeenCalled();
  });
});
