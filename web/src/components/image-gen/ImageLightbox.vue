<script setup lang="ts">
// 沉浸式「摄影展」全屏灯箱：
//   - 滚轮/按钮无极缩放、拖拽平移、双击复位、键盘 ←/→ 切多版本、Esc 关闭
//   - 右侧（移动端底部抽屉）EXIF 摄影参数与原地编辑 Prompt 重绘面板
//   - Milestone B：AI 自然语言中文改图指令一键重写重绘
//   - Milestone C：局部涂抹重绘 Inpaint 入口 + 一键设为 NovelAI V5 参考图
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../../store';
import { useImageGenStore } from '../../stores/imageGen';
import type { GeneratedImageItem, GeneratedImageSlot } from '../../api/imageGen';
import { showToast } from '../../composables/useFeedback';
import { reportExportSuccess } from '../../composables/useExportFeedback';
import { saveImageFromUrl } from '../../exportFile';

const appStore = useAppStore();
const imgStore = useImageGenStore();

const target = computed(() => imgStore.lightbox);

const currentSlot = computed<GeneratedImageSlot | null>(() => {
  const t = target.value;
  if (!t) return null;
  const msg = appStore.messages.find((m) => m.id === t.messageId);
  const raw = msg?.extra?.generated_images;
  if (!Array.isArray(raw)) return null;
  return (raw as GeneratedImageSlot[]).find((s) => s.slot_id === t.slotId) ?? null;
});

const items = computed<GeneratedImageItem[]>(() => currentSlot.value?.items ?? []);
const activeIdx = computed(() => {
  if (!currentSlot.value || items.value.length === 0) return 0;
  return Math.min(Math.max(0, currentSlot.value.active_index ?? 0), items.value.length - 1);
});
const currentItem = computed<GeneratedImageItem | null>(() => items.value[activeIdx.value] ?? null);

const providerLabel = computed(() => {
  const raw = currentItem.value?.provider || '';
  return raw.replace(/中转站/g, '公益站').replace(/中转/g, '公益站');
});

// 缩放与平移状态
const scale = ref(1);
const panX = ref(0);
const panY = ref(0);
const dragging = ref(false);
let dragStartX = 0;
let dragStartY = 0;
let startPanX = 0;
let startPanY = 0;

// EXIF / 编辑面板状态（窄屏默认收起，点开图片先沉浸式全屏看原图，点「参数」随时展开）
const drawerOpen = ref(typeof window === 'undefined' ? true : window.innerWidth > 860);
const editPrompt = ref('');
const editNegative = ref('');
const editAspect = ref('2:3');
const lockSeed = ref(false);
const aiInstruction = ref('');
const busyAction = ref(false);
const savingImage = ref(false);

async function saveCurrentImage(): Promise<void> {
  const item = currentItem.value;
  if (!item || savingImage.value) return;
  savingImage.value = true;
  try {
    const res = await saveImageFromUrl(
      `/api/images/${encodeURIComponent(item.id)}`,
      `kedai-${item.id}`,
    );
    if (!res.saved) return;
    reportExportSuccess(res, '已保存原图');
  } catch (e: unknown) {
    showToast(`保存原图失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    savingImage.value = false;
  }
}

watch(
  currentItem,
  (item) => {
    if (!item) return;
    editPrompt.value = item.prompt || '';
    editNegative.value = item.negative_prompt || '';
    editAspect.value = item.aspect || '2:3';
    resetView();
  },
  { immediate: true },
);

function resetView(): void {
  scale.value = 1;
  panX.value = 0;
  panY.value = 0;
}

function zoomBy(delta: number): void {
  scale.value = Math.min(4, Math.max(0.5, Number((scale.value + delta).toFixed(2))));
  if (scale.value <= 1) {
    panX.value = 0;
    panY.value = 0;
  }
}

function onWheel(e: WheelEvent): void {
  e.preventDefault();
  zoomBy(e.deltaY < 0 ? 0.2 : -0.2);
}

function onPointerDown(e: PointerEvent): void {
  if (scale.value <= 1) return;
  dragging.value = true;
  dragStartX = e.clientX;
  dragStartY = e.clientY;
  startPanX = panX.value;
  startPanY = panY.value;
}

function onPointerMove(e: PointerEvent): void {
  if (!dragging.value) return;
  panX.value = startPanX + (e.clientX - dragStartX);
  panY.value = startPanY + (e.clientY - dragStartY);
}

function onPointerUp(): void {
  dragging.value = false;
}

function step(delta: number): void {
  const t = target.value;
  if (!t || items.value.length <= 1) return;
  const next = (activeIdx.value + delta + items.value.length) % items.value.length;
  void imgStore.mutateSlot(t.sessionId, t.messageId, t.slotId, 'select', next);
}

async function applyPromptRegenerate(): Promise<void> {
  const t = target.value;
  const item = currentItem.value;
  if (busyAction.value || !t || !item || !editPrompt.value.trim()) return;
  busyAction.value = true;
  try {
    await imgStore.generateForMessage({
      sessionId: t.sessionId,
      messageId: t.messageId,
      slotId: t.slotId,
      promptOverride: editPrompt.value.trim(),
      negativeOverride: editNegative.value.trim(),
      captionOverride: item.caption,
      aspectOverride: editAspect.value,
      styleIdOverride: 'style-none',
      seedOverride: lockSeed.value ? item.seed : undefined,
    });
  } finally {
    busyAction.value = false;
  }
}

async function applyAiRewrite(): Promise<void> {
  const t = target.value;
  const item = currentItem.value;
  if (busyAction.value || !t || !item || !aiInstruction.value.trim()) return;
  busyAction.value = true;
  try {
    const res = await imgStore.rewriteSlot({
      sessionId: t.sessionId,
      messageId: t.messageId,
      slotId: t.slotId,
      originalPrompt: item.prompt,
      originalNegative: item.negative_prompt,
      instruction: aiInstruction.value.trim(),
      aspect: editAspect.value,
    });
    if (res) aiInstruction.value = '';
  } finally {
    busyAction.value = false;
  }
}

async function copyPrompt(): Promise<void> {
  if (!currentItem.value) return;
  try {
    await navigator.clipboard.writeText(currentItem.value.prompt);
    showToast('已复制提示词', 'success');
  } catch {
    showToast('复制失败', 'error');
  }
}

async function addAsNaiReference(): Promise<void> {
  const item = currentItem.value;
  if (!item || busyAction.value || imgStore.savingConfig) return;
  busyAction.value = true;
  try {
    const cfg = await imgStore.ensureLoaded(true);
    if (!cfg) throw new Error('生图配置加载失败，请重试。');
    const next = JSON.parse(JSON.stringify(cfg));
    next.nai_references.push({
      id: `ref-${Date.now()}`,
      name: item.caption || `参考图 ${next.nai_references.length + 1}`,
      enabled: true,
      image_id: item.id,
      ref_type: 'character',
      strength: 0.8,
      prefer_same_outfit: true,
    });
    await imgStore.saveConfig(next);
    showToast('已加入 NovelAI V5 Precise Reference 参考图库', 'success');
  } catch {
    showToast('未能保存参考图，请检查生图设置后重试。', 'error');
  } finally {
    busyAction.value = false;
  }
}

function launchInpaint(): void {
  const t = target.value;
  const item = currentItem.value;
  if (!t || !item) return;
  imgStore.closeLightbox();
  imgStore.openInpaint({
    sessionId: t.sessionId,
    messageId: t.messageId,
    slotId: t.slotId,
    item,
  });
}

function onKeydown(e: KeyboardEvent): void {
  if (!target.value) return;
  if (e.key === 'Escape') {
    imgStore.closeLightbox();
  } else if (e.key === 'ArrowLeft' && document.activeElement?.tagName !== 'TEXTAREA' && document.activeElement?.tagName !== 'INPUT') {
    step(-1);
  } else if (e.key === 'ArrowRight' && document.activeElement?.tagName !== 'TEXTAREA' && document.activeElement?.tagName !== 'INPUT') {
    step(1);
  }
}

onMounted(() => window.addEventListener('keydown', onKeydown));
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown));
</script>

<template>
  <Teleport to="body">
    <div
      v-if="target && currentItem"
      class="kd-lb-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="插画摄影展灯箱"
      @click.self="imgStore.closeLightbox()"
    >
      <div class="kd-lb-shell" :class="{ 'drawer-collapsed': !drawerOpen }">
        <!-- 主画布舞台 -->
        <div class="kd-lb-stage">
          <div class="kd-lb-topbar">
            <div class="kd-lb-title">
              <button
                type="button"
                class="kd-lb-chip kd-lb-back"
                aria-label="返回"
                @click="imgStore.closeLightbox()"
              >← 返回</button>
              <span class="kd-lb-badge">{{ providerLabel }}</span>
              <span v-if="currentItem.caption" class="kd-lb-caption">{{ currentItem.caption }}</span>
              <span v-if="items.length > 1" class="kd-lb-counter">{{ activeIdx + 1 }} / {{ items.length }}</span>
            </div>
            <div class="kd-lb-tools">
              <button type="button" class="kd-lb-chip kd-lb-desktop-only" @click="zoomBy(-0.25)">−</button>
              <button
                type="button"
                class="kd-lb-chip"
                :class="{ 'kd-lb-desktop-only': scale === 1 }"
                @click="resetView"
              >{{ Math.round(scale * 100) }}%</button>
              <button type="button" class="kd-lb-chip kd-lb-desktop-only" @click="zoomBy(0.25)">+</button>
              <button type="button" class="kd-lb-chip kd-lb-drawer-btn" :class="{ active: drawerOpen }" @click="drawerOpen = !drawerOpen">
                <span class="kd-lb-desktop-only">{{ drawerOpen ? '隐藏参数' : 'EXIF 参数' }}</span>
                <span class="kd-lb-mobile-only">{{ drawerOpen ? '收起参数' : '参数' }}</span>
              </button>
              <button type="button" class="kd-lb-chip kd-lb-desktop-only" @click="imgStore.closeLightbox()">关闭</button>
            </div>
          </div>

          <div
            class="kd-lb-canvas"
            @wheel="onWheel"
            @pointerdown="onPointerDown"
            @pointermove="onPointerMove"
            @pointerup="onPointerUp"
            @pointercancel="onPointerUp"
            @dblclick="scale > 1 ? resetView() : zoomBy(0.8)"
          >
            <button
              v-if="items.length > 1"
              type="button"
              class="kd-lb-nav kd-lb-prev"
              aria-label="上一版本"
              @click="step(-1)"
            >‹</button>
            <button
              v-if="items.length > 1"
              type="button"
              class="kd-lb-nav kd-lb-next"
              aria-label="下一版本"
              @click="step(1)"
            >›</button>

            <img
              :src="`/api/images/${encodeURIComponent(currentItem.id)}`"
              :alt="currentItem.caption || '插画原图'"
              class="kd-lb-img"
              :style="{ transform: `translate(${panX}px, ${panY}px) scale(${scale})` }"
              draggable="false"
            />
          </div>
        </div>

        <!-- 右侧摄影 EXIF 与原地改词/AI 改图抽屉 -->
        <aside v-if="drawerOpen" class="kd-lb-drawer">
          <div class="kd-lb-meta-grid">
            <div class="kd-lb-meta-cell">
              <span class="kd-lb-meta-k">尺寸</span>
              <span class="kd-lb-meta-v">{{ currentItem.width }}×{{ currentItem.height }}</span>
            </div>
            <div class="kd-lb-meta-cell">
              <span class="kd-lb-meta-k">种子</span>
              <span class="kd-lb-meta-v">{{ currentItem.seed }}</span>
            </div>
            <div class="kd-lb-meta-cell">
              <span class="kd-lb-meta-k">耗时</span>
              <span class="kd-lb-meta-v">{{ (currentItem.elapsed_ms / 1000).toFixed(1) }}s</span>
            </div>
            <div class="kd-lb-meta-cell">
              <span class="kd-lb-meta-k">模型</span>
              <span class="kd-lb-meta-v kd-ellipsis">{{ currentItem.model || '-' }}</span>
            </div>
          </div>

          <!-- Milestone B：AI 自然语言一键改图 -->
          <div class="kd-lb-block">
            <label class="kd-lb-label">AI 一键微调重绘（自然语言）</label>
            <div class="kd-lb-rewrite-row">
              <input
                v-model="aiInstruction"
                type="text"
                class="kd-lb-input"
                placeholder="例：头发改成银白、镜头拉近半身、加细雨"
                @keydown.enter.prevent="applyAiRewrite"
              />
              <button
                type="button"
                class="kd-lb-primary"
                :disabled="busyAction || !aiInstruction.trim()"
                @click="applyAiRewrite"
              >{{ busyAction ? '处理中…' : '改图' }}</button>
            </div>
          </div>

          <!-- 正/负向提示词原地编辑 -->
          <div class="kd-lb-block">
            <div class="kd-lb-label-row">
              <label class="kd-lb-label">正向提示词</label>
              <button type="button" class="kd-lb-link" @click="copyPrompt">复制</button>
            </div>
            <textarea v-model="editPrompt" class="kd-lb-textarea" rows="5"></textarea>
          </div>

          <div class="kd-lb-block">
            <label class="kd-lb-label">负向提示词</label>
            <textarea v-model="editNegative" class="kd-lb-textarea" rows="2"></textarea>
          </div>

          <div class="kd-lb-row">
            <select v-model="editAspect" class="kd-lb-select">
              <option value="2:3">竖图 2:3</option>
              <option value="3:4">竖图 3:4</option>
              <option value="1:1">方图 1:1</option>
              <option value="3:2">横图 3:2</option>
              <option value="16:9">宽屏 16:9</option>
              <option value="9:16">竖屏 9:16</option>
            </select>
            <label class="kd-lb-check">
              <input v-model="lockSeed" type="checkbox" />
              <span>锁定种子</span>
            </label>
          </div>

          <div class="kd-lb-actions">
            <button
              type="button"
              class="kd-lb-primary kd-lb-full"
              :disabled="busyAction"
              @click="applyPromptRegenerate"
            >{{ busyAction ? '重绘中…' : '用当前提示词重绘新版本' }}</button>
            <div class="kd-lb-sub-actions">
              <button type="button" class="kd-lb-btn" @click="launchInpaint">局部涂抹重绘</button>
              <button type="button" class="kd-lb-btn" :disabled="busyAction || imgStore.savingConfig" @click="addAsNaiReference">设为参考图</button>
              <button
                type="button"
                class="kd-lb-btn"
                :disabled="savingImage"
                @click="saveCurrentImage"
              >{{ savingImage ? '保存中…' : '下载原图' }}</button>
            </div>
          </div>
        </aside>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.kd-lb-backdrop {
  position: fixed;
  inset: 0;
  z-index: var(--z-resource-wide);
  background: color-mix(in srgb, var(--sv-ink) 78%, transparent);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-3);
}

.kd-lb-shell {
  width: min(1280px, 100%);
  height: min(860px, 100%);
  display: grid;
  grid-template-columns: 1fr 340px;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  overflow: hidden;
  box-shadow: var(--shadow-ctx);
}

.kd-lb-shell.drawer-collapsed {
  grid-template-columns: 1fr;
}

.kd-lb-stage {
  position: relative;
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: color-mix(in srgb, var(--sv-bg) 88%, var(--sv-ink));
  user-select: none;
}

.kd-lb-canvas {
  position: relative;
  flex: 1;
  min-height: 0;
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}

.kd-lb-topbar {
  position: absolute;
  top: var(--space-2-5);
  left: var(--space-3);
  right: var(--space-3);
  z-index: 4;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  pointer-events: none;
}

.kd-lb-back,
.kd-lb-mobile-only {
  display: none;
}

.kd-lb-title,
.kd-lb-tools {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  pointer-events: auto;
  min-width: 0;
}

.kd-lb-badge,
.kd-lb-counter,
.kd-lb-caption,
.kd-lb-chip {
  padding: var(--space-1) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: color-mix(in srgb, var(--sv-surface-elevated) 90%, transparent);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  white-space: nowrap;
  flex-shrink: 0;
}

.kd-lb-badge {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  flex-shrink: 1;
}

.kd-lb-caption {
  flex-shrink: 1;
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.kd-lb-chip {
  cursor: pointer;
}

.kd-lb-chip:hover {
  background: var(--sv-pink-light);
}

.kd-lb-drawer-btn.active {
  background: var(--sv-pink-deep);
  border-color: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}

.kd-lb-img {
  max-width: 92%;
  max-height: 86%;
  object-fit: contain;
  transition: transform var(--dur-fast) linear;
}

.kd-lb-nav {
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  z-index: 4;
  width: 40px;
  height: 56px;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: color-mix(in srgb, var(--sv-surface-elevated) 85%, transparent);
  color: var(--sv-ink);
  font-size: 1.4rem;
  cursor: pointer;
}

.kd-lb-prev { left: var(--space-3); }
.kd-lb-next { right: var(--space-3); }

.kd-lb-drawer {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  padding: var(--space-4);
  border-left: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
  overflow-y: auto;
}

.kd-lb-meta-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-2);
}

.kd-lb-meta-cell {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  padding: var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
}

.kd-lb-meta-k {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}

.kd-lb-meta-v {
  font: 500 var(--text-xs)/1.3 var(--font-mono);
  color: var(--sv-ink);
}

.kd-ellipsis {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.kd-lb-block {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}

.kd-lb-label-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.kd-lb-label {
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--sv-ink-soft);
}

.kd-lb-link {
  border: 0;
  background: transparent;
  color: var(--sv-pink-dark);
  font-size: var(--text-xs);
  cursor: pointer;
}

.kd-lb-rewrite-row,
.kd-lb-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}

.kd-lb-input,
.kd-lb-textarea,
.kd-lb-select {
  width: 100%;
  padding: var(--space-1-5) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-family: inherit;
}

.kd-lb-textarea {
  resize: vertical;
  line-height: 1.5;
}

.kd-lb-check {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  white-space: nowrap;
}

.kd-lb-actions {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  margin-top: auto;
}

.kd-lb-sub-actions {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: var(--space-1-5);
}

.kd-lb-primary {
  padding: var(--space-1-5) var(--space-3);
  border-radius: var(--radius);
  border: 0;
  background: var(--sv-pink-dark);
  color: var(--sv-white);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
  white-space: nowrap;
}

.kd-lb-primary:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.kd-lb-full {
  width: 100%;
  padding: var(--space-2) var(--space-3);
}

.kd-lb-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-1-5) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-2xs);
  text-decoration: none;
  cursor: pointer;
}

.kd-lb-btn:hover {
  background: var(--sv-pink-light);
}

@media (max-width: 860px) {
  .kd-lb-backdrop {
    padding: 0;
    height: 100dvh;
  }
  .kd-lb-shell {
    grid-template-columns: 1fr;
    grid-template-rows: 1fr auto;
    height: 100%;
    border: 0;
    border-radius: 0;
  }
  .kd-lb-topbar {
    position: static;
    width: 100%;
    padding: calc(var(--safe-top, var(--kd-safe-top, env(safe-area-inset-top, 0px))) + var(--space-2)) var(--space-3) var(--space-2);
    background: color-mix(in srgb, var(--sv-surface-elevated) 94%, transparent);
    border-bottom: var(--bw-thin) solid var(--sv-line);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    pointer-events: auto;
  }
  .kd-lb-desktop-only,
  .kd-lb-caption {
    display: none;
  }
  .kd-lb-back,
  .kd-lb-mobile-only {
    display: inline-flex;
    align-items: center;
  }
  .kd-lb-back {
    font-weight: 700;
    padding: var(--space-1-5) var(--space-2-5);
  }
  .kd-lb-drawer-btn {
    padding: var(--space-1-5) var(--space-2-5);
    font-weight: 600;
  }
  .kd-lb-img {
    max-width: 100%;
    max-height: 100%;
    padding: var(--space-2);
  }
  .kd-lb-shell.drawer-collapsed .kd-lb-canvas {
    padding-bottom: var(--safe-bottom, var(--kd-safe-bottom, env(safe-area-inset-bottom, 0px)));
  }
  .kd-lb-drawer {
    max-height: 52dvh;
    padding: var(--space-3) var(--space-3-5) calc(var(--space-5) + var(--safe-bottom, var(--kd-safe-bottom, env(safe-area-inset-bottom, 0px))));
    border-left: 0;
    border-top: var(--bw-thin) solid var(--sv-line);
  }
}
</style>
