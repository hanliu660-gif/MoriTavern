import { beforeEach, describe, expect, it, vi } from 'vitest';
import { request } from './client';
import { clearTtsCache, getTtsConfig, saveTtsConfig, synthesizeTts } from './tts';

vi.mock('./client', () => ({
  request: vi.fn(),
}));

const mockRequest = vi.mocked(request);

describe('api/tts', () => {
  beforeEach(() => {
    mockRequest.mockReset();
  });

  it('loads, saves, synthesizes, and clears TTS cache', async () => {
    const config = {
      enabled: true,
      provider: 'browser_tts' as const,
      base_url: 'https://api.openai.com/v1',
      api_key: '',
      has_api_key: false,
      model: 'tts-1',
      narrator_voice: 'alloy',
      default_dialogue_voice: 'nova',
      dialogue_only: false,
      speed: 1.0,
      text_lang: 'zh',
      character_voices: [],
    };
    mockRequest.mockResolvedValueOnce({ ok: true, config });
    await expect(getTtsConfig()).resolves.toEqual(config);

    mockRequest.mockResolvedValueOnce({ ok: true, config });
    await expect(saveTtsConfig(config)).resolves.toEqual(config);
    mockRequest.mockResolvedValueOnce({ ok: false, config });
    await expect(saveTtsConfig(config)).rejects.toThrow('未确认');
    mockRequest.mockResolvedValueOnce({ ok: true });
    await expect(saveTtsConfig(config)).rejects.toThrow('未确认');

    mockRequest.mockResolvedValueOnce({
      ok: true,
      mode: 'browser',
      segments: [{ index: 0, text: '你好', speaker: '矢车菊', is_dialogue: true, voice: 'nova', speed: 1, audio_url: null, cached: false }],
    });
    const res = await synthesizeTts({ text: '“你好”', character_name: '矢车菊' });
    expect(res.mode).toBe('browser');
    expect(res.segments).toHaveLength(1);

    mockRequest.mockResolvedValueOnce({ ok: true, removed: 3 });
    await expect(clearTtsCache()).resolves.toBe(3);
  });
});
