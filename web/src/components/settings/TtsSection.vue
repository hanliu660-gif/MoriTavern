<script setup lang="ts">
// 多角色情感 TTS 语音朗读设置区（Phase 3.2 深度打磨版）：
// - 一键套用主流引擎预设（硅基流动 CosyVoice2 / 本地 Kokoro / GPT-SoVITS / IndexTTS2 / 本机系统语音）
// - 本机系统语音自动读取设备真实已安装语音（中文优先）下拉点选
// - 角色音色绑定直接联动角色库下拉点选，支持「回复完成后自动朗读」沉浸听剧模式
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { storeToRefs } from 'pinia';
import {
  clearTtsCache,
  getTtsConfig,
  saveTtsConfig,
  type TtsConfig,
  type TtsProviderKind,
} from '../../api/tts';
import { useAppStore } from '../../store';
import { setTtsConfigCache, stopTtsPlayback, toggleSpeakMessage } from '../../composables/useTtsPlayer';
import { askConfirm, showToast } from '../../composables/useFeedback';

const props = defineProps<{ show: boolean }>();

const store = useAppStore();
const { characters } = storeToRefs(store);

interface TtsPreset {
  id: string;
  label: string;
  provider: TtsProviderKind;
  base_url: string;
  model: string;
  narrator_voice: string;
  default_dialogue_voice: string;
}

const PRESETS: TtsPreset[] = [
  {
    id: 'siliconflow',
    label: '硅基流动 CosyVoice2',
    provider: 'openai_compat',
    base_url: 'https://api.siliconflow.cn/v1',
    model: 'FunAudioLLM/CosyVoice2-0.5B',
    narrator_voice: 'FunAudioLLM/CosyVoice2-0.5B:alex',
    default_dialogue_voice: 'FunAudioLLM/CosyVoice2-0.5B:anna',
  },
  {
    id: 'kokoro',
    label: '本地 Kokoro / OpenAI',
    provider: 'openai_compat',
    base_url: 'http://127.0.0.1:8880/v1',
    model: 'kokoro',
    narrator_voice: 'zm_yunjian',
    default_dialogue_voice: 'zf_xiaoxiao',
  },
  {
    id: 'gptsovits',
    label: 'GPT-SoVITS 本地',
    provider: 'gpt_sovits',
    base_url: 'http://127.0.0.1:9880',
    model: '',
    narrator_voice: 'default',
    default_dialogue_voice: 'default',
  },
  {
    id: 'indextts2',
    label: 'IndexTTS2 本地',
    provider: 'indextts2',
    base_url: 'http://127.0.0.1:8080',
    model: '',
    narrator_voice: 'default',
    default_dialogue_voice: 'default',
  },
  {
    id: 'browser',
    label: '本机系统语音（免 Key）',
    provider: 'browser_tts',
    base_url: '',
    model: '',
    narrator_voice: '',
    default_dialogue_voice: '',
  },
];

const loading = ref(false);
const saving = ref(false);
const clearing = ref(false);
const testing = ref(false);
const draft = ref<TtsConfig | null>(null);
const sampleText = ref('窗外落着细雨，她轻声笑道：“千夏，今天也一起慢慢聊吧。”');
const systemVoices = ref<Array<{ name: string; lang: string }>>([]);

const characterNames = computed<string[]>(() =>
  Array.from(new Set(characters.value.map((c) => c.chara_name.trim()).filter(Boolean))),
);

function refreshSystemVoices(): void {
  if (typeof window === 'undefined' || !('speechSynthesis' in window)) return;
  try {
    const raw = window.speechSynthesis.getVoices?.() ?? [];
    const sorted = [...raw].sort((a, b) => {
      const aZh = a.lang.toLowerCase().startsWith('zh') ? 0 : 1;
      const bZh = b.lang.toLowerCase().startsWith('zh') ? 0 : 1;
      return aZh - bZh || a.name.localeCompare(b.name);
    });
    systemVoices.value = sorted.map((v) => ({ name: v.name, lang: v.lang }));
  } catch {
    systemVoices.value = [];
  }
}

async function load(): Promise<void> {
  if (loading.value) return;
  loading.value = true;
  try {
    const cfg = await getTtsConfig();
    if (typeof cfg.auto_play !== 'boolean') cfg.auto_play = false;
    draft.value = JSON.parse(JSON.stringify(cfg)) as TtsConfig;
    setTtsConfigCache(cfg);
  } catch (e: unknown) {
    showToast(`加载语音朗读配置失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    loading.value = false;
  }
}

function applyPreset(preset: TtsPreset): void {
  if (!draft.value) return;
  draft.value.provider = preset.provider;
  if (preset.base_url) draft.value.base_url = preset.base_url;
  if (preset.model) draft.value.model = preset.model;
  if (preset.narrator_voice) draft.value.narrator_voice = preset.narrator_voice;
  if (preset.default_dialogue_voice) draft.value.default_dialogue_voice = preset.default_dialogue_voice;
  if (preset.provider === 'browser_tts') refreshSystemVoices();
  showToast(`已套用「${preset.label}」预设，确认后点击保存生效`, 'info');
}

function onProviderChange(kind: TtsProviderKind): void {
  if (!draft.value) return;
  if (kind === 'openai_compat' && (!draft.value.base_url || draft.value.base_url.includes('127.0.0.1:9880'))) {
    draft.value.base_url = 'https://api.openai.com/v1';
    draft.value.model = draft.value.model || 'tts-1';
  } else if (kind === 'gpt_sovits') {
    draft.value.base_url = 'http://127.0.0.1:9880';
  } else if (kind === 'indextts2') {
    draft.value.base_url = 'http://127.0.0.1:8080';
  } else if (kind === 'browser_tts') {
    refreshSystemVoices();
  }
}

function addVoiceBinding(prefillName = ''): void {
  if (!draft.value) return;
  draft.value.character_voices.push({
    id: `voice-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    character_name: prefillName,
    voice: draft.value.default_dialogue_voice || 'nova',
    ref_audio_path: '',
    prompt_text: '',
    speed: 1.0,
  });
}

function removeVoiceBinding(idx: number): void {
  if (!draft.value) return;
  draft.value.character_voices.splice(idx, 1);
}

let disposed = false;
async function save(): Promise<boolean> {
  if (!draft.value || saving.value) return false;
  saving.value = true;
  const submitted = JSON.stringify(draft.value);
  try {
    const saved = await saveTtsConfig(JSON.parse(submitted) as TtsConfig);
    setTtsConfigCache(saved);
    if (submitted !== JSON.stringify(draft.value)) {
      showToast('已保存上次提交的设置。仍有新修改，请重新保存或试听。', 'info');
      return false;
    }
    draft.value = JSON.parse(JSON.stringify(saved)) as TtsConfig;
    showToast('语音朗读设置已保存', 'success');
    return true;
  } catch (e: unknown) {
    showToast(`保存失败：${e instanceof Error ? e.message : String(e)}`, 'error');
    return false;
  } finally {
    saving.value = false;
  }
}

async function testSpeak(): Promise<void> {
  if (!draft.value || saving.value || testing.value || !sampleText.value.trim()) return;
  const text = sampleText.value;
  testing.value = true;
  try {
    if (!(await save()) || disposed || !props.show || sampleText.value !== text) return;
    const provider = draft.value.provider;
    if (provider !== 'browser_tts') {
      const saved = JSON.stringify(draft.value);
      const label = { openai_compat: 'OpenAI 兼容', gpt_sovits: 'GPT-SoVITS', indextts2: 'IndexTTS2' }[provider];
      const approved = await askConfirm({
        title: '确认试听语音',
        message: `设置已保存。本次试听使用 ${label} 引擎。未缓存的内容会按段发送给语音服务，服务商可能收费，金额以实际账单为准。\n\n试听文本（${Array.from(text).length} 字）\n${text}`,
        confirmText: '确认试听',
        cancelText: '取消',
      });
      if (!approved || disposed || !props.show || sampleText.value !== text || JSON.stringify(draft.value) !== saved) return;
    }
    await toggleSpeakMessage(-999, text, draft.value.character_voices[0]?.character_name);
  } finally {
    testing.value = false;
  }
}

async function onClearCache(): Promise<void> {
  if (clearing.value) return;
  clearing.value = true;
  try {
    if (!await askConfirm({
      title: '清空音频缓存并停止播放？',
      message: '下次朗读需要重新合成，可能消耗额度。音色设置和聊天记录会保留。',
      confirmText: '清空缓存',
    })) return;
    stopTtsPlayback();
    const removed = await clearTtsCache();
    showToast(`已清理 ${removed} 个本地朗读缓存文件`, 'success');
  } catch (e: unknown) {
    showToast(`清理失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    clearing.value = false;
  }
}

onMounted(() => {
  refreshSystemVoices();
  if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
    window.speechSynthesis.addEventListener?.('voiceschanged', refreshSystemVoices);
  }
  void load();
});

onBeforeUnmount(() => {
  disposed = true;
  if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
    window.speechSynthesis.removeEventListener?.('voiceschanged', refreshSystemVoices);
  }
});
</script>

<template>
  <section v-show="props.show" class="sv-field kd-tts-wrap">
    <div class="kd-tts-head">
      <div class="sv-field-label"><span class="sv-supreme blue" /> 多角色语音朗读（TTS）</div>
      <button
        type="button"
        class="sv-btn primary sv-btn-sm"
        :disabled="saving || testing || !draft"
        @click="save"
      >{{ saving ? '保存中…' : '保存设置' }}</button>
    </div>
    <p class="sv-note kd-tts-intro">
      开启后会在角色回复底栏显示极简「朗读」按钮，自动拆离旁白与引号对白并按角色分配专属音色，音频自动本地缓存秒播。
    </p>

    <div v-if="loading && !draft" class="sv-note" role="status">正在加载配置…</div>
    <div v-else-if="!draft" class="sv-note" role="alert">
      语音朗读配置加载失败，请检查连接。
      <button type="button" class="sv-btn ghost sv-btn-sm" @click="load">重试</button>
    </div>

    <template v-else-if="draft">
      <!-- 一键预设条 -->
      <div class="kd-tts-presets">
        <span class="kd-tts-preset-label">快速预设：</span>
        <button
          v-for="p in PRESETS"
          :key="p.id"
          type="button"
          class="kd-tts-preset-chip"
          @click="applyPreset(p)"
        >{{ p.label }}</button>
      </div>

      <div class="kd-tts-toggles">
        <label class="kd-tts-check">
          <input v-model="draft.enabled" type="checkbox" />
          <span>启用语音朗读（关闭时聊天界面零按钮干扰）</span>
        </label>
        <label class="kd-tts-check">
          <input v-model="draft.auto_play" type="checkbox" :disabled="!draft.enabled" />
          <span>角色回复完成后自动开口朗读（戴耳机沉浸听剧）</span>
        </label>
        <label class="kd-tts-check">
          <input v-model="draft.dialogue_only" type="checkbox" />
          <span>仅朗读引号内的角色对白（跳过旁白动作描写）</span>
        </label>
      </div>

      <div class="kd-tts-grid">
        <label class="kd-tts-field">
          <span>语音引擎</span>
          <select v-model="draft.provider" @change="onProviderChange(draft.provider)">
            <option value="openai_compat">OpenAI 兼容 / CosyVoice2 / Fish Audio / 公益站</option>
            <option value="gpt_sovits">GPT-SoVITS 本地 / 局域网 API</option>
            <option value="indextts2">IndexTTS2 本地 / 局域网 API</option>
            <option value="browser_tts">本机系统语音（由设备提供，部分语音需要联网）</option>
          </select>
        </label>

        <label class="kd-tts-field">
          <span>默认语速（{{ draft.speed.toFixed(2) }}×）</span>
          <input v-model.number="draft.speed" type="range" min="0.5" max="2.0" step="0.05" class="sv-range" />
        </label>

        <details v-if="draft.provider !== 'browser_tts'" class="kd-tts-span-2">
          <summary>连接与模型设置</summary>
          <div class="kd-tts-grid">
            <label class="kd-tts-field kd-tts-span-2">
              <span>接口地址 Base URL</span>
              <input v-model="draft.base_url" type="text" placeholder="https://api.siliconflow.cn/v1 或 http://127.0.0.1:9880" />
            </label>
            <label class="kd-tts-field">
              <span>API Key（本机加密存储，本地服务可留空）</span>
              <input v-model="draft.api_key" type="password" autocomplete="off" placeholder="留空沿用已保存密钥或免鉴权" />
            </label>
            <label v-if="draft.provider === 'openai_compat'" class="kd-tts-field">
              <span>模型名（如 FunAudioLLM/CosyVoice2-0.5B / kokoro）</span>
              <input v-model="draft.model" type="text" placeholder="tts-1" />
            </label>
            <label v-else-if="draft.provider === 'gpt_sovits'" class="kd-tts-field">
              <span>文本语言</span>
              <select v-model="draft.text_lang">
                <option value="zh">中文 (zh)</option>
                <option value="ja">日语 (ja)</option>
                <option value="en">英语 (en)</option>
                <option value="auto">自动 (auto)</option>
              </select>
            </label>
          </div>
        </details>

        <!-- 系统语音模式直接提供本机真实语音下拉，其余模式支持手填/预设 -->
        <label class="kd-tts-field">
          <span>旁白默认音色</span>
          <select v-if="draft.provider === 'browser_tts' && systemVoices.length > 0" v-model="draft.narrator_voice">
            <option value="">跟随系统默认中文声线</option>
            <option v-for="v in systemVoices" :key="`n-${v.name}`" :value="v.name">
              {{ v.name }} ({{ v.lang }})
            </option>
          </select>
          <input v-else v-model="draft.narrator_voice" type="text" placeholder="alloy / 声线名" />
        </label>
        <label class="kd-tts-field">
          <span>角色对白默认音色</span>
          <select v-if="draft.provider === 'browser_tts' && systemVoices.length > 0" v-model="draft.default_dialogue_voice">
            <option value="">跟随系统默认中文声线</option>
            <option v-for="v in systemVoices" :key="`d-${v.name}`" :value="v.name">
              {{ v.name }} ({{ v.lang }})
            </option>
          </select>
          <input v-else v-model="draft.default_dialogue_voice" type="text" placeholder="nova / 角色声线名" />
        </label>
      </div>

      <!-- 按角色名绑定专属音色（支持角色库快捷选名） -->
      <div class="kd-tts-bindings">
        <div class="kd-tts-subhead">
          <strong>按角色绑定专属音色</strong>
          <div class="kd-tts-subhead-ops">
            <select
              v-if="characterNames.length > 0"
              class="kd-tts-char-pick"
              aria-label="从角色库快速添加音色绑定"
              @change="(e) => { const v = (e.target as HTMLSelectElement).value; if (v) addVoiceBinding(v); (e.target as HTMLSelectElement).value = ''; }"
            >
              <option value="">+ 从角色库选角色…</option>
              <option v-for="name in characterNames" :key="name" :value="name">{{ name }}</option>
            </select>
            <button type="button" class="sv-btn ghost sv-btn-sm" @click="addVoiceBinding()">+ 新增角色音色</button>
          </div>
        </div>
        <div v-if="draft.character_voices.length === 0" class="sv-note">
          尚未绑定特定角色音色；所有对白将自动使用上方「角色对白默认音色」。
        </div>
        <div v-else class="kd-tts-binding-list">
          <div v-for="(item, idx) in draft.character_voices" :key="item.id" class="kd-tts-binding-row">
            <input v-model="item.character_name" type="text" list="kd-tts-char-list" placeholder="角色名（如 矢车菊）" />
            <select v-if="draft.provider === 'browser_tts' && systemVoices.length > 0" v-model="item.voice">
              <option value="">跟随默认声线</option>
              <option v-for="v in systemVoices" :key="`b-${v.name}`" :value="v.name">
                {{ v.name }} ({{ v.lang }})
              </option>
            </select>
            <input v-else v-model="item.voice" type="text" placeholder="音色名 / Voice ID" />
            <input
              v-if="draft.provider === 'gpt_sovits' || draft.provider === 'indextts2'"
              v-model="item.ref_audio_path"
              type="text"
              placeholder="参考音频路径"
            />
            <button type="button" class="kd-tts-del" @click="removeVoiceBinding(idx)">删除</button>
          </div>
          <datalist id="kd-tts-char-list">
            <option v-for="name in characterNames" :key="name" :value="name" />
          </datalist>
        </div>
      </div>

      <!-- 试听与缓存维护 -->
      <p class="sv-note">试听会先保存当前设置。保存失败时不会合成语音。使用外部语音服务可能收费，确认后才会发送试听文本。</p>
      <div class="kd-tts-test">
        <input v-model="sampleText" type="text" class="kd-tts-sample" aria-label="试听文本" />
        <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="testing || saving || !sampleText.trim()" @click="testSpeak">
          {{ testing ? '准备试听…' : '试听朗读' }}
        </button>
        <button type="button" class="sv-btn ghost sv-btn-sm" @click="stopTtsPlayback">停止</button>
        <details>
          <summary>缓存维护</summary>
          <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="clearing" @click="onClearCache">
            {{ clearing ? '清理中…' : '清空音频缓存' }}
          </button>
        </details>
      </div>
    </template>
  </section>
</template>

<style scoped>
.kd-tts-wrap {
  display: flex;
  flex-direction: column;
  gap: var(--space-3-5);
}
.kd-tts-head,
.kd-tts-subhead {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-tts-head .sv-field-label {
  margin-bottom: 0;
}
.kd-tts-intro {
  margin: 0;
}
.kd-tts-subhead-ops {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
}
.kd-tts-presets {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
}
.kd-tts-preset-label {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.kd-tts-preset-chip {
  min-height: 44px;
  padding: var(--space-1) var(--space-2-5);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  cursor: pointer;
  transition: background var(--dur-fast) var(--ease-standard), border-color var(--dur-fast) var(--ease-standard);
}
.kd-tts-preset-chip:hover {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-tts-toggles {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
}
.kd-tts-check {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink);
  cursor: pointer;
}
.kd-tts-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-3);
}
.kd-tts-span-2 {
  grid-column: 1 / -1;
}
.kd-tts-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
}
.kd-tts-field input[type='text'],
.kd-tts-field input[type='password'],
.kd-tts-field select,
.kd-tts-binding-row input,
.kd-tts-binding-row select,
.kd-tts-char-pick,
.kd-tts-sample {
  width: 100%;
  padding: var(--space-1-5) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
}
.kd-tts-char-pick {
  width: auto;
}
.kd-tts-bindings {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.kd-tts-binding-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.kd-tts-binding-row {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  align-items: center;
}
.kd-tts-binding-row input,
.kd-tts-binding-row select {
  flex: 1 1 140px;
}
.kd-tts-del {
  padding: var(--space-1-5) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: transparent;
  color: var(--sv-red);
  font-size: var(--text-xs);
  cursor: pointer;
}
.kd-tts-test {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
  padding-top: var(--space-2);
  border-top: var(--bw-thin) solid var(--sv-line);
}
.kd-tts-sample {
  flex: 1 1 220px;
}
@media (max-width: 767px) {
  .kd-tts-grid {
    grid-template-columns: 1fr;
  }
}
</style>
