import { afterEach, describe, expect, it, vi } from 'vitest';
import * as client from './client';
import {
  detectLocalKedaiInstalls,
  importLocalKedai,
  importUploadedKedaiFile,
  scanLocalKedai,
  scanUploadedKedaiFile,
  type KedaiImportOptions,
} from './kedaiMigrate';

const sampleOptions: KedaiImportOptions = {
  mode: 'merge',
  include_usage: true,
  include_configs: true,
  include_settings: false,
  include_files: true,
};

describe('api/kedaiMigrate', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('detects, scans, and imports local Kedai directories via JSON endpoints', async () => {
    const req = vi.spyOn(client, 'request');
    req.mockResolvedValueOnce({ ok: true, installs: [{ label: 'Kedai', path: '/data' }] });
    const installs = await detectLocalKedaiInstalls();
    expect(installs).toHaveLength(1);
    expect(req).toHaveBeenLastCalledWith('/kedai-migrate/detect');

    req.mockResolvedValueOnce({ ok: true, scan: { source_label: 'local', characters: 3 } });
    const scan = await scanLocalKedai('/data');
    expect(scan.characters).toBe(3);
    expect(req).toHaveBeenLastCalledWith('/kedai-migrate/scan', {
      method: 'POST',
      body: JSON.stringify({ path: '/data' }),
    });

    req.mockResolvedValueOnce({ ok: true, report: { mode: 'merge', rows_imported: 12 } });
    const report = await importLocalKedai('/data', sampleOptions);
    expect(report.rows_imported).toBe(12);
    expect(req).toHaveBeenLastCalledWith('/kedai-migrate/import', {
      method: 'POST',
      body: JSON.stringify({ path: '/data', options: sampleOptions }),
    });
  });

  it('uploads files via multipart FormData for scan-file and import-file', async () => {
    const authFetch = vi
      .spyOn(client, 'authorizedFetch')
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ ok: true, scan: { source_kind: 'db_file', messages: 42 } }), { status: 200 }),
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ ok: true, report: { mode: 'merge', tables_imported: 5 } }), { status: 200 }),
      );

    const file = new File(['sqlite-bytes'], 'kedai.db', { type: 'application/octet-stream' });
    const scan = await scanUploadedKedaiFile(file);
    expect(scan.messages).toBe(42);
    expect(authFetch).toHaveBeenNthCalledWith(
      1,
      expect.stringContaining('/kedai-migrate/scan-file'),
      expect.objectContaining({ method: 'POST', body: expect.any(FormData) }),
    );

    const report = await importUploadedKedaiFile(file, sampleOptions);
    expect(report.tables_imported).toBe(5);
    expect(authFetch).toHaveBeenNthCalledWith(
      2,
      expect.stringContaining('/kedai-migrate/import-file'),
      expect.objectContaining({ method: 'POST', body: expect.any(FormData) }),
    );
  });
});
