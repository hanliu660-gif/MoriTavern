import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  cleanupUploadedStZip,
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
  importUploadedStZip,
  importUserPersonaStJson,
  scanLocalSt,
  scanStBackupZip,
  scanUploadedStZip,
  uploadStBackupZipChunked,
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

  it('分片流式上传大体积 ZIP 并复用 upload_id 执行扫描与迁入', async () => {
    let chunkCalls = 0;
    let deletedId = '';
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/bootstrap')) return jsonRes({ token: 'tok' });
      if (url.endsWith('/st-migrate/upload/init')) {
        return jsonRes({ ok: true, upload_id: '0123456789abcdef0123456789abcdef' });
      }
      if (url.endsWith('/st-migrate/upload/0123456789abcdef0123456789abcdef/chunk')) {
        chunkCalls += 1;
        return jsonRes({ ok: true, written_bytes: chunkCalls * 1024 });
      }
      if (url.endsWith('/st-migrate/scan-uploaded')) {
        return jsonRes({ ok: true, scan: { active_user: 'default-user', skipped_secrets: true } });
      }
      if (url.endsWith('/st-migrate/import-uploaded')) {
        return jsonRes({ ok: true, report: { ok: true } });
      }
      if (url.includes('/st-migrate/upload/') && init?.method === 'DELETE') {
        deletedId = url.split('/').pop() ?? '';
        return jsonRes({ ok: true });
      }
      return jsonRes({ ok: true });
    });

    const bigBytes = new Uint8Array(9 * 1024 * 1024); // 9MB -> 应拆为 2 片（8MB + 1MB）
    const file = new File([bigBytes], 'sillydroid-2gb-backup.zip', { type: 'application/zip' });
    const percents: number[] = [];
    const uploadId = await uploadStBackupZipChunked(file, (p) => percents.push(p.percent));
    expect(uploadId).toBe('0123456789abcdef0123456789abcdef');
    expect(chunkCalls).toBe(2);
    expect(percents[percents.length - 1]).toBe(100);

    const scanRes = await scanUploadedStZip(uploadId, file.name);
    expect(scanRes.skipped_secrets).toBe(true);

    const impRes = await importUploadedStZip(uploadId, file.name, {
      characters: true,
      chats: true,
      worldbooks: true,
      presets: true,
      regex_scripts: true,
      quick_replies: true,
      personas: true,
      conflict: 'skip',
    });
    expect(impRes.ok).toBe(true);

    await cleanupUploadedStZip(uploadId);
    expect(deletedId).toBe(uploadId);
  });
});
