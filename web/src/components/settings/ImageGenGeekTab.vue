<script setup lang="ts">
// 生图工作台 · 高级与极客分页（展示布局、存储压缩 + Milestone C：NAI Vibe/V5 参考图 + ComfyUI 拖拽智能节点绑定）
import { onBeforeUnmount, ref } from 'vue';
import { withImageSpendConfirmation } from '../../composables/useImageSpend';
import { useAppStore } from '../../store';
import { isAndroid } from '../../platform';
import {
  analyzeComfyWorkflow,
  parseNaiVibeFile,
  uploadNaiReferenceImage,
  type ComfyBindingProposal,
  type ImageGenConfig,
} from '../../api/imageGen';
import { showToast } from '../../composables/useFeedback';

const appStore = useAppStore();
let disposed = false;
onBeforeUnmount(() => { disposed = true; });
const draft = defineModel<ImageGenConfig>('draft', { required: true });

const emit = defineEmits<{ (e: 'dirty'): void }>();

const importingAvatar = ref(false);

const comfyName = ref('我的 ComfyUI 工作流');
const comfyJsonText = ref('');
const comfyUseLlm = ref(true);
const comfyAnalyzing = ref(false);
const comfyProposal = ref<ComfyBindingProposal | null>(null);

async function onVibeFileChange(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  try {
    if (!/\.(?:naiv4vibe|json)$/i.test(file.name)) throw new Error('请选择 .naiv4vibe 或 .json 文件。');
    const raw = await file.text();
    const items = await parseNaiVibeFile(raw, file.name.replace(/\.[^.]+$/, ''));
    const groupId = `vibe-${Date.now()}`;
    draft.value.nai_vibes.push({
      id: groupId,
      name: file.name.replace(/\.[^.]+$/, ''),
      items,
    });
    draft.value.active_vibe_group_id = groupId;
    emit('dirty');
    showToast(`已导入 ${items.length} 条 Vibe 编码`, 'success');
  } catch (err: unknown) {
    showToast(`导入失败：${err instanceof Error ? err.message : String(err)}`, 'error');
  }
}

async function onRefImageChange(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  const reader = new FileReader();
  reader.onload = async () => {
    try {
      const dataUrl = String(reader.result || '');
      const uploaded = await uploadNaiReferenceImage(file.name, dataUrl);
      draft.value.nai_references.push({
        id: `ref-${Date.now()}`,
        name: file.name.replace(/\.[^.]+$/, ''),
        enabled: true,
        image_id: uploaded.id,
        ref_type: 'character',
        strength: 0.8,
        prefer_same_outfit: true,
      });
      emit('dirty');
      showToast('参考图已落盘并加入 V5 Precise Reference', 'success');
    } catch (err: unknown) {
      showToast(`上传参考图失败：${err instanceof Error ? err.message : String(err)}`, 'error');
    }
  };
  reader.readAsDataURL(file);
}

async function importCurrentCharacterAvatar(): Promise<void> {
  const ch = appStore.currentCharacter;
  if (!ch?.avatar_path || importingAvatar.value) {
    showToast('当前角色卡未设置立绘头像', 'info');
    return;
  }
  const fileName = ch.avatar_path.split(/[\\/]/).pop() ?? '';
  if (!fileName) return;
  importingAvatar.value = true;
  try {
    const resp = await fetch(`/api/avatars/${encodeURIComponent(fileName)}`);
    if (!resp.ok) throw new Error(`读取立绘失败（HTTP ${resp.status}）`);
    const blob = await resp.blob();
    const dataUrl = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result || ''));
      reader.onerror = () => reject(new Error('读取立绘数据失败'));
      reader.readAsDataURL(blob);
    });
    const label = `${ch.chara_name || ch.name || '角色'}立绘`;
    const uploaded = await uploadNaiReferenceImage(label, dataUrl);
    draft.value.nai_references.push({
      id: `ref-${Date.now()}`,
      name: label,
      enabled: true,
      image_id: uploaded.id,
      ref_type: 'character',
      strength: 0.85,
      prefer_same_outfit: true,
    });
    emit('dirty');
    showToast(`已导入「${label}」为参考图，保存后开启参考图锁脸即可贴脸出图`, 'success');
  } catch (err: unknown) {
    showToast(`导入立绘失败：${err instanceof Error ? err.message : String(err)}`, 'error');
  } finally {
    importingAvatar.value = false;
  }
}

async function onComfyDropFile(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  if (comfyAnalyzing.value) return;
  try {
    if (!/\.(?:json|png)$/i.test(file.name)) throw new Error('请选择 ComfyUI 的 JSON 文件或 PNG 原图。');
    const name = file.name.replace(/\.[^.]+$/, '');
    if (file.name.toLowerCase().endsWith('.json')) {
      const text = await file.text();
      if (disposed) return;
      comfyName.value = name;
      comfyJsonText.value = text;
      await runComfyAnalyze(text, undefined);
      return;
    }
    const signature = new Uint8Array(await file.slice(0, 8).arrayBuffer());
    if (![137, 80, 78, 71, 13, 10, 26, 10].every((byte, i) => signature[i] === byte)) {
      throw new Error('无法识别这张 PNG，请选择未压缩的原图。');
    }
    const reader = new FileReader();
    reader.onerror = () => showToast('读取图片失败，请重新选择。', 'error');
    reader.onload = async () => {
      if (disposed) return;
      comfyName.value = name;
      await runComfyAnalyze(undefined, String(reader.result || ''));
    };
    reader.readAsDataURL(file);
  } catch (error) {
    showToast(error instanceof Error ? error.message : '文件读取失败', 'error');
  }
}

async function runComfyAnalyze(workflowJson?: string, pngBase64?: string): Promise<void> {
  if (comfyAnalyzing.value || disposed) return;
  const useModel = comfyUseLlm.value;
  const text = comfyJsonText.value;
  const current = () => !disposed && comfyUseLlm.value === useModel && comfyJsonText.value === text;
  comfyProposal.value = null;
  comfyAnalyzing.value = true;
  try {
    const read = () => analyzeComfyWorkflow({
      workflow_json: workflowJson,
      png_base64: pngBase64,
      use_llm: useModel,
    });
    const res = useModel ? await withImageSpendConfirmation('comfy', read, current) : await read();
    if (!res || !current()) return;
    comfyJsonText.value = res.workflow_json;
    comfyProposal.value = res.proposal;
    showToast(`识别完成：命中 ${res.proposal.diff.length} 处节点绑定`, 'success');
  } catch (err: unknown) {
    showToast(`解析失败：${err instanceof Error ? err.message : String(err)}`, 'error');
  } finally {
    comfyAnalyzing.value = false;
  }
}

function saveComfyProposal(): void {
  if (!comfyJsonText.value.trim() || !comfyProposal.value) return;
  const id = `wf-${Date.now()}`;
  draft.value.comfy_workflows.push({
    id,
    name: comfyName.value.trim() || '自定义工作流',
    workflow_json: comfyJsonText.value,
    bindings: comfyProposal.value.bindings,
  });
  const comfyProfile = draft.value.profiles.find((p) => p.provider === 'comfyui');
  if (comfyProfile && !comfyProfile.comfy_workflow_id) {
    comfyProfile.comfy_workflow_id = id;
  }
  comfyProposal.value = null;
  comfyJsonText.value = '';
  emit('dirty');
  showToast('已保存 ComfyUI 工作流模板（记得点击顶部保存配置）', 'success');
}
</script>

<template>
  <div class="kd-ig-stack">
    <!-- 展示与存储 -->
    <section class="kd-ig-card">
      <h4 class="kd-ig-card-title">展示与落盘策略</h4>
      <div class="kd-ig-grid-2">
        <label class="kd-ig-field">
          <span>默认画幅比例</span>
          <select v-model="draft.display.default_aspect" class="sv-select" @change="emit('dirty')">
            <option value="2:3">竖图 2:3（人像推荐）</option>
            <option value="3:4">竖图 3:4</option>
            <option value="1:1">方图 1:1</option>
            <option value="3:2">横图 3:2</option>
            <option value="16:9">电影宽屏 16:9</option>
            <option value="9:16">手机竖屏 9:16</option>
          </select>
        </label>
        <label class="kd-ig-field">
          <span>落盘图像格式</span>
          <select v-model="draft.display.output_format" class="sv-select" @change="emit('dirty')">
            <option value="original">保留原图（无损最省 CPU）</option>
            <option value="webp">WebP 无损压缩</option>
            <option value="jpeg">JPEG 高画质压缩（省空间）</option>
            <option value="png">强制 PNG</option>
          </select>
        </label>
        <label class="kd-ig-field">
          <span>最大并发数（1~6）</span>
          <input v-model.number="draft.display.max_concurrency" type="number" class="sv-input" min="1" max="6" @change="emit('dirty')" />
        </label>
        <label class="kd-ig-field">
          <span>JPEG 压缩画质（50~100）</span>
          <input v-model.number="draft.display.jpeg_quality" type="number" class="sv-input" min="50" max="100" @change="emit('dirty')" />
        </label>
      </div>
      <div class="kd-ig-checks">
        <label><input v-model="draft.display.show_caption" type="checkbox" @change="emit('dirty')" /> 显示中文图注（适配纸质书页铜版插页）</label>
        <label><input v-model="draft.display.confirm_anlas_spend" type="checkbox" @change="emit('dirty')" /> 在 NovelAI 的费用确认中显示 Anlas 估算</label>
        <p class="sv-note">关闭估算仍需确认。所有引擎出图前都会询问，包括本地服务。本机无法核实套餐，金额以服务商账单为准。</p>
        <label><input v-model="draft.display.privacy_blur_default" type="checkbox" @change="emit('dirty')" /> 启动与打开画廊默认开启隐私模糊</label>
      </div>
    </section>

    <!-- NovelAI V4.5 / V5 Vibe Transfer + Precise Reference -->
    <section class="kd-ig-card">
      <div class="kd-ig-card-head">
        <h4 class="kd-ig-card-title">参考图锁脸与 Vibe（NovelAI V4.5/V5 &amp; OpenAI /images/edits 共用）</h4>
        <div class="kd-ig-inline">
          <label class="sv-btn ghost sv-btn-sm kd-ig-file-btn">
            导入 .naiv4vibe
            <input type="file" :accept="isAndroid ? undefined : '.naiv4vibe,.json'" hidden @change="onVibeFileChange" />
          </label>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :disabled="importingAvatar || !appStore.currentCharacter?.avatar_path"
            @click="importCurrentCharacterAvatar"
          >{{ importingAvatar ? '导入中…' : '✦ 导入当前角色卡立绘' }}</button>
          <label class="sv-btn ghost sv-btn-sm kd-ig-file-btn">
            上传 V5 参考图
            <input type="file" accept="image/png,image/jpeg,image/webp" hidden @change="onRefImageChange" />
          </label>
        </div>
      </div>

      <div v-if="draft.nai_vibes.length > 0" class="kd-ig-sublist">
        <label class="kd-ig-field">
          <span>当前激活 Vibe 组</span>
          <select v-model="draft.active_vibe_group_id" class="sv-select" @change="emit('dirty')">
            <option :value="null">不启用 Vibe Transfer</option>
            <option v-for="g in draft.nai_vibes" :key="g.id" :value="g.id">{{ g.name }}（{{ g.items.length }} 条）</option>
          </select>
        </label>
      </div>

      <div v-if="draft.nai_references.length > 0" class="kd-ig-ref-list">
        <div v-for="(r, idx) in draft.nai_references" :key="r.id" class="kd-ig-ref-row">
          <img :src="`/api/images/${encodeURIComponent(r.image_id)}`" class="kd-ig-ref-thumb" :alt="r.name" />
          <input v-model="r.enabled" type="checkbox" @change="emit('dirty')" />
          <input v-model="r.name" type="text" class="sv-input kd-ig-mini-in" @change="emit('dirty')" />
          <select v-model="r.ref_type" class="sv-select kd-ig-mini-sel" @change="emit('dirty')">
            <option value="character">Character 角色</option>
            <option value="style">Style 画风</option>
            <option value="character_and_style">角色 + 画风</option>
            <option value="outfit">Outfit 服装(V5)</option>
          </select>
          <input v-model.number="r.strength" type="number" step="0.1" min="-5" max="5" class="sv-input kd-ig-mini-num" @change="emit('dirty')" />
          <button type="button" class="kd-ig-del" @click="draft.nai_references.splice(idx, 1); emit('dirty')">删</button>
        </div>
      </div>
      <p v-else class="kd-ig-hint">提示：上传角色立绘后后端会自动执行 97 桶中心智能裁切；V4.5 上 Vibe 与参考图互斥，V5 可同时启用。</p>
    </section>

    <!-- ComfyUI 拖拽 PNG/JSON 智能节点绑定 -->
    <section class="kd-ig-card">
      <div class="kd-ig-card-head">
        <h4 class="kd-ig-card-title">ComfyUI 工作流模板（拖拽 PNG / API JSON 智能节点绑定）</h4>
        <label class="sv-btn ghost sv-btn-sm kd-ig-file-btn">
          导入 PNG / JSON
          <input type="file" :accept="isAndroid ? undefined : '.json,image/png'" hidden @change="onComfyDropFile" />
        </label>
      </div>
      <div class="kd-ig-inline">
        <input v-model="comfyName" type="text" class="sv-input kd-ig-mini-in" placeholder="模板名称" />
        <label class="kd-ig-check-inline">
          <input v-model="comfyUseLlm" type="checkbox" /> 启用副 API 辅助辨认复杂节点
        </label>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          :disabled="comfyAnalyzing || !comfyJsonText.trim()"
          @click="runComfyAnalyze(comfyJsonText, undefined)"
        >{{ comfyAnalyzing ? '识别中…' : '分析粘贴的 JSON' }}</button>
      </div>
      <textarea
        v-model="comfyJsonText"
        rows="3"
        class="sv-input kd-ig-textarea"
        placeholder="可直接导入 ComfyUI 生成的 PNG 原图，或在此粘贴 Save (API Format) JSON…"
      ></textarea>

      <div v-if="comfyProposal" class="kd-ig-diff-box">
        <div class="kd-ig-diff-head">
          <span>识别到 {{ comfyProposal.diff.length }} 处节点绑定（确认无误后点保存）</span>
          <button type="button" class="sv-btn primary sv-btn-sm" @click="saveComfyProposal">确认并保存模板</button>
        </div>
        <div v-for="item in comfyProposal.diff" :key="`${item.role}-${item.node_id}`" class="kd-ig-diff-row">
          <strong>{{ item.role }}</strong>
          <code>#{{ item.node_id }} ({{ item.class_type }}).{{ item.field }}</code>
          <span class="kd-ig-diff-prev">{{ item.current_preview }}</span>
        </div>
      </div>

      <div v-if="draft.comfy_workflows.length > 0" class="kd-ig-wf-list">
        <div v-for="(wf, idx) in draft.comfy_workflows" :key="wf.id" class="kd-ig-wf-chip">
          <span>{{ wf.name }}</span>
          <button type="button" class="kd-ig-del" @click="draft.comfy_workflows.splice(idx, 1); emit('dirty')">×</button>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.kd-ig-stack { display: flex; flex-direction: column; gap: var(--space-3); }
.kd-ig-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
  padding: var(--space-3-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
}
.kd-ig-card-head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: var(--space-2); }
.kd-ig-card-title { margin: 0; font-size: var(--text-sm); font-weight: 700; color: var(--sv-ink); }
.kd-ig-grid-2 { display: grid; grid-template-columns: repeat(auto-fit, minmax(210px, 1fr)); gap: var(--space-2-5); }
.kd-ig-field { display: flex; flex-direction: column; gap: var(--space-1); font-size: var(--text-xs); color: var(--sv-ink-soft); }
.kd-ig-mini-in, .kd-ig-mini-sel { width: auto; }
.kd-ig-textarea { resize: vertical; width: 100%; box-sizing: border-box; }
.kd-ig-checks { display: flex; flex-direction: column; gap: var(--space-1-5); font-size: var(--text-xs); color: var(--sv-ink); }
.kd-ig-inline { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-2); }
.kd-ig-check-inline { display: inline-flex; align-items: center; gap: var(--space-1); font-size: var(--text-xs); color: var(--sv-ink-soft); }
.kd-ig-file-btn { display: inline-flex; align-items: center; cursor: pointer; }
.kd-ig-ref-list { display: flex; flex-direction: column; gap: var(--space-1-5); }
.kd-ig-ref-row { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-1-5); }
.kd-ig-ref-thumb { width: 34px; height: 34px; object-fit: cover; border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); }
.kd-ig-mini-num { width: 68px; flex: none; }
.kd-ig-del { border: 0; background: transparent; color: var(--sv-red); font-size: var(--text-xs); cursor: pointer; }
.kd-ig-hint { margin: 0; font-size: var(--text-2xs); color: var(--sv-ink-faint); }
.kd-ig-diff-box {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  padding: var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-pink-deep);
  background: var(--sv-bg);
}
.kd-ig-diff-head { display: flex; align-items: center; justify-content: space-between; font-size: var(--text-xs); font-weight: 600; }
.kd-ig-diff-row { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-2); font-size: var(--text-2xs); color: var(--sv-ink-soft); }
.kd-ig-diff-prev { color: var(--sv-ink-faint); }
.kd-ig-wf-list { display: flex; flex-wrap: wrap; gap: var(--space-1-5); }
.kd-ig-wf-chip {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: var(--space-1) var(--space-2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  font-size: var(--text-xs);
}
</style>
