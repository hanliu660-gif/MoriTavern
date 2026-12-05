<script setup lang="ts">
// 多角色情感 TTS 语音朗读设置区（Phase 3.2）
import { onMounted, ref } from 'vue';
import {
  clearTtsCache,
  getTtsConfig,
  saveTtsConfig,
  type TtsConfig,
  type TtsProviderKind,
} from '../../api/tts';
import { setTtsConfigCache, stopTtsPlayback, toggleSpeakMessage } from '../../composables/useTtsPlayer';
import { showToast } from '../../composables/useFeedback';

const props = defineProps<{ show: boolean }>();

const loading = ref(false);
const saving = ref(false);
const clearing = ref(false);
const testing = ref(false);
const draft = ref<TtsConfig | null>(null);
const sampleText = ref('窗外落着细雨，她轻声笑道：“千夏，今天也一起慢慢聊吧。”');

async function load(): Promise<void> {
  loading.value = true;
  try {
    const cfg = await getTtsConfig();
    draft.value = JSON.parse(JSON.stringify(cfg)) as TtsConfig;
    setTtsConfigCache(cfg);
  } catch (e: unknown) {
    showToast(`加载语音朗读配置失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    loading.value = false;
  }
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
  }
}

function addVoiceBinding(): void {
  if (!draft.value) return;
  draft.value.character_voices.push({
    id: `voice-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    character_name: '',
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

async function save(): Promise<void> {
  if (!draft.value) return;
  saving.value = true;
  try {
    const saved = await saveTtsConfig(draft.value);
    draft.value = JSON.parse(JSON.stringify(saved)) as TtsConfig;
    setTtsConfigCache(saved);
    showToast('语音朗读设置已保存', 'success');
  } catch (e: unknown) {
    showToast(`保存失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    saving.value = false;
  }
}

async function testSpeak(): Promise<void> {
  if (!draft.value) return;
  testing.value = true;
  try {
    await save();
    await toggleSpeakMessage(-999, sampleText.value, draft.value.character_voices[0]?.character_name);
  } finally {
    testing.value = false;
  }
}

async function onClearCache(): Promise<void> {
  clearing.value = true;
  try {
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
  void load();
});
</script>

<template>
  <section v-show="props.show" class="sv-card kd-tts-wrap">
    <div class="kd-tts-head">
      <div>
        <h3 class="sv-section-title">多角色语音朗读（TTS）</h3>
        <p class="sv-help">
          启用后会在角色回复底栏显示极简「朗读」按钮，自动拆离旁白与引号对白并按角色分配专属音色，音频自动本地缓存秒播。
        </p>
      </div>
      <button
        type="button"
        class="sv-btn primary sv-btn-sm"
        :disabled="saving || !draft"
        @click="save"
      >{{ saving ? '保存中…' : '保存设置' }}</button>
    </div>

    <div v-if="loading && !draft" class="sv-help">正在加载配置…</div>

    <template v-else-if="draft">
      <div class="kd-tts-toggles">
        <label class="kd-tts-check">
          <input v-model="draft.enabled" type="checkbox" />
          <span>启用语音朗读（关闭时聊天界面零按钮干扰）</span>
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
            <option value="browser_tts">本机系统语音（零配置离线免 Key）</option>
          </select>
        </label>

        <label class="kd-tts-field">
          <span>默认语速（{{ draft.speed.toFixed(2) }}×）</span>
          <input v-model.number="draft.speed" type="range" min="0.5" max="2.0" step="0.05" />
        </label>

        <template v-if="draft.provider !== 'browser_tts'">
          <label class="kd-tts-field kd-tts-span-2">
            <span>接口地址 Base URL</span>
            <input v-model="draft.base_url" type="text" placeholder="https://api.openai.com/v1 或 http://127.0.0.1:9880" />
          </label>
          <label class="kd-tts-field">
            <span>API Key（本机加密存储，本地服务可留空）</span>
            <input v-model="draft.api_key" type="password" autocomplete="off" placeholder="留空沿用已保存密钥或免鉴权" />
          </label>
          <label v-if="draft.provider === 'openai_compat'" class="kd-tts-field">
            <span>模型名（如 tts-1 / FunAudioLLM/CosyVoice2-0.5B）</span>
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
        </template>

        <label class="kd-tts-field">
          <span>旁白默认音色</span>
          <input v-model="draft.narrator_voice" type="text" placeholder="alloy / 系统声音关键字" />
        </label>
        <label class="kd-tts-field">
          <span>角色对白默认音色</span>
          <input v-model="draft.default_dialogue_voice" type="text" placeholder="nova / 角色声线名" />
        </label>
      </div>

      <!-- 按角色名绑定专属音色 -->
      <div class="kd-tts-bindings">
        <div class="kd-tts-subhead">
          <strong>按角色绑定专属音色</strong>
          <button type="button" class="sv-btn sv-btn-sm" @click="addVoiceBinding">+ 新增角色音色</button>
        </div>
        <div v-if="draft.character_voices.length === 0" class="sv-help">
          尚未绑定特定角色音色；所有对白将自动使用上方「角色对白默认音色」。
        </div>
        <div v-else class="kd-tts-binding-list">
          <div v-for="(item, idx) in draft.character_voices" :key="item.id" class="kd-tts-binding-row">
            <input v-model="item.character_name" type="text" placeholder="角色名（如 矢车菊）" />
            <input v-model="item.voice" type="text" placeholder="音色名 / Voice ID" />
            <input
              v-if="draft.provider === 'gpt_sovits' || draft.provider === 'indextts2'"
              v-model="item.ref_audio_path"
              type="text"
              placeholder="参考音频路径"
            />
            <button type="button" class="kd-tts-del" @click="removeVoiceBinding(idx)">删除</button>
          </div>
        </div>
      </div>

      <!-- 试听与缓存维护 -->
      <div class="kd-tts-test">
        <input v-model="sampleText" type="text" class="kd-tts-sample" aria-label="试听文本" />
        <button type="button" class="sv-btn sv-btn-sm" :disabled="testing" @click="testSpeak">
          {{ testing ? '合成中…' : '试听朗读' }}
        </button>
        <button type="button" class="sv-btn ghost sv-btn-sm" @click="stopTtsPlayback">停止</button>
        <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="clearing" @click="onClearCache">
          {{ clearing ? '清理中…' : '清空音频缓存' }}
        </button>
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
.kd-tts-sample {
  width: 100%;
  padding: var(--space-1-5) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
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
.kd-tts-binding-row input {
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
@media (max-width: 680px) {
  .kd-tts-grid {
    grid-template-columns: 1fr;
  }
}
</style>
