// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import * as ttsApi from '../api/tts';
import { ensureTtsLoaded, setTtsConfigCache, stopTtsPlayback, useTtsPlayer } from './useTtsPlayer';

vi.mock('../api/tts', () => ({
  getTtsConfig: vi.fn(),
  synthesizeTts: vi.fn(),
}));

describe('useTtsPlayer', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    stopTtsPlayback();
  });

  it('loads enabled flag and reflects updates immediately', async () => {
    vi.mocked(ttsApi.getTtsConfig).mockResolvedValueOnce({
      enabled: false,
      provider: 'openai_compat',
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
    });
    const { ttsEnabled } = useTtsPlayer();
    await ensureTtsLoaded(true);
    expect(ttsEnabled.value).toBe(false);

    setTtsConfigCache({
      enabled: true,
      provider: 'browser_tts',
      base_url: '',
      api_key: '',
      has_api_key: false,
      model: '',
      narrator_voice: 'alloy',
      default_dialogue_voice: 'nova',
      dialogue_only: false,
      speed: 1.0,
      text_lang: 'zh',
      character_voices: [],
    });
    expect(ttsEnabled.value).toBe(true);
  });
});
