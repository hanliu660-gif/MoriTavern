<script setup lang="ts">
// Milestone B：全会话艺术画廊（瀑布流陈列、一键跳回原楼层、隐私高斯模糊、导出纸质书页图文集）。
import { computed, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../../store';
import { useImageGenStore } from '../../stores/imageGen';
import {
  downloadIllustratedBookHtml,
  fetchImageGallery,
  type GalleryEntry,
} from '../../api/imageGen';
import { useDialogFocus } from '../../composables/useDialogFocus';
import { showToast } from '../../composables/useFeedback';

const appStore = useAppStore();
const imgStore = useImageGenStore();

const dialogEl = ref<HTMLElement | null>(null);
const close = (): void => {
  appStore.closeImageGallery();
};
useDialogFocus(dialogEl, close);

type ScopeTab = 'session' | 'character' | 'all';
const scope = ref<ScopeTab>('session');
const ratingFilter = ref<'all' | 'sfw' | 'nsfw'>('all');
const loading = ref(false);
const exporting = ref(false);
const entries = ref<GalleryEntry[]>([]);
const peekedIds = ref<Record<string, boolean>>({});

const activeSessionId = computed(() => appStore.currentSessionId || '');
const activeCharId = computed(() => appStore.currentCharacterId || '');

async function loadGallery(): Promise<void> {
  loading.value = true;
  try {
    const params: { session_id?: string; character_id?: string; rating?: string; limit: number } = {
      rating: ratingFilter.value,
      limit: 240,
    };
    if (scope.value === 'session' && activeSessionId.value) {
      params.session_id = activeSessionId.value;
    } else if (scope.value === 'character' && activeCharId.value) {
      params.character_id = activeCharId.value;
    }
    const res = await fetchImageGallery(params);
    entries.value = res.items;
  } catch (e: unknown) {
    showToast(`加载画廊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    loading.value = false;
  }
}

watch([scope, ratingFilter], () => {
  void loadGallery();
});

onMounted(() => {
  void imgStore.ensureLoaded();
  if (!activeSessionId.value) scope.value = 'all';
  void loadGallery();
});

function isCardBlurred(id: string): boolean {
  return imgStore.privacyBlur && !peekedIds.value[id];
}

function onCardClick(entry: GalleryEntry): void {
  if (isCardBlurred(entry.item.id)) {
    peekedIds.value = { ...peekedIds.value, [entry.item.id]: true };
    return;
  }
  if (entry.session_id === activeSessionId.value) {
    close();
    imgStore.openLightbox({
      sessionId: entry.session_id,
      messageId: entry.message_id,
      slotId: entry.slot_id,
      itemIndex: 0,
    });
  } else {
    void jumpToFloor(entry);
  }
}

async function jumpToFloor(entry: GalleryEntry): Promise<void> {
  close();
  if (entry.character_id && entry.character_id !== appStore.currentCharacterId) {
    await appStore.selectCharacter(entry.character_id);
  }
  if (entry.session_id && entry.session_id !== appStore.currentSessionId) {
    await appStore.switchSession(entry.session_id);
  }
  window.dispatchEvent(
    new CustomEvent('kedai:jump-message-floor', { detail: { messageId: entry.message_id } }),
  );
  showToast(`已定位至「${entry.session_title}」原楼层`, 'success');
}

async function exportBook(): Promise<void> {
  if (!activeSessionId.value) {
    showToast('请先进入一个会话再导出图文集', 'info');
    return;
  }
  exporting.value = true;
  try {
    const html = await downloadIllustratedBookHtml(activeSessionId.value);
    const blob = new Blob([html], { type: 'text/html;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `kedai-book-${activeSessionId.value.slice(0, 8)}.html`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    showToast('已导出纸质书页式图文纪念集', 'success');
  } catch (e: unknown) {
    showToast(`导出失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    exporting.value = false;
  }
}
</script>

<template>
  <div class="sv-modal-mask" @click.self="close">
    <div
      ref="dialogEl"
      class="sv-modal kd-gal-modal"
      role="dialog"
      aria-modal="true"
      aria-label="艺术画廊"
      tabindex="-1"
    >
      <header class="kd-gal-head">
        <div class="kd-gal-head-left">
          <h2 class="kd-gal-title">艺术画廊</h2>
          <span class="kd-gal-count">{{ entries.length }} 幅</span>
        </div>
        <div class="kd-gal-controls">
          <div class="kd-gal-pills" role="tablist">
            <button
              type="button"
              class="kd-gal-pill"
              :class="{ active: scope === 'session' }"
              :disabled="!activeSessionId"
              @click="scope = 'session'"
            >当前会话</button>
            <button
              type="button"
              class="kd-gal-pill"
              :class="{ active: scope === 'character' }"
              :disabled="!activeCharId"
              @click="scope = 'character'"
            >当前角色</button>
            <button
              type="button"
              class="kd-gal-pill"
              :class="{ active: scope === 'all' }"
              @click="scope = 'all'"
            >全部作品</button>
          </div>
          <select v-model="ratingFilter" class="kd-gal-select" aria-label="分级筛选">
            <option value="all">全部画面</option>
            <option value="sfw">仅 SFW</option>
            <option value="nsfw">仅 NSFW</option>
          </select>
          <button
            type="button"
            class="kd-gal-btn"
            :class="{ active: imgStore.privacyBlur }"
            @click="imgStore.togglePrivacyBlur()"
          >{{ imgStore.privacyBlur ? '隐私模糊：开' : '隐私模糊：关' }}</button>
          <button
            type="button"
            class="kd-gal-btn"
            :disabled="!activeSessionId || exporting"
            @click="exportBook"
          >{{ exporting ? '导出中…' : '导出图文集' }}</button>
          <button type="button" class="kd-gal-close" aria-label="关闭" @click="close">×</button>
        </div>
      </header>

      <div class="kd-gal-body">
        <div v-if="loading" class="kd-gal-empty">正在整理画廊作品…</div>
        <div v-else-if="entries.length === 0" class="kd-gal-empty">
          当前筛选下还没有生成过插画。可在聊天消息栏点击「配图」、划词配图或输入 <code>/img</code> 创作。
        </div>
        <div v-else class="kd-gal-grid">
          <article
            v-for="entry in entries"
            :key="`${entry.session_id}-${entry.message_id}-${entry.slot_id}-${entry.item.id}`"
            class="kd-gal-card"
            :class="{ 'is-blurred': isCardBlurred(entry.item.id) }"
          >
            <div class="kd-gal-thumb" @click="onCardClick(entry)">
              <img
                :src="`/api/images/${encodeURIComponent(entry.item.id)}`"
                :alt="entry.item.caption || entry.character_name"
                loading="lazy"
                decoding="async"
                class="kd-gal-img"
              />
              <span v-if="isCardBlurred(entry.item.id)" class="kd-gal-veil">点击预览</span>
            </div>
            <div class="kd-gal-foot">
              <div class="kd-gal-meta">
                <div class="kd-gal-cap">{{ entry.item.caption || '无题插画' }}</div>
                <div class="kd-gal-sub">{{ entry.character_name }} · {{ entry.session_title }}</div>
              </div>
              <button
                type="button"
                class="kd-gal-jump"
                title="定位回聊天原楼层"
                @click="jumpToFloor(entry)"
              >跳楼层</button>
            </div>
          </article>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.kd-gal-modal {
  width: min(1140px, 94vw);
  height: min(820px, 88vh);
  display: flex;
  flex-direction: column;
  padding: 0;
  overflow: hidden;
}

.kd-gal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding: var(--space-3) var(--space-4);
  border-bottom: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
}

.kd-gal-head-left,
.kd-gal-controls {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-2);
}

.kd-gal-title {
  margin: 0;
  font-size: var(--text-md);
  font-weight: 700;
  color: var(--sv-ink);
}

.kd-gal-count {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}

.kd-gal-pills {
  display: inline-flex;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  overflow: hidden;
}

.kd-gal-pill {
  border: 0;
  background: transparent;
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  padding: var(--space-1) var(--space-2-5);
  cursor: pointer;
}

.kd-gal-pill.active {
  background: var(--sv-pink-dark);
  color: var(--sv-white);
}

.kd-gal-select,
.kd-gal-btn {
  padding: var(--space-1) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  cursor: pointer;
}

.kd-gal-btn.active {
  border-color: var(--sv-pink-dark);
  background: var(--sv-pink-light);
}

.kd-gal-close {
  width: 32px;
  height: 32px;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: transparent;
  color: var(--sv-ink);
  font-size: 1.15rem;
  cursor: pointer;
}

.kd-gal-body {
  flex: 1;
  overflow-y: auto;
  padding: var(--space-4);
  background: var(--sv-bg);
}

.kd-gal-empty {
  padding: var(--space-5);
  text-align: center;
  color: var(--sv-ink-faint);
  font-size: var(--text-sm);
}

.kd-gal-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: var(--space-3);
}

.kd-gal-card {
  display: flex;
  flex-direction: column;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
  overflow: hidden;
  transition: transform var(--dur-slow) cubic-bezier(0.22, 1, 0.36, 1);
}

.kd-gal-card:hover {
  transform: translateY(-2px);
  box-shadow: var(--shadow-card);
}

.kd-gal-thumb {
  position: relative;
  aspect-ratio: 3 / 4;
  overflow: hidden;
  cursor: pointer;
  background: color-mix(in srgb, var(--sv-ink) 5%, var(--sv-bg));
}

.kd-gal-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
  transition: filter var(--dur-slow) ease;
}

.kd-gal-card.is-blurred .kd-gal-img {
  filter: blur(20px) saturate(0.7);
}

.kd-gal-veil {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: var(--text-xs);
  color: var(--sv-ink);
  background: color-mix(in srgb, var(--sv-bg) 35%, transparent);
}

.kd-gal-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-2);
  border-top: var(--bw-thin) solid var(--sv-line);
}

.kd-gal-meta {
  min-width: 0;
  flex: 1;
}

.kd-gal-cap {
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--sv-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.kd-gal-sub {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.kd-gal-jump {
  flex-shrink: 0;
  padding: var(--space-1) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-2xs);
  cursor: pointer;
}

.kd-gal-jump:hover {
  background: var(--sv-pink-light);
}
</style>
