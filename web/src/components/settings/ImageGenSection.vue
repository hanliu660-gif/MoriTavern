<script setup lang="ts">
// 综合设置 · 03 酒馆与创作 · 生图工作台（4 分页精简工作室）：
//   1. 引擎与测试：多 Profile 管理 + 5 大引擎动态参数 + SFW/NSFW 分流 + 右侧一键试画预览
//   2. 提词与标签：副 API 导演（复用连接池）+ 社区 3 大内联标签开关 + 历史剥离
//   3. 画风与角色库：画师串/画风卡片 + @角色名 外貌 DNA 档案（含一键从角色卡提炼）
//   4. 高级与极客：ImageGenGeekTab（展示/落盘 + NAI V4.5/V5 Vibe & 参考图 + ComfyUI 智能绑定）
import { computed, defineAsyncComponent, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../../store';
import { useImageGenStore } from '../../stores/imageGen';
import {
  extractCharacterDna,
  generateImageDirect,
  probeImageGenProfile,
  type ImageGenConfig,
  type ImageGenProfile,
  type ImageProviderKind,
} from '../../api/imageGen';
import { getSettings, refreshModels, testConnect, type ConnectionProbeParams } from '../../api/settings';
import { showToast } from '../../composables/useFeedback';
const ImageGenGeekTab = defineAsyncComponent(() => import('./ImageGenGeekTab.vue'));

const props = defineProps<{ show: boolean }>();

const appStore = useAppStore();
const imgStore = useImageGenStore();

type WorkbenchTab = 'engine' | 'director' | 'style' | 'geek';
const activeTab = ref<WorkbenchTab>('engine');
const draft = ref<ImageGenConfig | null>(null);
const dirty = ref(false);
const selectedProfileId = ref('');
const activeConnectionId = ref('');
const connectionOptions = ref<Array<{ id: string; name: string; model: string }>>([]);

// 探测与一键试画态
const probing = ref(false);
const probeMsg = ref('');
const probeModels = ref<string[]>([]);
const probeSamplers = ref<string[]>([]);
const manualModelInput = ref(false);
const manualSamplerInput = ref(false);
const testPrompt = ref('moonlit library by the rain-streaked window, warm lamp glow, detailed anime illustration');
const testingDraw = ref(false);
const testPreviewUrl = ref('');
const testPreviewMeta = ref('');
const extractingDna = ref(false);

// 副 API 导演探测与专用模型选择
const directorModels = ref<string[]>([]);
const directorManualModel = ref(false);
const loadingDirectorModels = ref(false);
const testingDirector = ref(false);
const directorFeedback = ref('');

const selectedProfile = computed<ImageGenProfile | null>(() => {
  if (!draft.value) return null;
  return (
    draft.value.profiles.find((p) => p.id === selectedProfileId.value) ??
    draft.value.profiles[0] ??
    null
  );
});

async function refreshConnections(): Promise<void> {
  try {
    const s = await getSettings();
    activeConnectionId.value = s.active_connection_id || '';
    const conns = Array.isArray(s.connections) ? s.connections : [];
    connectionOptions.value = conns.map((c) => ({
      id: c.id,
      name: c.name || c.id,
      model: c.model || '',
    }));
  } catch {
    connectionOptions.value = [];
  }
}

async function loadAll(): Promise<void> {
  const cfg = await imgStore.ensureLoaded(true);
  if (cfg) {
    draft.value = JSON.parse(JSON.stringify(cfg)) as ImageGenConfig;
    selectedProfileId.value = cfg.active_profile_id || cfg.profiles[0]?.id || '';
    dirty.value = false;
  }
  await refreshConnections();
}

watch(
  () => props.show,
  (visible) => {
    if (!visible) return;
    if (!draft.value) {
      void loadAll();
    } else {
      void refreshConnections();
    }
  },
  { immediate: true },
);

watch(selectedProfileId, () => {
  probeModels.value = [];
  probeSamplers.value = [];
  probeMsg.value = '';
  manualModelInput.value = false;
  manualSamplerInput.value = false;
});

watch(
  () => draft.value?.director.connection_id,
  () => {
    directorModels.value = [];
    directorManualModel.value = false;
    directorFeedback.value = '';
  },
);

function buildDirectorProbe(): ConnectionProbeParams {
  const dir = draft.value?.director;
  const probe: ConnectionProbeParams = {};
  const cid = dir?.connection_id.trim() || activeConnectionId.value;
  if (cid) probe.connection_id = cid;
  if (dir?.model_override.trim()) probe.connection = { model: dir.model_override.trim() };
  return probe;
}

async function loadDirectorModels(): Promise<void> {
  if (!draft.value || loadingDirectorModels.value) return;
  loadingDirectorModels.value = true;
  directorFeedback.value = '';
  try {
    const res = await refreshModels(buildDirectorProbe());
    directorModels.value = res.models;
    if (res.models.length > 0) {
      directorManualModel.value = false;
      directorFeedback.value = res.message || `已拉取 ${res.models.length} 个模型，可在上方下拉框为副 API 单独指定`;
    } else {
      directorFeedback.value = res.message || '该连接未返回模型列表，可手动填写模型名';
    }
  } catch (e: unknown) {
    directorFeedback.value = `拉取模型失败：${e instanceof Error ? e.message : String(e)}`;
    showToast(directorFeedback.value, 'error');
  } finally {
    loadingDirectorModels.value = false;
  }
}

async function testDirectorConn(): Promise<void> {
  if (!draft.value || testingDirector.value) return;
  testingDirector.value = true;
  directorFeedback.value = '';
  try {
    const res = await testConnect(buildDirectorProbe());
    if (res.models?.length) {
      directorModels.value = res.models;
      directorManualModel.value = false;
    }
    directorFeedback.value = res.ok
      ? `副 API 连通正常${res.message ? `：${res.message}` : ''}`
      : `副 API 不可用：${res.message || '连接失败'}`;
    showToast(directorFeedback.value, res.ok ? 'success' : 'error');
  } catch (e: unknown) {
    directorFeedback.value = `副 API 测试失败：${e instanceof Error ? e.message : String(e)}`;
    showToast(directorFeedback.value, 'error');
  } finally {
    testingDirector.value = false;
  }
}

function openConnectionsSettings(): void {
  appStore.openSettingsAt('connections');
}

onMounted(() => {
  if (props.show) void loadAll();
});

function markDirty(): void {
  dirty.value = true;
}

async function saveAll(): Promise<void> {
  if (!draft.value) return;
  try {
    const saved = await imgStore.saveConfig(draft.value);
    draft.value = JSON.parse(JSON.stringify(saved)) as ImageGenConfig;
    dirty.value = false;
    showToast('生图工作台配置已加密保存', 'success');
  } catch (e: unknown) {
    showToast(`保存失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

function addProfile(provider: ImageProviderKind): void {
  if (!draft.value) return;
  const defaults: Record<ImageProviderKind, { name: string; base_url: string; model: string }> = {
    openai_compat: { name: '新 OpenAI / 中转', base_url: 'https://api.openai.com/v1', model: 'gpt-image-1' },
    gemini_native: { name: '新 Gemini 原生', base_url: 'https://generativelanguage.googleapis.com', model: 'gemini-2.5-flash-image-preview' },
    novelai: { name: '新 NovelAI V4.5', base_url: 'https://image.novelai.net', model: 'nai-diffusion-4-5-full' },
    sd_webui: { name: '新 SD WebUI / NPU', base_url: 'http://127.0.0.1:7860', model: '' },
    comfyui: { name: '新 ComfyUI 工作流', base_url: 'http://127.0.0.1:8188', model: '' },
  };
  const d = defaults[provider];
  const id = `prof-${Date.now()}`;
  draft.value.profiles.push({
    id,
    name: d.name,
    provider,
    base_url: d.base_url,
    api_key: '',
    has_api_key: false,
    model: d.model,
    width: 832,
    height: 1216,
    steps: 28,
    cfg_scale: provider === 'sd_webui' ? 7 : 5.5,
    sampler: provider === 'sd_webui' ? 'DPM++ 2M' : 'k_euler_ancestral',
    scheduler: 'karras',
    openai_fallback_chat: true,
    openai_use_edits_with_refs: false,
    timeout_secs: 660,
    gemini_image_size: '1K',
    nai_version: 'v4.5',
    nai_smea: false,
    nai_smea_dyn: false,
    nai_quality_toggle: true,
    nai_uc_preset: 0,
    nai_cfg_rescale: 0,
    sd_enable_hr: false,
    sd_hr_scale: 1.5,
    sd_hr_upscaler: 'Latent',
    sd_denoising_strength: 0.55,
    comfy_workflow_id: draft.value.comfy_workflows[0]?.id || '',
    extra: {},
  });
  selectedProfileId.value = id;
  markDirty();
}

function removeProfile(id: string): void {
  if (!draft.value || draft.value.profiles.length <= 1) return;
  draft.value.profiles = draft.value.profiles.filter((p) => p.id !== id);
  if (draft.value.active_profile_id === id) {
    draft.value.active_profile_id = draft.value.profiles[0].id;
  }
  selectedProfileId.value = draft.value.profiles[0].id;
  markDirty();
}

async function runProbe(): Promise<void> {
  if (!selectedProfile.value) return;
  if (dirty.value) await saveAll();
  probing.value = true;
  probeMsg.value = '';
  try {
    const res = await probeImageGenProfile(selectedProfile.value.id);
    probeMsg.value = res.message || (res.ok ? '连通正常' : '探测失败');
    probeModels.value = res.models ?? [];
    probeSamplers.value = res.samplers ?? [];
    if (probeModels.value.length > 0) {
      manualModelInput.value = false;
      const cur = selectedProfile.value.model.trim();
      if (!cur || !probeModels.value.includes(cur)) {
        selectedProfile.value.model = probeModels.value[0];
        markDirty();
      }
    }
    if (probeSamplers.value.length > 0) {
      manualSamplerInput.value = false;
    }
    showToast(probeMsg.value, res.ok ? 'success' : 'error');
  } catch (e: unknown) {
    probeMsg.value = e instanceof Error ? e.message : String(e);
    showToast(`探测失败：${probeMsg.value}`, 'error');
  } finally {
    probing.value = false;
  }
}

async function runTestDraw(): Promise<void> {
  if (!selectedProfile.value || !testPrompt.value.trim()) return;
  if (dirty.value) await saveAll();
  testingDraw.value = true;
  try {
    const res = await generateImageDirect({
      prompt: testPrompt.value.trim(),
      profile_id: selectedProfile.value.id,
      aspect: draft.value?.display.default_aspect || '2:3',
      confirmed_spend: true,
    });
    testPreviewUrl.value = `/api/images/${encodeURIComponent(res.item.id)}`;
    testPreviewMeta.value = `${res.item.width}×${res.item.height} · ${res.item.provider} · ${(res.item.elapsed_ms / 1000).toFixed(1)}s · seed ${res.item.seed}`;
    showToast('试画成功！', 'success');
  } catch (e: unknown) {
    showToast(`试画失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    testingDraw.value = false;
  }
}

function addStylePreset(): void {
  if (!draft.value) return;
  const id = `style-${Date.now()}`;
  draft.value.style_presets.push({
    id,
    name: '新画风预设',
    description: '',
    prefix: '',
    suffix: '',
    negative: '',
    aspect_override: '',
  });
  draft.value.active_style_id = id;
  markDirty();
}

function addCharacterDna(): void {
  if (!draft.value) return;
  draft.value.character_dna.push({
    id: `dna-${Date.now()}`,
    name: appStore.currentCharacterName || '新角色',
    aliases: [],
    character_id: appStore.currentCharacterId || '',
    permanent_tags: '',
    outfits: [{ name: '日常', tags: '' }],
    active_outfit: '日常',
  });
  markDirty();
}

async function runExtractCurrentCharacterDna(): Promise<void> {
  if (!draft.value || !appStore.currentCharacterId) {
    showToast('请先在侧栏选中一个角色卡', 'info');
    return;
  }
  extractingDna.value = true;
  try {
    const dna = await extractCharacterDna(appStore.currentCharacterId);
    draft.value.character_dna.unshift(dna);
    markDirty();
    showToast(`已从「${dna.name}」自动提炼外貌 DNA 与服装！`, 'success');
  } catch (e: unknown) {
    showToast(`提炼失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    extractingDna.value = false;
  }
}

function openGalleryNow(): void {
  appStore.openPanelFromSettings('imageGalleryOpen', 'dialog', 'imageGen', true);
}

const providerLabels: Record<ImageProviderKind, string> = {
  openai_compat: 'OpenAI / 中转',
  gemini_native: 'Gemini 原生',
  novelai: 'NovelAI',
  sd_webui: 'SD WebUI / NPU',
  comfyui: 'ComfyUI',
};
</script>

<template>
  <div v-show="props.show" class="kd-ig-studio">
    <div v-if="!draft" class="kd-ig-loading">正在加载生图工作台…</div>

    <template v-else>
      <!-- 顶部总控栏 -->
      <header class="kd-ig-hero">
        <div class="kd-ig-hero-left">
          <label class="kd-ig-master-toggle">
            <input v-model="draft.enabled" type="checkbox" @change="markDirty" />
            <span class="kd-ig-master-label">启用全栈生图系统</span>
          </label>
          <span class="kd-ig-hero-sub">支持 5 大后端 · 零 CORS · 密钥本机加密落盘</span>
        </div>
        <div class="kd-ig-hero-actions">
          <button type="button" class="kd-ig-ghost" @click="openGalleryNow">打开艺术画廊</button>
          <button
            type="button"
            class="kd-ig-save"
            :disabled="imgStore.savingConfig"
            @click="saveAll"
          >{{ imgStore.savingConfig ? '保存中…' : (dirty ? '保存更改 ●' : '已保存') }}</button>
        </div>
      </header>

      <!-- 4 枚精简胶囊分页 -->
      <nav class="kd-ig-tabs" role="tablist">
        <button type="button" class="kd-ig-tab" :class="{ active: activeTab === 'engine' }" @click="activeTab = 'engine'">1. 引擎与试画</button>
        <button type="button" class="kd-ig-tab" :class="{ active: activeTab === 'director' }" @click="activeTab = 'director'">2. 提词与标签</button>
        <button type="button" class="kd-ig-tab" :class="{ active: activeTab === 'style' }" @click="activeTab = 'style'">3. 画风与角色库</button>
        <button type="button" class="kd-ig-tab" :class="{ active: activeTab === 'geek' }" @click="activeTab = 'geek'">4. 展示与极客</button>
      </nav>

      <!-- 分页 1：引擎与一键试画 -->
      <div v-if="activeTab === 'engine'" class="kd-ig-engine-layout">
        <div class="kd-ig-col-main">
          <!-- Profile 选择胶囊条 -->
          <section class="kd-ig-card">
            <div class="kd-ig-card-head">
              <h4 class="kd-ig-card-title">生图引擎 Profile</h4>
              <div class="kd-ig-inline">
                <select class="kd-ig-mini-sel" aria-label="新增引擎" @change="(e) => { const v = (e.target as HTMLSelectElement).value as ImageProviderKind; if (v) addProfile(v); (e.target as HTMLSelectElement).value = ''; }">
                  <option value="">+ 新增引擎…</option>
                  <option value="openai_compat">OpenAI / 中转站</option>
                  <option value="gemini_native">Gemini 原生生图</option>
                  <option value="novelai">NovelAI V3–V5</option>
                  <option value="sd_webui">SD WebUI / Forge / NPU</option>
                  <option value="comfyui">ComfyUI 工作流</option>
                </select>
              </div>
            </div>
            <div class="kd-ig-prof-bar">
              <button
                v-for="p in draft.profiles"
                :key="p.id"
                type="button"
                class="kd-ig-prof-chip"
                :class="{
                  selected: p.id === selectedProfile?.id,
                  active: p.id === draft.active_profile_id,
                }"
                @click="selectedProfileId = p.id"
              >
                <span>{{ p.name }}</span>
                <em class="kd-ig-prof-kind">{{ providerLabels[p.provider] }}</em>
              </button>
            </div>
          </section>

          <!-- 当前选中 Profile 动态参数表单 -->
          <section v-if="selectedProfile" class="kd-ig-card">
            <div class="kd-ig-card-head">
              <h4 class="kd-ig-card-title">{{ selectedProfile.name }} 参数</h4>
              <div class="kd-ig-inline">
                <button
                  v-if="draft.active_profile_id !== selectedProfile.id"
                  type="button"
                  class="kd-ig-primary-sm"
                  @click="draft.active_profile_id = selectedProfile.id; markDirty()"
                >设为默认引擎</button>
                <span v-else class="kd-ig-active-badge">当前默认</span>
                <button type="button" class="kd-ig-ghost-sm" :disabled="probing" @click="runProbe">
                  {{ probing ? '探测中…' : '测试连通' }}
                </button>
                <button
                  v-if="draft.profiles.length > 1"
                  type="button"
                  class="kd-ig-del"
                  @click="removeProfile(selectedProfile.id)"
                >删除</button>
              </div>
            </div>

            <div class="kd-ig-grid-2">
              <label class="kd-ig-field">
                <span>配置名称</span>
                <input v-model="selectedProfile.name" type="text" @input="markDirty" />
              </label>
              <label class="kd-ig-field">
                <span>引擎类型</span>
                <select v-model="selectedProfile.provider" @change="markDirty">
                  <option value="openai_compat">OpenAI 兼容 / 中转站</option>
                  <option value="gemini_native">Gemini 原生生图</option>
                  <option value="novelai">NovelAI (V3 / V4 / V4.5 / V5)</option>
                  <option value="sd_webui">SD WebUI / Forge / 手机 NPU</option>
                  <option value="comfyui">ComfyUI (API Workflow)</option>
                </select>
              </label>
              <label class="kd-ig-field kd-span-2">
                <span>接口地址 Base URL</span>
                <input v-model="selectedProfile.base_url" type="text" placeholder="https://..." @input="markDirty" />
              </label>
              <label class="kd-ig-field kd-span-2">
                <span>API Key / Token（本机静态加密）</span>
                <input v-model="selectedProfile.api_key" type="password" autocomplete="off" placeholder="留空则沿用已保存密钥或免鉴权本地服务" @input="markDirty" />
              </label>
              <div class="kd-ig-field">
                <span>模型名</span>
                <div class="kd-ig-combo">
                  <select
                    v-if="probeModels.length > 0 && !manualModelInput"
                    v-model="selectedProfile.model"
                    @change="markDirty"
                  >
                    <option v-for="m in [...new Set([selectedProfile.model, ...probeModels].filter(Boolean))]" :key="m" :value="m">
                      {{ m }}
                    </option>
                  </select>
                  <input
                    v-else
                    v-model="selectedProfile.model"
                    type="text"
                    placeholder="留空用默认，或点「测试连通」拉取模型"
                    @input="markDirty"
                  />
                  <button
                    v-if="probeModels.length > 0"
                    type="button"
                    class="kd-ig-ghost-sm"
                    @click="manualModelInput = !manualModelInput"
                  >{{ manualModelInput ? '选单' : '手填' }}</button>
                </div>
              </div>

              <label class="kd-ig-field">
                <span>单次超时上限（秒，排队型中转建议 660）</span>
                <input v-model.number="selectedProfile.timeout_secs" type="number" min="30" max="900" @input="markDirty" />
              </label>

              <!-- 按引擎动态字段 -->
              <label v-if="selectedProfile.provider === 'gemini_native'" class="kd-ig-field">
                <span>输出清晰度档位</span>
                <select v-model="selectedProfile.gemini_image_size" @change="markDirty">
                  <option value="1K">1K（快速）</option>
                  <option value="2K">2K（高清）</option>
                  <option value="4K">4K（超清）</option>
                </select>
              </label>

              <label v-if="selectedProfile.provider === 'novelai'" class="kd-ig-field">
                <span>NovelAI 代际</span>
                <select v-model="selectedProfile.nai_version" @change="markDirty">
                  <option value="v5">V5（支持 Outfit 参考图）</option>
                  <option value="v4.5">V4.5（主力推荐）</option>
                  <option value="v4">V4</option>
                  <option value="v3">V3</option>
                </select>
              </label>

              <label v-if="selectedProfile.provider === 'comfyui'" class="kd-ig-field">
                <span>绑定工作流模板</span>
                <select v-model="selectedProfile.comfy_workflow_id" @change="markDirty">
                  <option value="">（请在「4. 展示与极客」导入模板）</option>
                  <option v-for="wf in draft.comfy_workflows" :key="wf.id" :value="wf.id">{{ wf.name }}</option>
                </select>
              </label>

              <template v-if="['novelai', 'sd_webui', 'comfyui'].includes(selectedProfile.provider)">
                <label class="kd-ig-field">
                  <span>步数 Steps</span>
                  <input v-model.number="selectedProfile.steps" type="number" min="1" max="150" @input="markDirty" />
                </label>
                <label class="kd-ig-field">
                  <span>引导系数 CFG</span>
                  <input v-model.number="selectedProfile.cfg_scale" type="number" step="0.5" min="0" max="30" @input="markDirty" />
                </label>
                <div class="kd-ig-field">
                  <span>采样器 Sampler</span>
                  <div class="kd-ig-combo">
                    <select
                      v-if="probeSamplers.length > 0 && !manualSamplerInput"
                      v-model="selectedProfile.sampler"
                      @change="markDirty"
                    >
                      <option v-for="s in [...new Set([selectedProfile.sampler, ...probeSamplers].filter(Boolean))]" :key="s" :value="s">
                        {{ s }}
                      </option>
                    </select>
                    <input
                      v-else
                      v-model="selectedProfile.sampler"
                      type="text"
                      @input="markDirty"
                    />
                    <button
                      v-if="probeSamplers.length > 0"
                      type="button"
                      class="kd-ig-ghost-sm"
                      @click="manualSamplerInput = !manualSamplerInput"
                    >{{ manualSamplerInput ? '选单' : '手填' }}</button>
                  </div>
                </div>
                <label class="kd-ig-field">
                  <span>调度器 Scheduler</span>
                  <input v-model="selectedProfile.scheduler" type="text" @input="markDirty" />
                </label>
              </template>
            </div>

            <div class="kd-ig-checks">
              <template v-if="selectedProfile.provider === 'openai_compat'">
                <label>
                  <input v-model="selectedProfile.openai_use_edits_with_refs" type="checkbox" @change="markDirty" />
                  启用参考图锁脸（携带已启用参考图走 /images/edits，自动注入 &lt;image1&gt;）
                </label>
                <label>
                  <input v-model="selectedProfile.openai_fallback_chat" type="checkbox" @change="markDirty" />
                  仅当端点返回 404/405 时自动回退 /chat/completions（超时与 429 限流不重复占队）
                </label>
              </template>
              <template v-if="selectedProfile.provider === 'novelai'">
                <label><input v-model="selectedProfile.nai_quality_toggle" type="checkbox" @change="markDirty" /> 自动附加官方质量标签 (qualityToggle)</label>
                <label><input v-model="selectedProfile.nai_smea" type="checkbox" @change="markDirty" /> 开启 SMEA</label>
              </template>
              <template v-if="selectedProfile.provider === 'sd_webui'">
                <label><input v-model="selectedProfile.sd_enable_hr" type="checkbox" @change="markDirty" /> 开启高清修复 (Hires.fix)</label>
              </template>
            </div>
            <p v-if="probeMsg" class="kd-ig-probe-note">{{ probeMsg }}</p>
          </section>

          <!-- Milestone B：SFW / NSFW 智能分流路由 -->
          <section class="kd-ig-card">
            <div class="kd-ig-card-head">
              <h4 class="kd-ig-card-title">SFW / NSFW 智能分流路由</h4>
              <label class="kd-ig-check-inline">
                <input v-model="draft.routing.enabled" type="checkbox" @change="markDirty" /> 开启自动分流
              </label>
            </div>
            <div v-if="draft.routing.enabled" class="kd-ig-grid-2">
              <label class="kd-ig-field">
                <span>SFW 日常/风景走哪套引擎</span>
                <select v-model="draft.routing.sfw_profile_id" @change="markDirty">
                  <option value="">（沿用默认引擎）</option>
                  <option v-for="p in draft.profiles" :key="p.id" :value="p.id">{{ p.name }}</option>
                </select>
              </label>
              <label class="kd-ig-field">
                <span>NSFW 敏感场景走哪套引擎</span>
                <select v-model="draft.routing.nsfw_profile_id" @change="markDirty">
                  <option value="">（沿用默认引擎）</option>
                  <option v-for="p in draft.profiles" :key="p.id" :value="p.id">{{ p.name }}</option>
                </select>
              </label>
              <label class="kd-ig-field kd-span-2">
                <span>敏感词兜底检测（逗号分隔）</span>
                <input v-model="draft.routing.nsfw_keywords" type="text" @input="markDirty" />
              </label>
            </div>
          </section>
        </div>

        <!-- 右侧常驻：一键试画实时预览 -->
        <aside class="kd-ig-test-panel">
          <h4 class="kd-ig-card-title">一键试画验证</h4>
          <textarea v-model="testPrompt" rows="3" class="kd-ig-textarea" placeholder="输入简短英文提示词立即测试出图…"></textarea>
          <button
            type="button"
            class="kd-ig-primary-full"
            :disabled="testingDraw"
            @click="runTestDraw"
          >{{ testingDraw ? '正在试画…' : '✦ 用当前引擎试画一张' }}</button>
          <div class="kd-ig-preview-box">
            <img v-if="testPreviewUrl" :src="testPreviewUrl" alt="试画预览" class="kd-ig-preview-img" />
            <div v-else class="kd-ig-preview-empty">填好 Key / 地址后点上方按钮，当场验证出图效果</div>
          </div>
          <div v-if="testPreviewMeta" class="kd-ig-preview-meta">{{ testPreviewMeta }}</div>
        </aside>
      </div>

      <!-- 分页 2：双轨提词与社区标签 -->
      <div v-else-if="activeTab === 'director'" class="kd-ig-stack">
        <section class="kd-ig-card">
          <div class="kd-ig-card-head">
            <h4 class="kd-ig-card-title">轨道 B · 独立副 API 析图导演（复用连接池）</h4>
            <div class="kd-ig-inline">
              <button type="button" class="kd-ig-ghost-sm" :disabled="testingDirector" @click="testDirectorConn">
                {{ testingDirector ? '测试中…' : '测试副 API' }}
              </button>
              <button type="button" class="kd-ig-ghost-sm" @click="openConnectionsSettings">去管理/新增连接 →</button>
            </div>
          </div>
          <div class="kd-ig-checks">
            <label><input v-model="draft.director.enabled" type="checkbox" @change="markDirty" /> 启用副 API 自动把剧情翻译为画面提示词（强烈推荐）</label>
            <label><input v-model="draft.director.auto_after_reply" type="checkbox" @change="markDirty" /> 每次主回复结束后自动配图（关闭则仅在点击「配图」或划词时触发）</label>
            <label><input v-model="draft.director.use_tool_call_wrap" type="checkbox" @change="markDirty" /> 开启 ToolCall 语义包装（降低反代/上游审核误拦截率）</label>
          </div>
          <div class="kd-ig-grid-2">
            <label class="kd-ig-field">
              <span>副 API 连接</span>
              <select v-model="draft.director.connection_id" @change="markDirty">
                <option value="">沿用当前默认聊天连接</option>
                <option v-for="c in connectionOptions" :key="c.id" :value="c.id">{{ c.name }}（{{ c.model || '未设默认模型' }}）</option>
              </select>
            </label>
            <div class="kd-ig-field">
              <span>副 API 专用模型（留空沿用连接默认）</span>
              <div class="kd-ig-combo">
                <select
                  v-if="directorModels.length > 0 && !directorManualModel"
                  v-model="draft.director.model_override"
                  @change="markDirty"
                >
                  <option value="">（沿用该连接默认模型）</option>
                  <option v-for="m in [...new Set([draft.director.model_override, ...directorModels].filter(Boolean))]" :key="m" :value="m">
                    {{ m }}
                  </option>
                </select>
                <input
                  v-else
                  v-model="draft.director.model_override"
                  type="text"
                  placeholder="留空用连接默认，或点右侧拉取"
                  @input="markDirty"
                />
                <button
                  v-if="directorModels.length > 0"
                  type="button"
                  class="kd-ig-ghost-sm"
                  @click="directorManualModel = !directorManualModel"
                >{{ directorManualModel ? '选单' : '手填' }}</button>
                <button
                  type="button"
                  class="kd-ig-ghost-sm"
                  :disabled="loadingDirectorModels"
                  @click="loadDirectorModels"
                >{{ loadingDirectorModels ? '拉取中…' : '拉取模型' }}</button>
              </div>
            </div>
            <label class="kd-ig-field">
              <span>提示词方言</span>
              <select v-model="draft.director.target_dialect" @change="markDirty">
                <option value="auto">智能跟随后端（NAI/SD 用 Tag，GPT/Gemini 用自然语言）</option>
                <option value="danbooru">强制 Danbooru Tags</option>
                <option value="natural">强制英文自然语言</option>
              </select>
            </label>
            <label class="kd-ig-field">
              <span>每轮自动配图上限</span>
              <input v-model.number="draft.director.max_images_per_turn" type="number" min="1" max="4" @input="markDirty" />
            </label>
          </div>
          <p v-if="directorFeedback" class="kd-ig-probe-note">{{ directorFeedback }}</p>
          <label class="kd-ig-field">
            <span>自定义导演系统提示词（留空使用内置精调模板）</span>
            <textarea v-model="draft.director.system_prompt_override" rows="3" class="kd-ig-textarea" @input="markDirty"></textarea>
          </label>
        </section>

        <section class="kd-ig-card">
          <h4 class="kd-ig-card-title">轨道 A · 社区主流内联标签原生兼容</h4>
          <div class="kd-ig-checks">
            <label><input v-model="draft.tag_rules.parse_images_tag" type="checkbox" @change="markDirty" /> <code>&lt;images&gt;...&lt;/images&gt;</code>（智绘姬 / 电影大师世界书）</label>
            <label><input v-model="draft.tag_rules.parse_starlight_tag" type="checkbox" @change="markDirty" /> <code>image###正向|负向###</code>（Starlight 星光）</label>
            <label><input v-model="draft.tag_rules.parse_illust_tag" type="checkbox" @change="markDirty" /> <code>[ILLUST: 自然语言描述 | Danbooru Tags]</code>（V.Canvas 双语负载）</label>
            <label><input v-model="draft.tag_rules.auto_generate_inline_tags" type="checkbox" @change="markDirty" /> 检测到主模型内联标签时自动触发出图</label>
            <label><input v-model="draft.tag_rules.strip_from_context" type="checkbox" @change="markDirty" /> 发送历史给主模型前自动剥离原始生图标签（省 Token、防复读）</label>
          </div>
          <label class="kd-ig-field">
            <span>附加自定义正则（选填，捕获组 1 为提示词）</span>
            <input v-model="draft.tag_rules.custom_regex" type="text" placeholder="例如：<pic>([\s\S]*?)</pic>" @input="markDirty" />
          </label>
        </section>
      </div>

      <!-- 分页 3：画风预设 & 角色外貌 DNA 档案库 -->
      <div v-else-if="activeTab === 'style'" class="kd-ig-stack">
        <section class="kd-ig-card">
          <div class="kd-ig-card-head">
            <h4 class="kd-ig-card-title">画师串与画风预设</h4>
            <button type="button" class="kd-ig-ghost-sm" @click="addStylePreset">+ 新建画风</button>
          </div>
          <div class="kd-ig-style-list">
            <div
              v-for="(st, idx) in draft.style_presets"
              :key="st.id"
              class="kd-ig-style-item"
              :class="{ active: draft.active_style_id === st.id }"
            >
              <div class="kd-ig-card-head">
                <label class="kd-ig-check-inline">
                  <input
                    type="radio"
                    name="active-style"
                    :checked="draft.active_style_id === st.id"
                    @change="draft.active_style_id = st.id; markDirty()"
                  />
                  <input v-model="st.name" type="text" class="kd-ig-mini-in" @input="markDirty" />
                </label>
                <button
                  v-if="draft.style_presets.length > 1"
                  type="button"
                  class="kd-ig-del"
                  @click="draft.style_presets.splice(idx, 1); markDirty()"
                >删</button>
              </div>
              <div class="kd-ig-grid-2">
                <label class="kd-ig-field">
                  <span>前置画风 / 画师串</span>
                  <input v-model="st.prefix" type="text" @input="markDirty" />
                </label>
                <label class="kd-ig-field">
                  <span>后置质量词</span>
                  <input v-model="st.suffix" type="text" @input="markDirty" />
                </label>
                <label class="kd-ig-field kd-span-2">
                  <span>通用负向词</span>
                  <input v-model="st.negative" type="text" @input="markDirty" />
                </label>
              </div>
            </div>
          </div>
        </section>

        <section class="kd-ig-card">
          <div class="kd-ig-card-head">
            <h4 class="kd-ig-card-title">角色外貌 DNA 档案（支持 <code>@角色名</code> 与 <code>@角色名#服装</code>）</h4>
            <div class="kd-ig-inline">
              <button
                type="button"
                class="kd-ig-primary-sm"
                :disabled="extractingDna || !appStore.currentCharacterId"
                @click="runExtractCurrentCharacterDna"
              >{{ extractingDna ? '正在提炼…' : '✦ 从当前角色卡一键提炼 DNA' }}</button>
              <button type="button" class="kd-ig-ghost-sm" @click="addCharacterDna">+ 手动新增</button>
            </div>
          </div>

          <div v-if="draft.character_dna.length === 0" class="kd-ig-empty">
            暂无角色外貌锚点。点击右上角「一键提炼 DNA」，副 API 会自动把当前角色卡和世界书里的发色、瞳色、体型与多套服装抽成固定词条。
          </div>
          <div v-for="(d, dIdx) in draft.character_dna" :key="d.id" class="kd-ig-style-item">
            <div class="kd-ig-card-head">
              <div class="kd-ig-inline">
                <span class="kd-ig-at">@</span>
                <input v-model="d.name" type="text" class="kd-ig-mini-in" placeholder="角色名" @input="markDirty" />
                <select v-model="d.active_outfit" class="kd-ig-mini-sel" @change="markDirty">
                  <option value="">无默认服装</option>
                  <option v-for="o in d.outfits" :key="o.name" :value="o.name">默认服装：{{ o.name }}</option>
                </select>
              </div>
              <button type="button" class="kd-ig-del" @click="draft.character_dna.splice(dIdx, 1); markDirty()">删</button>
            </div>
            <label class="kd-ig-field">
              <span>永久体征（发色 / 瞳色 / 脸型 / 标志配饰）</span>
              <input v-model="d.permanent_tags" type="text" placeholder="silver long hair, amber eyes, slender..." @input="markDirty" />
            </label>
            <div class="kd-ig-outfits">
              <div v-for="(o, oIdx) in d.outfits" :key="oIdx" class="kd-ig-outfit-row">
                <input v-model="o.name" type="text" class="kd-ig-outfit-name" placeholder="#服装名" @input="markDirty" />
                <input v-model="o.tags" type="text" class="kd-ig-outfit-tags" placeholder="服装标签…" @input="markDirty" />
                <button type="button" class="kd-ig-del" @click="d.outfits.splice(oIdx, 1); markDirty()">×</button>
              </div>
              <button type="button" class="kd-ig-ghost-sm" @click="d.outfits.push({ name: `服装${d.outfits.length + 1}`, tags: '' }); markDirty()">+ 加一套服装</button>
            </div>
          </div>
        </section>
      </div>

      <!-- 分页 4：展示、存储、NAI Vibe/V5 参考图 & ComfyUI 智能绑定 -->
      <ImageGenGeekTab v-else v-model:draft="draft" @dirty="markDirty" />
    </template>
  </div>
</template>

<style scoped>
.kd-ig-studio { display: flex; flex-direction: column; gap: var(--space-3); }
.kd-ig-loading, .kd-ig-empty { padding: var(--space-4); text-align: center; color: var(--sv-ink-faint); font-size: var(--text-xs); }
.kd-ig-hero { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: var(--space-2); padding: var(--space-3); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line-strong); background: var(--sv-surface-elevated); }
.kd-ig-hero-left { display: flex; flex-direction: column; gap: var(--space-1); }
.kd-ig-master-toggle { display: inline-flex; align-items: center; gap: var(--space-2); cursor: pointer; }
.kd-ig-master-label { font-size: var(--text-sm); font-weight: 700; color: var(--sv-ink); }
.kd-ig-hero-sub { font-size: var(--text-2xs); color: var(--sv-ink-faint); }
.kd-ig-hero-actions, .kd-ig-inline { display: inline-flex; align-items: center; flex-wrap: wrap; gap: var(--space-2); }
.kd-ig-tabs { display: flex; flex-wrap: wrap; gap: var(--space-1-5); }
.kd-ig-tab { padding: var(--space-1-5) var(--space-3); border-radius: 999px; border: var(--bw-thin) solid var(--sv-line-strong); background: var(--sv-surface-elevated); color: var(--sv-ink-soft); font-size: var(--text-xs); font-weight: 600; cursor: pointer; }
.kd-ig-tab.active { background: var(--sv-pink-dark); border-color: var(--sv-pink-dark); color: var(--sv-white); }
.kd-ig-engine-layout { display: grid; grid-template-columns: minmax(0, 1fr) 260px; gap: var(--space-3); align-items: start; }
.kd-ig-col-main, .kd-ig-stack { display: flex; flex-direction: column; gap: var(--space-3); min-width: 0; }
.kd-ig-card, .kd-ig-test-panel { display: flex; flex-direction: column; gap: var(--space-2-5); padding: var(--space-3-5); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); background: var(--sv-surface-elevated); }
.kd-ig-card-head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: var(--space-2); }
.kd-ig-card-title { margin: 0; font-size: var(--text-sm); font-weight: 700; color: var(--sv-ink); }
.kd-ig-prof-bar { display: flex; flex-wrap: wrap; gap: var(--space-1-5); }
.kd-ig-prof-chip {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  padding: var(--space-1-5) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  cursor: pointer;
}
.kd-ig-prof-chip.selected { border-color: var(--sv-pink-dark); background: var(--sv-pink-light); }
.kd-ig-prof-chip.active::before {
  content: '';
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: var(--sv-pink-dark);
}
.kd-ig-prof-kind { font-style: normal; font-size: var(--text-2xs); color: var(--sv-ink-faint); }
.kd-ig-grid-2 { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2-5); }
.kd-span-2 { grid-column: span 2; }
.kd-ig-field { display: flex; flex-direction: column; gap: var(--space-1); font-size: var(--text-xs); color: var(--sv-ink-soft); }
.kd-ig-combo { display: flex; align-items: center; gap: var(--space-1-5); }
.kd-ig-combo > input, .kd-ig-combo > select { flex: 1; min-width: 0; }
.kd-ig-field input, .kd-ig-field select, .kd-ig-mini-in, .kd-ig-mini-sel, .kd-ig-textarea, .kd-ig-outfit-name, .kd-ig-outfit-tags {
  padding: var(--space-1-5) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-family: inherit;
}
.kd-ig-checks { display: flex; flex-direction: column; gap: var(--space-1-5); font-size: var(--text-xs); color: var(--sv-ink); }
.kd-ig-check-inline { display: inline-flex; align-items: center; gap: var(--space-1-5); font-size: var(--text-xs); color: var(--sv-ink); }
.kd-ig-save, .kd-ig-primary-sm, .kd-ig-primary-full {
  padding: var(--space-1-5) var(--space-3);
  border-radius: var(--radius);
  border: 0;
  background: var(--sv-pink-dark);
  color: var(--sv-white);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
}
.kd-ig-primary-full { width: 100%; }
.kd-ig-ghost, .kd-ig-ghost-sm {
  padding: var(--space-1-5) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  cursor: pointer;
}
.kd-ig-active-badge {
  padding: var(--space-1) var(--space-2);
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-dark);
  font-size: var(--text-2xs);
  font-weight: 600;
}
.kd-ig-del { border: 0; background: transparent; color: var(--sv-red); font-size: var(--text-xs); cursor: pointer; }
.kd-ig-probe-note { margin: 0; font-size: var(--text-xs); color: var(--sv-ink-soft); }
.kd-ig-preview-box {
  aspect-ratio: 2 / 3;
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
  background: var(--sv-bg);
  overflow: hidden;
  display: flex;
  align-items: center;
  justify-content: center;
}
.kd-ig-preview-img { width: 100%; height: 100%; object-fit: cover; display: block; }
.kd-ig-preview-empty { padding: var(--space-3); text-align: center; font-size: var(--text-2xs); color: var(--sv-ink-faint); line-height: 1.5; }
.kd-ig-preview-meta { font: 500 var(--text-2xs)/1.4 var(--font-mono); color: var(--sv-ink-soft); }
.kd-ig-style-list { display: flex; flex-direction: column; gap: var(--space-2-5); }
.kd-ig-style-item {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
}
.kd-ig-style-item.active { border-color: var(--sv-pink-dark); }
.kd-ig-at { font-family: var(--font-mono); font-weight: 700; color: var(--sv-pink-dark); }
.kd-ig-outfits { display: flex; flex-direction: column; gap: var(--space-1-5); }
.kd-ig-outfit-row { display: flex; align-items: center; gap: var(--space-1-5); }
.kd-ig-outfit-name { width: 100px; }
.kd-ig-outfit-tags { flex: 1; }

@media (max-width: 900px) {
  .kd-ig-engine-layout { grid-template-columns: 1fr; }
  .kd-ig-grid-2 { grid-template-columns: 1fr; }
  .kd-span-2 { grid-column: span 1; }
}
</style>
