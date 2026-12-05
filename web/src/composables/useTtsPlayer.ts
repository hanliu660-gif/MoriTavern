// 全局单例多角色 TTS 朗读播放器（Phase 3.2）
// 仅在启用 TTS 时向消息气泡暴露轻量「朗读 / 停止」能力；支持后端合成音频连播与零配置系统语音。
import { computed, ref } from 'vue';
import { getTtsConfig, synthesizeTts, type TtsConfig, type TtsSynthesizedSegment } from '../api/tts';
import { showToast } from './useFeedback';

const config = ref<TtsConfig | null>(null);
const loaded = ref(false);
const playingMessageId = ref<number | null>(null);
const loadingMessageId = ref<number | null>(null);
const currentSpeaker = ref('');

let activeAudio: HTMLAudioElement | null = null;
let playGeneration = 0;

export async function ensureTtsLoaded(force = false): Promise<TtsConfig | null> {
  if (loaded.value && !force) return config.value;
  try {
    config.value = await getTtsConfig();
    loaded.value = true;
    return config.value;
  } catch {
    return config.value;
  }
}

export function setTtsConfigCache(next: TtsConfig): void {
  config.value = next;
  loaded.value = true;
}

export function stopTtsPlayback(): void {
  playGeneration += 1;
  if (activeAudio) {
    try {
      activeAudio.pause();
      activeAudio.src = '';
    } catch {
      /* 忽略停止时浏览器音频异常 */
    }
    activeAudio = null;
  }
  if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
    try {
      window.speechSynthesis.cancel();
    } catch {
      /* 忽略系统语音取消异常 */
    }
  }
  playingMessageId.value = null;
  loadingMessageId.value = null;
  currentSpeaker.value = '';
}

function playSingleAudioUrl(url: string, gen: number): Promise<void> {
  return new Promise((resolve, reject) => {
    if (gen !== playGeneration) {
      resolve();
      return;
    }
    const audio = new Audio(url);
    activeAudio = audio;
    audio.onended = () => {
      if (activeAudio === audio) activeAudio = null;
      resolve();
    };
    audio.onerror = () => {
      if (activeAudio === audio) activeAudio = null;
      reject(new Error('音频解码或播放失败'));
    };
    const p = audio.play();
    if (p && typeof p.catch === 'function') {
      p.catch((err) => {
        if (activeAudio === audio) activeAudio = null;
        reject(err instanceof Error ? err : new Error(String(err)));
      });
    }
  });
}

function speakBrowserSegment(seg: TtsSynthesizedSegment, gen: number): Promise<void> {
  return new Promise((resolve, reject) => {
    if (gen !== playGeneration) {
      resolve();
      return;
    }
    if (typeof window === 'undefined' || !('speechSynthesis' in window) || typeof SpeechSynthesisUtterance === 'undefined') {
      reject(new Error('当前设备不支持浏览器原生语音合成，请改用 OpenAI 兼容或本地 TTS 接口'));
      return;
    }
    const utter = new SpeechSynthesisUtterance(seg.text);
    utter.rate = Math.min(2, Math.max(0.5, seg.speed || 1));
    utter.lang = 'zh-CN';
    const voices = window.speechSynthesis.getVoices?.() ?? [];
    if (seg.voice) {
      const matched = voices.find((v) => v.name.toLowerCase().includes(seg.voice.toLowerCase()));
      if (matched) utter.voice = matched;
    }
    utter.onend = () => resolve();
    utter.onerror = (ev) => reject(new Error(`系统朗读失败：${ev.error || 'unknown'}`));
    window.speechSynthesis.speak(utter);
  });
}

export async function toggleSpeakMessage(
  messageId: number,
  text: string,
  characterName?: string,
): Promise<void> {
  if (playingMessageId.value === messageId || loadingMessageId.value === messageId) {
    stopTtsPlayback();
    return;
  }
  stopTtsPlayback();
  const gen = ++playGeneration;
  loadingMessageId.value = messageId;
  try {
    const res = await synthesizeTts({
      text,
      character_name: characterName,
    });
    if (gen !== playGeneration) return;
    loadingMessageId.value = null;
    playingMessageId.value = messageId;

    for (const seg of res.segments) {
      if (gen !== playGeneration) break;
      currentSpeaker.value = seg.speaker;
      if (res.mode === 'browser') {
        await speakBrowserSegment(seg, gen);
      } else if (seg.audio_url) {
        await playSingleAudioUrl(seg.audio_url, gen);
      }
    }
  } catch (e: unknown) {
    if (gen === playGeneration) {
      showToast(`语音朗读失败：${e instanceof Error ? e.message : String(e)}`, 'error');
    }
  } finally {
    if (gen === playGeneration) {
      playingMessageId.value = null;
      loadingMessageId.value = null;
      currentSpeaker.value = '';
    }
  }
}

export function useTtsPlayer() {
  const ttsEnabled = computed(() => Boolean(config.value?.enabled));
  const ttsAutoPlay = computed(() => Boolean(config.value?.enabled && config.value?.auto_play));
  return {
    ttsConfig: config,
    ttsEnabled,
    ttsAutoPlay,
    playingMessageId,
    loadingMessageId,
    currentSpeaker,
    ensureTtsLoaded,
    setTtsConfigCache,
    toggleSpeakMessage,
    stopTtsPlayback,
  };
}
