import { describe, expect, it, vi } from 'vitest';
import { getAuxApiConfig, saveAuxApiConfig } from './auxApi';
import * as client from './client';

vi.mock('./client', () => ({
  request: vi.fn(),
}));

describe('auxApi client', () => {
  it('reads and saves global auxiliary API config', async () => {
    vi.mocked(client.request).mockResolvedValueOnce({
      ok: true,
      config: { connection_id: 'c-fast', model_override: 'gemini-2.5-flash' },
    });
    const got = await getAuxApiConfig();
    expect(got).toEqual({ connection_id: 'c-fast', model_override: 'gemini-2.5-flash' });

    vi.mocked(client.request).mockResolvedValueOnce({
      ok: true,
      config: { connection_id: 'c-fast', model_override: '' },
    });
    const saved = await saveAuxApiConfig({ connection_id: 'c-fast', model_override: '' });
    expect(saved.connection_id).toBe('c-fast');
  });
});
