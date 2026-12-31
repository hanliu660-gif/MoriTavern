import { afterEach, describe, expect, it, vi } from 'vitest';
import * as client from './client';
import { getSettings, saveSettings } from './settings';
import { getImageGenConfig, updateImageGenConfig } from './imageGen';
import { imageGenFixture } from './imageGen.test-helpers';

afterEach(() => { vi.restoreAllMocks(); });

describe('设置读写回执', () => {
  const sample = {
    connections: [], model: 'local', default_temperature: 0.8, default_top_p: 0.95,
    default_max_tokens: 1024, max_context_tokens: 65536,
  };
  const image = imageGenFixture();

  it('主设置读取及保存均拒绝空壳、缺字段与异常模型列表', async () => {
    const request = vi.spyOn(client, 'request');
    for (const settings of [{}, { ...sample, connections: [null] }, { ...sample, default_max_tokens: null }]) {
      request.mockResolvedValueOnce(settings).mockResolvedValueOnce({ ok: true, settings });
      await expect(getSettings()).rejects.toThrow();
      await expect(saveSettings({})).rejects.toThrow();
    }
    request.mockResolvedValueOnce(sample).mockResolvedValueOnce({ ok: true, settings: sample });
    expect(await getSettings()).toEqual(sample);
    expect((await saveSettings({})).settings).toEqual(sample);
    request.mockResolvedValueOnce({ ok: false, settings: sample });
    await expect(saveSettings({})).rejects.toThrow();
  });

  it('生图设置读取及保存均拒绝不完整回执，避免损坏现有草稿', async () => {
    const request = vi.spyOn(client, 'authorizedFetch');
    for (const config of [
      {}, { ...image, profiles: [null] }, { ...image, routing: null },
      { ...image, display: { default_aspect: '2:3' } },
      { ...image, director: { enabled: true } },
    ]) {
      request.mockResolvedValueOnce(Response.json({ config }))
        .mockResolvedValueOnce(Response.json({ ok: true, config }));
      await expect(getImageGenConfig()).rejects.toThrow();
      await expect(updateImageGenConfig(image)).rejects.toThrow();
    }
    request.mockResolvedValueOnce(Response.json({ config: image }))
      .mockResolvedValueOnce(Response.json({ ok: true, config: image }));
    expect(await getImageGenConfig()).toEqual(image);
    expect(await updateImageGenConfig(image)).toEqual(image);
  });
});
