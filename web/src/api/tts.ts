// 多角色情感 TTS 语音朗读 API 客户端（Phase 3.2）
import { request } from './client';

export type TtsProviderKind = 'openai_compat' | 'gpt_sovits' | 'indextts2' | 'browser_tts';

export interface TtsVoiceBinding {
  id: string;
  character_name: string;
  voice: string;
  ref_audio_path: string;
  prompt_text: string;
  speed: number;
}

export interface TtsConfig {
  enabled: boolean;
  provider: TtsProviderKind;
  base_url: string;
  api_key: string;
  has_api_key: boolean;
  model: string;
  narrator_voice: string;
  default_dialogue_voice: string;
  dialogue_only: boolean;
  auto_play?: boolean;
  speed: number;
  text_lang: string;
  character_voices: TtsVoiceBinding[];
}

export interface TtsSynthesizedSegment {
  index: number;
  text: string;
  speaker: string;
  is_dialogue: boolean;
  voice: string;
  speed: number;
  audio_url: string | null;
  cached: boolean;
}

export interface TtsSynthesizeResponse {
  ok: boolean;
  mode: 'audio' | 'browser';
  segments: TtsSynthesizedSegment[];
}

export async function getTtsConfig(): Promise<TtsConfig> {
  const res = await request<{ ok: boolean; config: TtsConfig }>('/tts/config');
  return res.config;
}

export async function saveTtsConfig(config: TtsConfig): Promise<TtsConfig> {
  const res = await request<{ ok: boolean; config: TtsConfig }>('/tts/config', {
    method: 'PUT',
    body: JSON.stringify(config),
  });
  if (res?.ok !== true || !res.config) throw new Error('服务未确认语音设置已保存，请重试。');
  return res.config;
}

export async function synthesizeTts(payload: {
  text: string;
  character_name?: string;
  voice_override?: string;
  dialogue_only?: boolean;
}): Promise<TtsSynthesizeResponse> {
  return request<TtsSynthesizeResponse>('/tts/synthesize', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export async function clearTtsCache(): Promise<number> {
  const res = await request<{ ok: boolean; removed: number }>('/tts/cache', {
    method: 'DELETE',
  });
  return res.removed;
}
