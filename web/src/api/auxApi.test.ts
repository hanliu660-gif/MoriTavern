import { describe, expect, it, vi } from 'vitest';
import {
  getAuxApiConfig,
  getConnectionFallbacks,
  saveAuxApiConfig,
  saveConnectionFallbacks,
} from './auxApi';
import * as client from './client';

vi.mock('./client', () => ({
  request: vi.fn(),
}));

describe('auxApi & connection fallbacks client', () => {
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

  it('reads and saves per-connection fallback base URLs', async () => {
    vi.mocked(client.request).mockResolvedValueOnce({
      ok: true,
      fallbacks: { c1: ['https://gcli2.ggchan.dev/v1'] },
    });
    const got = await getConnectionFallbacks();
    expect(got.c1).toEqual(['https://gcli2.ggchan.dev/v1']);

    vi.mocked(client.request).mockResolvedValueOnce({
      ok: true,
      fallbacks: { c1: ['https://gcli2.ggchan.dev/v1', 'https://goldenglow.webn.cc/v1'] },
    });
    const saved = await saveConnectionFallbacks({
      c1: ['https://gcli2.ggchan.dev/v1', 'https://goldenglow.webn.cc/v1'],
    });
    expect(saved.c1).toHaveLength(2);
  });
});

describe('副模型与备用地址回执', () => {
  const config = { connection_id: 'demo', model_override: 'test' };
  it('拒绝失败或不完整的副模型回执', async () => {
    vi.mocked(client.request).mockResolvedValueOnce({ ok: false, config });
    await expect(saveAuxApiConfig(config)).rejects.toThrow();
    vi.mocked(client.request).mockResolvedValueOnce({ ok: true, config: {} });
    await expect(getAuxApiConfig()).rejects.toThrow();
    vi.mocked(client.request).mockResolvedValueOnce({ ok: true, config });
    await expect(saveAuxApiConfig(config)).resolves.toEqual(config);
  });
  it('缺失、错误或不完整的备用地址不得当成清空成功', async () => {
    vi.mocked(client.request).mockResolvedValueOnce({ ok: true });
    await expect(saveConnectionFallbacks({})).rejects.toThrow();
    vi.mocked(client.request).mockResolvedValueOnce({ ok: false, fallbacks: {} });
    await expect(getConnectionFallbacks()).rejects.toThrow();
    vi.mocked(client.request).mockResolvedValueOnce({ ok: true, fallbacks: { demo: [7] } });
    await expect(getConnectionFallbacks()).rejects.toThrow();
    vi.mocked(client.request).mockResolvedValueOnce({ ok: true, fallbacks: {} });
    await expect(saveConnectionFallbacks({})).resolves.toEqual({});
  });
});
