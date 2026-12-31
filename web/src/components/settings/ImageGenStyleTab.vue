<script setup lang="ts">
// 生图工作台 · 分页 3：画风预设库（含「吸收他人画风」：提示词 / PNG 元数据 / 视觉识图 / 当前角色卡立绘）& 角色外貌 DNA 档案库
import { onBeforeUnmount, ref } from 'vue';
import { withImageSpendConfirmation } from '../../composables/useImageSpend';
import { useAppStore } from '../../store';
import {
  absorbImageStyle,
  extractCharacterDna,
  fetchDefaultImageStyles,
  type CharacterDnaEntry,
  type ImageGenConfig,
} from '../../api/imageGen';
import { showToast } from '../../composables/useFeedback';

const appStore = useAppStore();
let disposed = false;
onBeforeUnmount(() => { disposed = true; });
const draft = defineModel<ImageGenConfig>('draft', { required: true });
const emit = defineEmits<{ (e: 'dirty'): void }>();

const extractingDna = ref(false);
const showAbsorbBox = ref(false);
const absorbPromptText = ref('');
const absorbImageDataUrl = ref('');
const absorbImageName = ref('');
const absorbing = ref(false);
const restoringDefaults = ref(false);

function removeStylePreset(index: number): void {
  const cfg = draft.value;
  const [removed] = cfg.style_presets.splice(index, 1);
  if (cfg.active_style_id === removed?.id) cfg.active_style_id = cfg.style_presets[0]?.id ?? null;
  emit('dirty');
}

function renameOutfit(person: CharacterDnaEntry, index: number, event: Event): void {
  const outfit = person.outfits[index];
  if (!outfit || !(event.target instanceof HTMLInputElement)) return;
  const selected = !!outfit.name && outfit.name === person.active_outfit;
  outfit.name = event.target.value;
  if (selected) person.active_outfit = outfit.name;
  emit('dirty');
}

function removeOutfit(person: CharacterDnaEntry, index: number): void {
  const [removed] = person.outfits.splice(index, 1);
  if (person.active_outfit === removed?.name) person.active_outfit = '';
  emit('dirty');
}

function addStylePreset(): void {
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
  emit('dirty');
}

async function restoreDefaultStyles(): Promise<void> {
  if (restoringDefaults.value) return;
  restoringDefaults.value = true;
  try {
    const defaults = await fetchDefaultImageStyles();
    if (!defaults.length) return;
    let added = 0;
    // 移除带冲突词（expressive eyes / soft bokeh）的旧版默认预设，避免继续误选
    const legacyIdx = draft.value.style_presets.findIndex((s) => s.id === 'style-anime-cinematic');
    if (legacyIdx >= 0) {
      draft.value.style_presets.splice(legacyIdx, 1);
    }
    for (const preset of defaults) {
      if (!draft.value.style_presets.some((s) => s.id === preset.id)) {
        draft.value.style_presets.unshift(preset);
        added += 1;
      }
    }
    if (
      !draft.value.active_style_id ||
      draft.value.active_style_id === 'style-anime-cinematic'
    ) {
      draft.value.active_style_id = defaults[0].id;
    }
    emit('dirty');
    showToast(
      added > 0 ? `已补全 ${added} 套推荐无冲突画风，记得点击顶部保存配置` : '推荐画风已是最新',
      'success',
    );
  } catch (e: unknown) {
    showToast(`获取推荐画风失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    restoringDefaults.value = false;
  }
}

function onAbsorbFileChange(e: Event): void {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  const reader = new FileReader();
  reader.onload = () => {
    absorbImageDataUrl.value = String(reader.result || '');
    absorbImageName.value = file.name.replace(/\.[^.]+$/, '');
    showToast(`已载入参考图「${absorbImageName.value}」，点「开始提纯画风」即可吸收`, 'info');
  };
  reader.readAsDataURL(file);
}

async function runAbsorbStyle(payload?: {
  prompt_text?: string;
  image_data_url?: string;
  name_hint?: string;
}): Promise<void> {
  if (absorbing.value) return;
  const body = payload ?? {
    prompt_text: absorbPromptText.value.trim(),
    image_data_url: absorbImageDataUrl.value || undefined,
    name_hint: absorbImageName.value || undefined,
  };
  if (!body.prompt_text && !body.image_data_url) {
    showToast('请先粘贴别人的提示词/画师串，或上传一张参考作品图', 'info');
    return;
  }
  absorbing.value = true;
  try {
    const { value: prompt } = absorbPromptText;
    const { value: image } = absorbImageDataUrl;
    const current = () => !disposed && absorbPromptText.value === prompt && absorbImageDataUrl.value === image;
    const res = await withImageSpendConfirmation('style', () => absorbImageStyle(body), current);
    if (!res || !current()) return;
    draft.value.style_presets.unshift(res.style);
    draft.value.active_style_id = res.style.id;
    absorbPromptText.value = '';
    absorbImageDataUrl.value = '';
    absorbImageName.value = '';
    showAbsorbBox.value = false;
    emit('dirty');
    const srcNote = res.extracted_meta ? '（已解析 PNG 内嵌元数据）' : '';
    showToast(`已吸收画风「${res.style.name}」并设为当前画风${srcNote}，记得点击保存`, 'success');
  } catch (e: unknown) {
    showToast(`吸收画风失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    absorbing.value = false;
  }
}

async function absorbCurrentCharacterAvatarStyle(): Promise<void> {
  const ch = appStore.currentCharacter;
  if (!ch?.avatar_path || absorbing.value) {
    showToast('当前角色卡未设置立绘头像', 'info');
    return;
  }
  const fileName = ch.avatar_path.split(/[\\/]/).pop() ?? '';
  if (!fileName) return;
  absorbing.value = true;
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
    absorbing.value = false;
    await runAbsorbStyle({
      image_data_url: dataUrl,
      name_hint: `${ch.chara_name || ch.name || '角色卡'}立绘画风`,
    });
  } catch (e: unknown) {
    absorbing.value = false;
    showToast(`吸收立绘画风失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

function addCharacterDna(): void {
  draft.value.character_dna.push({
    id: `dna-${Date.now()}`,
    name: appStore.currentCharacterName || '新角色',
    aliases: [],
    character_id: appStore.currentCharacterId || '',
    permanent_tags: '',
    outfits: [{ name: '日常', tags: '' }],
    active_outfit: '日常',
  });
  emit('dirty');
}

async function runExtractCurrentCharacterDna(): Promise<void> {
  if (!appStore.currentCharacterId) {
    showToast('请先在侧栏选中一个角色卡', 'info');
    return;
  }
  if (extractingDna.value) return;
  extractingDna.value = true;
  const id = appStore.currentCharacterId;
  try {
    const current = () => !disposed && id === appStore.currentCharacterId;
    const dna = await withImageSpendConfirmation('dna', () => extractCharacterDna(id), current);
    if (!dna || !current()) return;
    draft.value.character_dna.unshift(dna);
    emit('dirty');
    showToast(`已从「${dna.name}」自动提炼外貌 DNA 与服装！`, 'success');
  } catch (e: unknown) {
    showToast(`提炼失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    extractingDna.value = false;
  }
}
</script>

<template>
  <div class="kd-ig-stack">
    <section class="kd-ig-card">
      <div class="kd-ig-card-head">
        <h4 class="kd-ig-card-title">画师串与画风预设</h4>
        <div class="kd-ig-inline">
          <button type="button" class="sv-btn primary sv-btn-sm" @click="showAbsorbBox = !showAbsorbBox">
            {{ showAbsorbBox ? '收起吸收面板' : '✦ 吸收他人画风' }}
          </button>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :disabled="restoringDefaults"
            @click="restoreDefaultStyles"
          >{{ restoringDefaults ? '加载中…' : '补全推荐画风' }}</button>
          <button type="button" class="sv-btn ghost sv-btn-sm" @click="addStylePreset">+ 新建画风</button>
        </div>
      </div>

      <!-- 吸收别人画风（提示词 / PNG 元数据 / 参考样图 / 当前角色卡立绘） -->
      <div v-if="showAbsorbBox" class="kd-ig-absorb-box">
        <p class="kd-ig-hint">
          粘贴别人分享的提示词/画师串，或上传参考作品图（自动读取 SD/NAI/ComfyUI 的 PNG 内嵌参数，无参数图则走副 API 视觉反推），自动剥离人物与服装，只保留纯净画风。
        </p>
        <textarea
          v-model="absorbPromptText"
          rows="3"
          class="sv-input kd-ig-textarea"
          placeholder="在此粘贴别人分享的 Prompt / 画师串（例如 @画师名、by artist、rendering tags…），也可留空仅传参考图"
        ></textarea>
        <div class="kd-ig-inline">
          <label class="sv-btn ghost sv-btn-sm kd-ig-file-btn">
            上传作品图 / PNG 原图
            <input type="file" accept="image/png,image/jpeg,image/webp" hidden @change="onAbsorbFileChange" />
          </label>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :disabled="absorbing || !appStore.currentCharacter?.avatar_path"
            @click="absorbCurrentCharacterAvatarStyle"
          >{{ absorbing ? '提纯中…' : '✦ 直接吸收当前角色卡立绘画风' }}</button>
          <button
            type="button"
            class="sv-btn primary sv-btn-sm"
            :disabled="absorbing || (!absorbPromptText.trim() && !absorbImageDataUrl)"
            @click="runAbsorbStyle()"
          >{{ absorbing ? '正在提纯画风…' : '开始提纯画风' }}</button>
        </div>
        <div v-if="absorbImageDataUrl" class="kd-ig-absorb-prev">
          <img :src="absorbImageDataUrl" :alt="absorbImageName" class="kd-ig-absorb-thumb" />
          <span>已载入样图：{{ absorbImageName }}</span>
          <button type="button" class="kd-ig-del" @click="absorbImageDataUrl = ''; absorbImageName = ''">移除</button>
        </div>
      </div>

      <div class="kd-ig-style-list">
        <div
          v-for="(st, idx) in draft.style_presets"
          :key="st.id"
          class="kd-ig-style-item"
          :class="{ active: draft.active_style_id === st.id }"
        >
          <div class="kd-ig-card-head">
            <div class="kd-ig-check-inline">
              <input
                type="radio"
                name="active-style"
                :aria-label="`启用画风 ${st.name}`"
                :checked="draft.active_style_id === st.id"
                @change="draft.active_style_id = st.id; emit('dirty')"
              />
              <input v-model="st.name" type="text" aria-label="画风名称" class="sv-input kd-ig-mini-in" @input="emit('dirty')" />
            </div>
            <button
              v-if="draft.style_presets.length > 1"
              type="button"
              class="kd-ig-del"
              @click="removeStylePreset(idx)"
            >删</button>
          </div>
          <div class="kd-ig-grid-2">
            <label class="kd-ig-field">
              <span>前置画风 / 画师串</span>
              <input v-model="st.prefix" type="text" class="sv-input" @input="emit('dirty')" />
            </label>
            <label class="kd-ig-field">
              <span>后置质量词</span>
              <input v-model="st.suffix" type="text" class="sv-input" @input="emit('dirty')" />
            </label>
            <label class="kd-ig-field kd-span-2">
              <span>通用负向词</span>
              <input v-model="st.negative" type="text" class="sv-input" @input="emit('dirty')" />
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
            class="sv-btn primary sv-btn-sm"
            :disabled="extractingDna || !appStore.currentCharacterId"
            @click="runExtractCurrentCharacterDna"
          >{{ extractingDna ? '正在提炼…' : '✦ 从当前角色卡一键提炼 DNA' }}</button>
          <button type="button" class="sv-btn ghost sv-btn-sm" @click="addCharacterDna">+ 手动新增</button>
        </div>
      </div>

      <div v-if="draft.character_dna.length === 0" class="kd-ig-empty">
        暂无角色外貌锚点。点击右上角「一键提炼 DNA」，副 API 会自动把当前角色卡和世界书里的发色、瞳色、体型与多套服装抽成固定词条。
      </div>
      <div v-for="(d, dIdx) in draft.character_dna" :key="d.id" class="kd-ig-style-item">
        <div class="kd-ig-card-head">
          <div class="kd-ig-inline">
            <span class="kd-ig-at">@</span>
            <input v-model="d.name" type="text" class="sv-input kd-ig-mini-in" placeholder="角色名" @input="emit('dirty')" />
            <select v-model="d.active_outfit" class="sv-select kd-ig-mini-sel" @change="emit('dirty')">
              <option value="">无默认服装</option>
              <option v-for="o in d.outfits" :key="o.name" :value="o.name">默认服装：{{ o.name }}</option>
            </select>
          </div>
          <button type="button" class="kd-ig-del" @click="draft.character_dna.splice(dIdx, 1); emit('dirty')">删</button>
        </div>
        <label class="kd-ig-field">
          <span>永久体征（发色 / 瞳色 / 脸型 / 标志配饰）</span>
          <input v-model="d.permanent_tags" type="text" class="sv-input" placeholder="silver long hair, amber eyes, slender..." @input="emit('dirty')" />
        </label>
        <div class="kd-ig-outfits">
          <div v-for="(o, oIdx) in d.outfits" :key="oIdx" class="kd-ig-outfit-row">
            <input :value="o.name" type="text" class="sv-input kd-ig-outfit-name" placeholder="#服装名" @input="renameOutfit(d, oIdx, $event)" />
            <input v-model="o.tags" type="text" class="sv-input kd-ig-outfit-tags" placeholder="服装标签…" @input="emit('dirty')" />
            <button type="button" class="kd-ig-del" aria-label="删除服装" @click="removeOutfit(d, oIdx)">×</button>
          </div>
          <button type="button" class="sv-btn ghost sv-btn-sm" @click="d.outfits.push({ name: `服装${d.outfits.length + 1}`, tags: '' }); emit('dirty')">+ 加一套服装</button>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.kd-ig-stack { display: flex; flex-direction: column; gap: var(--space-3); min-width: 0; }
.kd-ig-card { display: flex; flex-direction: column; gap: var(--space-2-5); padding: var(--space-3-5); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); background: var(--sv-surface-elevated); }
.kd-ig-card-head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: var(--space-2); }
.kd-ig-card-title { margin: 0; font-size: var(--text-sm); font-weight: 700; color: var(--sv-ink); }
.kd-ig-inline { display: inline-flex; align-items: center; flex-wrap: wrap; gap: var(--space-2); }
.kd-ig-empty { padding: var(--space-4); text-align: center; color: var(--sv-ink-faint); font-size: var(--text-xs); }
.kd-ig-hint { margin: 0; font-size: var(--text-2xs); color: var(--sv-ink-faint); line-height: 1.6; }
.kd-ig-absorb-box { display: flex; flex-direction: column; gap: var(--space-2); padding: var(--space-3); border-radius: var(--radius); border: var(--bw-thin) dashed var(--sv-pink-deep); background: var(--sv-bg); }
.kd-ig-absorb-prev { display: flex; align-items: center; gap: var(--space-2); font-size: var(--text-xs); color: var(--sv-ink-soft); }
.kd-ig-absorb-thumb { width: 44px; height: 44px; object-fit: cover; border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); }
.kd-ig-grid-2 { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2-5); }
.kd-span-2 { grid-column: span 2; }
.kd-ig-field { display: flex; flex-direction: column; gap: var(--space-1); font-size: var(--text-xs); color: var(--sv-ink-soft); }
.kd-ig-card, .kd-ig-inline, .kd-ig-style-item, .kd-ig-field,
.kd-ig-check-inline, .kd-ig-stack input, .kd-ig-stack select {
  min-width: 0;
  max-width: 100%;
}
.kd-ig-stack .sv-btn { white-space: normal; overflow-wrap: anywhere; }
.kd-ig-check-inline { flex: 1 1 0; }
.kd-ig-check-inline input[type="radio"] { flex: none; }
.kd-ig-mini-in, .kd-ig-mini-sel { width: auto; }
.kd-ig-textarea { resize: vertical; width: 100%; box-sizing: border-box; }
.kd-ig-check-inline { display: inline-flex; align-items: center; gap: var(--space-1-5); font-size: var(--text-xs); color: var(--sv-ink); cursor: pointer; }
.kd-ig-file-btn { display: inline-flex; align-items: center; cursor: pointer; }
.kd-ig-del { min-height: 44px; min-width: 44px; border: none; background: transparent; color: var(--sv-red); padding: var(--space-1) var(--space-1-5); font-size: var(--text-xs); cursor: pointer; }
.kd-ig-style-list { display: flex; flex-direction: column; gap: var(--space-2-5); }
.kd-ig-style-item { display: flex; flex-direction: column; gap: var(--space-2); padding: var(--space-2-5); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); background: var(--sv-bg); }
.kd-ig-style-item.active { border-color: var(--sv-pink-deep); }
.kd-ig-at { font-weight: 700; color: var(--sv-pink-deep); }
.kd-ig-outfits { display: flex; flex-direction: column; gap: var(--space-1-5); }
.kd-ig-outfit-row { display: grid; grid-template-columns: minmax(0, 120px) minmax(0, 1fr) auto; gap: var(--space-1-5); }
@container image-studio (max-width: 500px) {
  .kd-ig-grid-2 { grid-template-columns: minmax(0, 1fr); }
  .kd-ig-outfit-row { grid-template-columns: minmax(0, 1fr) auto; }
  .kd-ig-outfit-tags { grid-column: 1 / -1; }
  .kd-ig-outfit-row .kd-ig-del { grid-column: 2; grid-row: 1; }
  .kd-span-2 { grid-column: auto; }
}
</style>
