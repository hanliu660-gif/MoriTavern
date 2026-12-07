import { afterEach, describe, expect, it, vi } from 'vitest';
import * as client from './client';
import {
  applyAppUpdate,
  applyWebPatch,
  getAppUpdateStatus,
  getWebPatchStatus,
  resetAppUpdate,
  rollbackWebPatch,
  startAppUpdateDownload,
} from './appUpdate';

describe('api/appUpdate', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('calls app-update lifecycle endpoints with expected methods and payloads', async () => {
    const req = vi.spyOn(client, 'request').mockResolvedValue({ ok: true });

    await getAppUpdateStatus();
    expect(req).toHaveBeenLastCalledWith('/app-update/status');

    const startPayload = { url: 'https://ota.huyasi.top/test.zip', expected_sha256: 'abc' };
    await startAppUpdateDownload(startPayload);
    expect(req).toHaveBeenLastCalledWith('/app-update/start', {
      method: 'POST',
      body: JSON.stringify(startPayload),
    });

    await applyAppUpdate();
    expect(req).toHaveBeenLastCalledWith('/app-update/apply', { method: 'POST' });

    await resetAppUpdate();
    expect(req).toHaveBeenLastCalledWith('/app-update/reset', { method: 'POST' });
  });

  it('calls web-patch status, apply, and rollback endpoints', async () => {
    const req = vi.spyOn(client, 'request').mockResolvedValue({ active: false });

    await getWebPatchStatus();
    expect(req).toHaveBeenLastCalledWith('/app-update/web-patch/status');

    const patchPayload = {
      url: 'https://ota.huyasi.top/patch.zip',
      expected_sha256: 'deadbeef',
      patch_version: '0.4.11.21',
    };
    await applyWebPatch(patchPayload);
    expect(req).toHaveBeenLastCalledWith('/app-update/web-patch/apply', {
      method: 'POST',
      body: JSON.stringify(patchPayload),
    });

    await rollbackWebPatch();
    expect(req).toHaveBeenLastCalledWith('/app-update/web-patch/rollback', { method: 'POST' });
  });
});
