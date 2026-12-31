<script setup lang="ts">
// Milestone C：纯原生 HTML5 双层 Canvas 局部涂抹重绘（Inpaint）画板（零第三方库）。
// 底层展示原图，上层绘制半透明红色蒙版；提交时合成为标准白底黑背（重绘区纯白、保留区纯黑）PNG。
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useImageGenStore } from '../../stores/imageGen';
import { showToast } from '../../composables/useFeedback';

const imgStore = useImageGenStore();
const target = computed(() => imgStore.inpaintTarget);

const baseCanvas = ref<HTMLCanvasElement | null>(null);
const maskCanvas = ref<HTMLCanvasElement | null>(null);

const brushSize = ref(34);
const erasing = ref(false);
const denoise = ref(0.65);
const prompt = ref('');
const negativePrompt = ref('');
const busy = ref(false);
const hasStroke = ref(false);

let drawing = false;
let imgNaturalW = 512;
let imgNaturalH = 512;
const undoStack: ImageData[] = [];

watch(
  target,
  async (t) => {
    if (!t) return;
    prompt.value = t.item.prompt || '';
    negativePrompt.value = t.item.negative_prompt || '';
    hasStroke.value = false;
    undoStack.length = 0;
    await nextTick();
    loadSourceImage(`/api/images/${encodeURIComponent(t.item.id)}`);
  },
  { immediate: true },
);

function loadSourceImage(src: string): void {
  const img = new Image();
  img.crossOrigin = 'anonymous';
  img.onload = () => {
    imgNaturalW = img.naturalWidth || 512;
    imgNaturalH = img.naturalHeight || 512;
    const base = baseCanvas.value;
    const mask = maskCanvas.value;
    if (!base || !mask) return;
    base.width = imgNaturalW;
    base.height = imgNaturalH;
    mask.width = imgNaturalW;
    mask.height = imgNaturalH;
    const bctx = base.getContext('2d');
    const mctx = mask.getContext('2d');
    if (bctx) bctx.drawImage(img, 0, 0, imgNaturalW, imgNaturalH);
    if (mctx) mctx.clearRect(0, 0, imgNaturalW, imgNaturalH);
  };
  img.src = src;
}

function pointerPos(e: PointerEvent): { x: number; y: number } {
  const canvas = maskCanvas.value!;
  const rect = canvas.getBoundingClientRect();
  return {
    x: ((e.clientX - rect.left) / rect.width) * canvas.width,
    y: ((e.clientY - rect.top) / rect.height) * canvas.height,
  };
}

function pushUndo(): void {
  const ctx = maskCanvas.value?.getContext('2d');
  if (!ctx || !maskCanvas.value) return;
  if (undoStack.length >= 20) undoStack.shift();
  undoStack.push(ctx.getImageData(0, 0, maskCanvas.value.width, maskCanvas.value.height));
}

function onDown(e: PointerEvent): void {
  const canvas = maskCanvas.value;
  if (!canvas) return;
  canvas.setPointerCapture(e.pointerId);
  pushUndo();
  drawing = true;
  drawDot(e);
}

function onMove(e: PointerEvent): void {
  if (!drawing) return;
  drawDot(e);
}

function onUp(): void {
  drawing = false;
}

function drawDot(e: PointerEvent): void {
  const ctx = maskCanvas.value?.getContext('2d');
  if (!ctx) return;
  const { x, y } = pointerPos(e);
  ctx.save();
  ctx.globalCompositeOperation = erasing.value ? 'destination-out' : 'source-over';
  ctx.fillStyle = 'rgba(225, 58, 92, 0.72)';
  ctx.beginPath();
  ctx.arc(x, y, brushSize.value, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
  hasStroke.value = true;
}

function undo(): void {
  const ctx = maskCanvas.value?.getContext('2d');
  const prev = undoStack.pop();
  if (ctx && prev) ctx.putImageData(prev, 0, 0);
}

function clearMask(): void {
  const canvas = maskCanvas.value;
  const ctx = canvas?.getContext('2d');
  if (!canvas || !ctx) return;
  pushUndo();
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  hasStroke.value = false;
}

function exportBinaryMaskDataUrl(): string {
  const mask = maskCanvas.value;
  if (!mask) return '';
  const out = document.createElement('canvas');
  out.width = mask.width;
  out.height = mask.height;
  const octx = out.getContext('2d');
  const mctx = mask.getContext('2d');
  if (!octx || !mctx) return '';
  // 背景纯黑（保留区域），涂抹像素转纯白（重绘区域）
  octx.fillStyle = '#000000';
  octx.fillRect(0, 0, out.width, out.height);
  const srcData = mctx.getImageData(0, 0, mask.width, mask.height);
  const dstData = octx.getImageData(0, 0, out.width, out.height);
  for (let i = 0; i < srcData.data.length; i += 4) {
    if (srcData.data[i + 3] > 20) {
      dstData.data[i] = 255;
      dstData.data[i + 1] = 255;
      dstData.data[i + 2] = 255;
      dstData.data[i + 3] = 255;
    }
  }
  octx.putImageData(dstData, 0, 0);
  return out.toDataURL('image/png');
}

async function submitInpaint(): Promise<void> {
  const t = target.value;
  if (!t || !hasStroke.value) {
    showToast('请先用画笔涂抹需要重绘的区域', 'info');
    return;
  }
  busy.value = true;
  try {
    const maskBase64 = exportBinaryMaskDataUrl();
    const res = await imgStore.runInpaint({
      sessionId: t.sessionId,
      messageId: t.messageId,
      slotId: t.slotId,
      sourceImageId: t.item.id,
      maskBase64,
      prompt: prompt.value.trim(),
      negativePrompt: negativePrompt.value.trim(),
      denoisingStrength: denoise.value,
    });
    if (res) imgStore.closeInpaint();
  } finally {
    busy.value = false;
  }
}

function onKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape' && target.value) imgStore.closeInpaint();
}

onMounted(() => window.addEventListener('keydown', onKeydown));
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown));
</script>

<template>
  <Teleport to="body">
    <div
      v-if="target"
      class="kd-inp-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="局部涂抹重绘"
      @click.self="imgStore.closeInpaint()"
    >
      <div class="kd-inp-shell">
        <header class="kd-inp-head">
          <strong>局部涂抹重绘（Inpaint · SD WebUI / ComfyUI）</strong>
          <div class="kd-inp-head-tools">
            <label class="kd-inp-slider">
              <span>笔刷 {{ brushSize }}px</span>
              <input v-model.number="brushSize" type="range" min="8" max="120" />
            </label>
            <button type="button" class="kd-inp-btn" :class="{ active: !erasing }" @click="erasing = false">画笔</button>
            <button type="button" class="kd-inp-btn" :class="{ active: erasing }" @click="erasing = true">橡皮</button>
            <button type="button" class="kd-inp-btn" @click="undo">撤销</button>
            <button type="button" class="kd-inp-btn" @click="clearMask">清空</button>
            <button type="button" class="kd-inp-btn" @click="imgStore.closeInpaint()">关闭</button>
          </div>
        </header>

        <div class="kd-inp-body">
          <div class="kd-inp-canvas-wrap">
            <canvas ref="baseCanvas" class="kd-inp-canvas"></canvas>
            <canvas
              ref="maskCanvas"
              class="kd-inp-canvas kd-inp-mask"
              @pointerdown="onDown"
              @pointermove="onMove"
              @pointerup="onUp"
              @pointercancel="onUp"
            ></canvas>
          </div>
          <aside class="kd-inp-side">
            <label class="kd-inp-label">重绘正向提示词</label>
            <textarea v-model="prompt" rows="5" class="kd-inp-textarea"></textarea>

            <label class="kd-inp-label">负向提示词</label>
            <textarea v-model="negativePrompt" rows="2" class="kd-inp-textarea"></textarea>

            <label class="kd-inp-label">去噪强度（Denoise）：{{ denoise.toFixed(2) }}</label>
            <input v-model.number="denoise" type="range" min="0.15" max="0.95" step="0.05" />

            <p class="kd-inp-tip">涂抹红色覆盖区将被重绘，未涂抹区保持原貌；结果会追加为当前槽位新版本。</p>
            <button
              type="button"
              class="kd-inp-submit"
              :disabled="busy || !hasStroke"
              @click="submitInpaint"
            >{{ busy ? '局部重绘中…' : '局部重绘并生成新版本' }}</button>
          </aside>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.kd-inp-backdrop {
  position: fixed;
  inset: 0;
  z-index: var(--z-resource-wide);
  background: color-mix(in srgb, var(--sv-ink) 78%, transparent);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-3);
}

.kd-inp-shell {
  width: min(1160px, 100%);
  height: min(820px, 100%);
  display: flex;
  flex-direction: column;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  overflow: hidden;
}

.kd-inp-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-4);
  border-bottom: var(--bw-thin) solid var(--sv-line);
  font-size: var(--text-sm);
  color: var(--sv-ink);
}

.kd-inp-head-tools {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}

.kd-inp-slider {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
}

.kd-inp-btn {
  padding: var(--space-1) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  cursor: pointer;
}

.kd-inp-btn.active {
  background: var(--sv-pink-dark);
  color: var(--sv-white);
  border-color: var(--sv-pink-dark);
}

.kd-inp-body {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 1fr 310px;
}

.kd-inp-canvas-wrap {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  background: color-mix(in srgb, var(--sv-bg) 85%, var(--sv-ink));
  overflow: hidden;
  padding: var(--space-3);
}

.kd-inp-canvas {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  display: block;
}

.kd-inp-mask {
  position: absolute;
  cursor: crosshair;
  touch-action: none;
}

.kd-inp-side {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-4);
  border-left: var(--bw-thin) solid var(--sv-line);
  overflow-y: auto;
}

.kd-inp-label {
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--sv-ink-soft);
}

.kd-inp-textarea {
  width: 100%;
  padding: var(--space-1-5) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-family: inherit;
}

.kd-inp-tip {
  margin: 0;
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
  line-height: 1.5;
}

.kd-inp-submit {
  margin-top: auto;
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius);
  border: 0;
  background: var(--sv-pink-dark);
  color: var(--sv-white);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
}

.kd-inp-submit:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

@media (max-width: 820px) {
  .kd-inp-backdrop {
    padding: 0;
    height: 100dvh;
  }
  .kd-inp-shell {
    height: 100%;
    border: 0;
    border-radius: 0;
  }
  .kd-inp-head {
    padding: calc(var(--safe-top, var(--kd-safe-top, env(safe-area-inset-top, 0px))) + var(--space-2)) var(--space-3) var(--space-2);
  }
  .kd-inp-body {
    grid-template-columns: 1fr;
    grid-template-rows: 1fr auto;
  }
  .kd-inp-side {
    max-height: 44dvh;
    padding: var(--space-3) var(--space-3-5) calc(var(--space-5) + var(--safe-bottom, var(--kd-safe-bottom, env(safe-area-inset-bottom, 0px))));
    border-left: 0;
    border-top: var(--bw-thin) solid var(--sv-line);
  }
}
</style>
