<script setup lang="ts">
// 楼层插画卡：深度适配六大主题世界画框美学，严格按 swipe_index 隔离分支，
// 生图期按目标画幅锁死 aspect-ratio 实现零跳动流光骨架（CLS = 0）。
import { computed, ref } from 'vue';
import type { GeneratedImageSlot } from '../../api/imageGen';
import { useImageGenStore, type ActiveImageJob } from '../../stores/imageGen';
import { cssAspectRatio } from '../../utils/imageTags';
import { askConfirm, showToast } from '../../composables/useFeedback';
import { reportExportSuccess } from '../../composables/useExportFeedback';
import { saveImageFromUrl } from '../../exportFile';

const props = defineProps<{
  sessionId: string;
  messageId: number;
  slots: GeneratedImageSlot[];
  swipeIndex: number;
}>();

const imgStore = useImageGenStore();
const unblurredSlots = ref<Record<string, boolean>>({});

const visibleSlots = computed(() =>
  props.slots.filter((s) => (s.swipe_index ?? 0) === props.swipeIndex && s.items.length > 0),
);

const activeJobs = computed<ActiveImageJob[]>(() => imgStore.jobsForMessage(props.messageId));

function activeItemOf(slot: GeneratedImageSlot) {
  const idx = Math.min(Math.max(0, slot.active_index ?? 0), slot.items.length - 1);
  return slot.items[idx] ?? slot.items[slot.items.length - 1];
}

function isBlurred(slotId: string): boolean {
  return imgStore.privacyBlur && !unblurredSlots.value[slotId];
}

function onImageClick(slot: GeneratedImageSlot): void {
  if (isBlurred(slot.slot_id)) {
    unblurredSlots.value = { ...unblurredSlots.value, [slot.slot_id]: true };
    return;
  }
  imgStore.openLightbox({
    sessionId: props.sessionId,
    messageId: props.messageId,
    slotId: slot.slot_id,
    itemIndex: slot.active_index ?? 0,
  });
}

function stepVersion(slot: GeneratedImageSlot, delta: number): void {
  if (slot.items.length <= 1) return;
  const next = (slot.active_index + delta + slot.items.length) % slot.items.length;
  void imgStore.mutateSlot(props.sessionId, props.messageId, slot.slot_id, 'select', next);
}

function reroll(slot: GeneratedImageSlot): void {
  const item = activeItemOf(slot);
  if (!item) return;
  void imgStore.generateForMessage({
    sessionId: props.sessionId,
    messageId: props.messageId,
    slotId: slot.slot_id,
    swipeIndex: props.swipeIndex,
    anchorText: slot.anchor_text,
    promptOverride: item.prompt,
    negativeOverride: item.negative_prompt,
    captionOverride: item.caption,
    aspectOverride: item.aspect,
    styleIdOverride: 'style-none',
  });
}

async function saveSlotImage(slot: GeneratedImageSlot): Promise<void> {
  const item = activeItemOf(slot);
  if (!item) return;
  try {
    const res = await saveImageFromUrl(
      `/api/images/${encodeURIComponent(item.id)}`,
      `kedai-${item.id}`,
    );
    if (!res.saved) return;
    reportExportSuccess(res, '已保存插画原图');
  } catch (e: unknown) {
    showToast(`保存图片失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function removeCurrent(slot: GeneratedImageSlot): Promise<void> {
  const multi = slot.items.length > 1;
  const ok = await askConfirm({
    title: multi ? '删除当前版本' : '删除此插画',
    message: multi
      ? `将移除当前展示的版本（其余 ${slot.items.length - 1} 个版本保留）。`
      : '确认从本条消息中移除这幅插画？',
    confirmText: '删除',
    cancelText: '取消',
    danger: true,
  });
  if (!ok) return;
  void imgStore.mutateSlot(
    props.sessionId,
    props.messageId,
    slot.slot_id,
    multi ? 'delete_item' : 'delete_slot',
    slot.active_index,
  );
}

function phaseLabel(phase: ActiveImageJob['phase']): string {
  switch (phase) {
    case 'directing':
      return '析词构图中…';
    case 'saving':
      return '正在落盘…';
    default:
      return '绘图中…';
  }
}

function showCaption(): boolean {
  return imgStore.config?.display.show_caption ?? true;
}
</script>

<template>
  <div v-if="visibleSlots.length > 0 || activeJobs.length > 0" class="kd-illust-strip">
    <!-- 已成图槽位 -->
    <figure
      v-for="(slot, sIdx) in visibleSlots"
      :key="slot.slot_id"
      class="kd-illust-frame"
      :class="{ 'is-blurred': isBlurred(slot.slot_id) }"
    >
      <div
        class="kd-illust-stage"
        :style="{ aspectRatio: cssAspectRatio(activeItemOf(slot)?.aspect) }"
        @click="onImageClick(slot)"
      >
        <span class="kd-illust-index">FIG.{{ String(sIdx + 1).padStart(2, '0') }}</span>
        <img
          :src="`/api/images/${encodeURIComponent(activeItemOf(slot).id)}`"
          :alt="activeItemOf(slot).caption || '插画'"
          loading="lazy"
          decoding="async"
          class="kd-illust-img"
        />

        <!-- 隐私模糊覆盖提示 -->
        <div v-if="isBlurred(slot.slot_id)" class="kd-illust-privacy-veil">
          <span class="kd-illust-privacy-pill">隐私保护 · 点击查看</span>
        </div>

        <!-- 悬浮胶片控制胶囊（静置零遮挡，悬停/聚焦浮现） -->
        <div class="kd-illust-bar" @click.stop>
          <div v-if="slot.items.length > 1" class="kd-illust-ver">
            <button
              type="button"
              class="kd-illust-btn"
              title="上一版本"
              aria-label="上一版本"
              @click="stepVersion(slot, -1)"
            >‹</button>
            <span class="kd-illust-ver-num">{{ slot.active_index + 1 }} / {{ slot.items.length }}</span>
            <button
              type="button"
              class="kd-illust-btn"
              title="下一版本"
              aria-label="下一版本"
              @click="stepVersion(slot, 1)"
            >›</button>
          </div>
          <div class="kd-illust-ops">
            <button
              type="button"
              class="kd-illust-btn"
              title="换随机种子重绘"
              @click="reroll(slot)"
            >重绘</button>
            <button
              type="button"
              class="kd-illust-btn"
              title="全屏灯箱与改词"
              @click="onImageClick(slot)"
            >详情</button>
            <button
              type="button"
              class="kd-illust-btn"
              title="保存原图"
              @click="saveSlotImage(slot)"
            >保存</button>
            <button
              type="button"
              class="kd-illust-btn is-danger"
              title="删除此图"
              @click="removeCurrent(slot)"
            >删</button>
          </div>
        </div>
      </div>

      <figcaption v-if="showCaption() && activeItemOf(slot)?.caption" class="kd-illust-cap">
        <span class="kd-illust-cap-no">Fig. {{ String(sIdx + 1).padStart(2, '0') }}</span>
        <span class="kd-illust-cap-dot">·</span>
        <span class="kd-illust-cap-text">{{ activeItemOf(slot).caption }}</span>
      </figcaption>
    </figure>

    <!-- 进行中任务：零跳动锁比流光骨架 -->
    <div
      v-for="job in activeJobs"
      :key="job.jobId"
      class="kd-illust-frame kd-illust-skeleton"
    >
      <div class="kd-illust-stage kd-skel-stage" :style="{ aspectRatio: cssAspectRatio(job.aspect) }">
        <div class="kd-skel-shimmer" aria-hidden="true"></div>
        <div class="kd-skel-hud">
          <span class="kd-skel-dot" aria-hidden="true"></span>
          <span class="kd-skel-text">{{ phaseLabel(job.phase) }}</span>
          <button
            type="button"
            class="kd-skel-cancel"
            @click="imgStore.cancelJob(job.jobId)"
          >取消</button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.kd-illust-strip {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
  margin-top: var(--space-3);
  margin-bottom: var(--space-1);
}

.kd-illust-frame {
  margin: 0;
  width: min(100%, 340px);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
  overflow: hidden;
  transition: transform var(--dur-slow) cubic-bezier(0.22, 1, 0.36, 1), box-shadow var(--dur-slow) ease;
}

.kd-illust-frame:hover {
  transform: translateY(-2px);
  box-shadow: var(--shadow-card);
}

.kd-illust-stage {
  position: relative;
  width: 100%;
  overflow: hidden;
  cursor: zoom-in;
  background: color-mix(in srgb, var(--sv-ink) 5%, var(--sv-surface-elevated));
}

.kd-illust-img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
  transition: transform var(--dur-slower) cubic-bezier(0.22, 1, 0.36, 1), filter var(--dur-slow) ease;
}

.kd-illust-frame:hover .kd-illust-img {
  transform: scale(1.015);
}

.kd-illust-frame.is-blurred .kd-illust-img {
  filter: blur(22px) saturate(0.75);
  transform: scale(1.08);
}

.kd-illust-privacy-veil {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  background: color-mix(in srgb, var(--sv-bg) 28%, transparent);
}

.kd-illust-privacy-pill {
  padding: var(--space-1-5) var(--space-3);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: color-mix(in srgb, var(--sv-surface-elevated) 86%, transparent);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  letter-spacing: 0.04em;
}

/* 左上角编号标：默认隐藏，至上构成 (proun) 专属呈现 */
.kd-illust-index {
  display: none;
  position: absolute;
  top: var(--space-2);
  left: var(--space-2);
  z-index: 2;
  padding: var(--space-1) var(--space-1-5);
  background: var(--sv-ink);
  color: var(--sv-white);
  font: 600 var(--text-2xs)/1.2 var(--font-mono);
  letter-spacing: 0.08em;
}

/* 悬浮胶片控制胶囊 */
.kd-illust-bar {
  position: absolute;
  left: var(--space-2);
  right: var(--space-2);
  bottom: var(--space-2);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-1-5);
  padding: var(--space-1) var(--space-1-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid color-mix(in srgb, var(--sv-line-strong) 70%, transparent);
  background: color-mix(in srgb, var(--sv-surface-elevated) 88%, transparent);
  opacity: 0;
  transform: translateY(4px);
  transition: opacity var(--dur-normal) ease, transform var(--dur-slow) cubic-bezier(0.22, 1, 0.36, 1);
  z-index: 3;
}

.kd-illust-frame:hover .kd-illust-bar,
.kd-illust-frame:focus-within .kd-illust-bar {
  opacity: 1;
  transform: translateY(0);
}

.kd-illust-ver,
.kd-illust-ops {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
}

.kd-illust-ver-num {
  font: 500 var(--text-2xs)/1 var(--font-mono);
  color: var(--sv-ink-soft);
  padding: 0 var(--space-1);
}

.kd-illust-btn {
  border: 0;
  background: transparent;
  color: var(--sv-ink);
  font-size: var(--text-2xs);
  line-height: 1;
  padding: var(--space-1) var(--space-1-5);
  border-radius: var(--radius);
  cursor: pointer;
  text-decoration: none;
  transition: background var(--dur-normal) ease, color var(--dur-normal) ease;
}

.kd-illust-btn:hover {
  background: color-mix(in srgb, var(--sv-ink) 10%, transparent);
}

.kd-illust-btn.is-danger {
  color: var(--sv-red);
}

.kd-illust-cap {
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  padding: var(--space-1-5) var(--space-2-5);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  border-top: var(--bw-thin) solid var(--sv-line);
}

.kd-illust-cap-no {
  font-family: var(--font-mono);
  font-size: var(--text-2xs);
  opacity: 0.72;
}

.kd-illust-cap-text {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 零跳动流光骨架 */
.kd-skel-stage {
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
}

.kd-skel-shimmer {
  position: absolute;
  inset: 0;
  background: linear-gradient(
    110deg,
    transparent 20%,
    color-mix(in srgb, var(--sv-pink-dark) 12%, transparent) 50%,
    transparent 80%
  );
  transform: translateX(-100%);
  animation: kd-img-shimmer var(--dur-pulse-slow) ease-in-out infinite;
}

@keyframes kd-img-shimmer {
  to { transform: translateX(100%); }
}

.kd-skel-hud {
  position: relative;
  z-index: 2;
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  padding: var(--space-1-5) var(--space-3);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: color-mix(in srgb, var(--sv-surface-elevated) 92%, transparent);
  color: var(--sv-ink);
  font-size: var(--text-xs);
}

.kd-skel-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  background: var(--sv-pink-dark);
  animation: kd-img-pulse var(--dur-pulse) ease-in-out infinite;
}

@keyframes kd-img-pulse {
  0%, 100% { opacity: 0.35; transform: scale(0.85); }
  50% { opacity: 1; transform: scale(1.15); }
}

.kd-skel-cancel {
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: transparent;
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  padding: var(--space-1) var(--space-1-5);
  border-radius: var(--radius);
  cursor: pointer;
}

.kd-skel-cancel:hover {
  color: var(--sv-red);
  border-color: var(--sv-red);
}

/* ===== 六大主题世界专属画框美学（html[data-palette] 保证高于 scoped 单类权重） ===== */
/* 1. 纸质书页：精装手工铜版插页（衬线斜体图注 + 细双线镶框） */
:global(html[data-palette="book"] .kd-illust-frame) {
  padding: var(--space-2);
  border: var(--bw-thin) solid var(--sv-line-strong);
  border-radius: 2px;
  background: var(--sv-surface-elevated);
  box-shadow: var(--shadow-card);
}
:global(html[data-palette="book"] .kd-illust-stage) {
  border: var(--bw-thin) solid var(--sv-line);
}
:global(html[data-palette="book"] .kd-illust-cap) {
  justify-content: center;
  border-top: 0;
  padding: var(--space-2) var(--space-1) var(--space-1);
  font-family: var(--font-reading-body);
  font-style: italic;
}

/* 2. 至上构成：0px 美术馆锐利展板 + 左上编号标 + 朱红细顶线 */
:global(html[data-palette="proun"] .kd-illust-frame) {
  border-radius: 0;
  border: var(--bw-thin) solid var(--sv-ink);
  border-top: 3px solid var(--sv-red);
}
:global(html[data-palette="proun"] .kd-illust-index) {
  display: inline-block;
}
:global(html[data-palette="proun"] .kd-illust-bar) {
  border-radius: 0;
}

/* 3. 教堂彩窗：暗金细双线镶框 + 柔和内晕影 */
:global(html[data-palette="cathedral"] .kd-illust-frame) {
  padding: var(--space-1);
  border: var(--bw-thin) solid var(--sv-line-strong);
  box-shadow: inset 0 0 0 1px var(--sv-line);
}
:global(html[data-palette="cathedral"] .kd-illust-cap) {
  font-family: var(--font-reading-title);
  letter-spacing: 0.03em;
}

/* 4. 软陶拟态：零硬边、柔光凸起实体相框 */
:global(html[data-palette="clay"] .kd-illust-frame) {
  border: 0;
  padding: var(--space-1-5);
  box-shadow: var(--shadow-card);
}
:global(html[data-palette="clay"] .kd-illust-stage) {
  border-radius: calc(var(--radius) - 2px);
}
:global(html[data-palette="clay"] .kd-illust-cap) {
  border-top: 0;
}

/* 5. 极简纯境：无多余装饰，画面纯粹隐入纯纸 / OLED 纯黑 */
:global(html[data-palette="zen"] .kd-illust-frame) {
  border-color: transparent;
  background: transparent;
}
:global(html[data-palette="zen"] .kd-illust-cap) {
  border-top: 0;
  padding-inline: 0;
}

/* 降动效档位 */
:global(html[data-motion="reduced"] .kd-illust-frame),
:global(html[data-motion="reduced"] .kd-illust-img),
:global(html[data-motion="reduced"] .kd-skel-shimmer),
:global(html[data-motion="reduced"] .kd-skel-dot) {
  animation: none;
  transition: none;
}

/* 触屏设备始终展示轻量化控制条（无 hover 状态） */
@media (max-width: 767px) {
  .kd-illust-frame {
    width: 100%;
  }
  .kd-illust-bar {
    opacity: 1;
    transform: none;
  }
}
</style>
