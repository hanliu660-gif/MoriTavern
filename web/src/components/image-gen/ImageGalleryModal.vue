<script setup lang="ts">
import ToolWindowHead from '../reader/ToolWindowHead.vue';
import { useReaderMode } from '../reader/readerMode';
// Milestone B：全会话艺术画廊（瀑布流陈列、一键跳回原楼层、隐私高斯模糊、导出纸质书页图文集）。
import { computed, nextTick, onBeforeMount, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../../store';
import { useImageGenStore } from '../../stores/imageGen';
import {
  downloadIllustratedBookHtml,
  fetchImageGallery,
  type GalleryEntry,
  type ImageGalleryQuery,
} from '../../api/imageGen';
import { useDialogFocus } from '../../composables/useDialogFocus';
import { showToast } from '../../composables/useFeedback';
import { reportExportSuccess } from '../../composables/useExportFeedback';
import { saveHtmlFile } from '../../exportFile';

const appStore = useAppStore();
const imgStore = useImageGenStore();

const dialogEl = ref<HTMLElement | null>(null);
const jumping = ref(false);
let leftGallery = false;
const close = (): void => {
  leftGallery = true;
  appStore.closeImageGallery();
};
useDialogFocus(dialogEl, close);

type ScopeTab = 'session' | 'character' | 'all' | 'history';
const scope = ref<ScopeTab>(appStore.currentSessionId ? 'session' : 'all');
const ratingFilter = ref<'all' | 'sfw' | 'nsfw'>('all');
const loading = ref(false);
const loadFailed = ref(false);
const exporting = ref(false);
const entries = ref<GalleryEntry[]>([]);
const peekedIds = ref<Record<string, boolean>>({});
const previewImageId = ref<string | null>(null);
const body = ref<HTMLElement | null>(null);

const activeSessionId = computed(() => appStore.currentSessionId || '');
const activeCharId = computed(() => appStore.currentCharacterId || '');
const history = computed(() => scope.value === 'history');
const historyPage = ref(1);
const historyPageSize = 48;
const historyTotal = ref(0);
const lastPage = computed(() => Math.max(1, Math.ceil(historyTotal.value / historyPageSize)));
let requestNumber = 0;

function setScope(next: ScopeTab): void {
  if (scope.value === next) return;
  scope.value = next;
  historyPage.value = 1;
}

const query = computed<ImageGalleryQuery | null>(() => {
  if (history.value) {
    return { local_history: true, offset: (historyPage.value - 1) * historyPageSize, limit: historyPageSize };
  }
  const params: ImageGalleryQuery = { rating: ratingFilter.value, limit: 240 };
  if (scope.value === 'session') {
    if (!activeSessionId.value) return null;
    params.session_id = activeSessionId.value;
  } else if (scope.value === 'character') {
    if (!activeCharId.value) return null;
    params.character_id = activeCharId.value;
  }
  return params;
});

async function loadGallery(): Promise<void> {
  const request = ++requestNumber;
  const params = query.value;
  const current = () => request === requestNumber && !leftGallery && query.value === params;
  entries.value = [];
  peekedIds.value = {};
  previewImageId.value = null;
  historyTotal.value = 0;
  loadFailed.value = false;
  if (body.value) body.value.scrollTop = 0;
  loading.value = !!params;
  if (!params) return;
  try {
    const res = await fetchImageGallery(params);
    if (!current()) return;
    if (params.local_history) {
      historyTotal.value = res.total;
      if (historyPage.value > lastPage.value) {
        historyPage.value = lastPage.value;
        return;
      }
    }
    entries.value = res.items;
  } catch {
    if (current()) loadFailed.value = true;
  } finally {
    if (current()) loading.value = false;
  }
}

watch(query, () => { void loadGallery(); });
watch(() => imgStore.privacyBlur, () => {
  peekedIds.value = {};
  previewImageId.value = null;
});

function onAndroidBack(e: Event): void {
  if (!previewImageId.value) return;
  e.preventDefault();
  previewImageId.value = null;
}

onBeforeMount(() => {
  void imgStore.ensureLoaded();
  void loadGallery();
});
onMounted(() => {
  window.addEventListener('kedai:back', onAndroidBack);
});

onBeforeUnmount(() => {
  leftGallery = true;
  window.removeEventListener('kedai:back', onAndroidBack);
});

function isCardBlurred(id: string): boolean {
  return imgStore.privacyBlur && !peekedIds.value[id];
}

function onCardClick(entry: GalleryEntry): void {
  if (isCardBlurred(entry.item.id)) {
    peekedIds.value = { ...peekedIds.value, [entry.item.id]: true };
    return;
  }
  if (history.value || !entry.message_id || !entry.session_id) {
    previewImageId.value = entry.item.id;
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
  if (jumping.value || appStore.generating || appStore.loadingHistory) return;
  const { character_id: characterId, session_id: sessionId, message_id: messageId } = entry;
  if (!characterId || !sessionId || !messageId) return;
  jumping.value = true;
  try {
    const sameCharacter = characterId === appStore.currentCharacterId;
    const sameSession = sessionId === appStore.currentSessionId;
    if (!sameCharacter || appStore.chatLoadFailure === 'sessions') {
      // 角色和会话是同一个选择。不能在切卡完成后再向当前角色切一次会话。
      await appStore.selectCharacter(characterId, { sessionId });
    } else if (!sameSession) {
      await appStore.switchSession(sessionId);
    } else if (appStore.chatLoadFailure) {
      await appStore.retryDataLoad();
    }
    const revision = appStore.chatRevision;
    const matches = () => appStore.chatRevision === revision && appStore.currentCharacterId === characterId &&
      appStore.currentSessionId === sessionId && !appStore.chatUnavailable;
    if (leftGallery || !matches()) return;
    if (!appStore.messages.some(m => m.id === messageId)) {
      showToast('未找到插画对应的原消息，请刷新画廊后重试。', 'info');
      return;
    }
    appStore.cancelSettingsReturn();
    window.dispatchEvent(new CustomEvent('kedai:settings-navigate', { detail: { close: true } }));
    close();
    await nextTick();
    if (!matches()) return;
    window.dispatchEvent(new CustomEvent('kedai:jump-message-floor', {
      detail: { characterId, sessionId, messageId, revision },
    }));
  } catch {
    showToast('无法打开原会话，请刷新画廊后重试。', 'error');
  } finally {
    jumping.value = false;
  }
}

async function exportBook(): Promise<void> {
  if (!activeSessionId.value) {
    showToast('请先进入一个会话再导出图文集', 'info');
    return;
  }
  const sessionId = activeSessionId.value;
  exporting.value = true;
  try {
    const html = await downloadIllustratedBookHtml(sessionId);
    const res = await saveHtmlFile(`MoriTavern-book-${sessionId.slice(0, 8)}.html`, html);
    if (!res.saved) return;
    reportExportSuccess(res, '已导出纸质书页式图文纪念集');
  } catch (e: unknown) {
    showToast(`导出失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    exporting.value = false;
  }
}

const reading = useReaderMode();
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
      <ToolWindowHead v-if="reading" title="画廊" icon="images" @close="close" />
      <header class="kd-gal-head">
        <div class="kd-gal-head-left">
          <h2 v-if="!reading" class="kd-gal-title">艺术画廊</h2>
          <span class="kd-gal-count" role="status">{{ loading ? '加载中…' : loadFailed ? '加载失败' : (history ? historyTotal : entries.length) + ' 幅' }}</span>
        </div>
        <div class="kd-gal-controls">
          <div class="kd-gal-pills" role="group" aria-label="作品范围">
            <button
              type="button"
              class="kd-gal-pill"
              :class="{ active: scope === 'session' }"
              :disabled="!activeSessionId"
              :aria-pressed="scope === 'session'"
              @click="setScope('session')"
            >当前会话</button>
            <button
              type="button"
              class="kd-gal-pill"
              :class="{ active: scope === 'character' }"
              :disabled="!activeCharId"
              :aria-pressed="scope === 'character'"
              @click="setScope('character')"
            >当前角色</button>
            <button
              type="button"
              class="kd-gal-pill"
              :class="{ active: scope === 'all' }"
              :aria-pressed="scope === 'all'"
              @click="setScope('all')"
            >全部作品</button>
          </div>
          <button
            type="button"
            class="kd-gal-btn"
            :class="{ active: history }"
            :aria-pressed="history"
            @click="setScope('history')"
          >本地历史图片（可能含附件）</button>
          <select v-if="!history" v-model="ratingFilter" class="kd-gal-select" aria-label="分级筛选">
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
            v-if="!history"
            type="button"
            class="kd-gal-btn"
            :disabled="!activeSessionId || exporting"
            @click="exportBook"
          >{{ exporting ? '导出中…' : '导出图文集' }}</button>
          <button v-if="!reading" type="button" class="sv-btn ghost sv-btn-square kd-gal-close" aria-label="关闭" @click="close">✕</button>
        </div>
      </header>

      <div ref="body" class="kd-gal-body">
        <p v-if="history" class="kd-gal-note">这些图片来自本机资料库，可能含聊天附件，仅在此处显示。</p>
        <div v-if="loading" class="kd-gal-empty">正在加载图片…</div>
        <div v-else-if="loadFailed" class="kd-gal-empty">
          <p>无法加载当前范围的图片。</p>
          <button type="button" class="kd-gal-btn" @click="loadGallery">重新加载</button>
        </div>
        <div v-else-if="!query" class="kd-gal-empty">当前范围已不可用，请选择其他范围。</div>
        <div v-else-if="history && !entries.length" class="kd-gal-empty">本机资料库中没有未分类的历史图片。</div>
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
            <button type="button" class="kd-gal-thumb" @click="onCardClick(entry)">
              <img
                :src="`/api/images/${encodeURIComponent(entry.item.id)}`"
                :alt="entry.item.caption || entry.character_name"
                loading="lazy"
                decoding="async"
                class="kd-gal-img"
              />
              <span v-if="isCardBlurred(entry.item.id)" class="kd-gal-veil">点击预览</span>
            </button>
            <div class="kd-gal-foot">
              <div class="kd-gal-meta">
                <div class="kd-gal-cap">{{ entry.item.caption || '无题插画' }}</div>
                <div v-if="!history" class="kd-gal-sub">{{ entry.character_name }} · {{ entry.session_title }}</div>
              </div>
              <button
                v-if="!history && entry.message_id > 0 && entry.session_id"
                type="button"
                class="kd-gal-jump"
                :disabled="jumping || appStore.generating || appStore.loadingHistory"
                title="定位回聊天原楼层"
                @click="jumpToFloor(entry)"
              >跳楼层</button>
            </div>
          </article>
        </div>
      </div>

      <nav v-if="history && !loading && !loadFailed && lastPage > 1" aria-label="历史图片翻页" class="kd-gal-pages">
        <button type="button" class="kd-gal-btn" :disabled="historyPage <= 1" @click="historyPage--">上一页</button>
        <span aria-live="polite">{{ historyPage }} / {{ lastPage }}</span>
        <button type="button" class="kd-gal-btn" :disabled="historyPage >= lastPage" @click="historyPage++">下一页</button>
      </nav>

      <!-- 本地归档图原图预览浮层 -->
      <div
        v-if="previewImageId"
        class="kd-gal-preview"
        role="dialog"
        aria-modal="true"
        aria-label="原图预览"
        @click.self="previewImageId = null"
      >
        <button
          type="button"
          class="kd-gal-preview-close"
          aria-label="关闭预览"
          @click="previewImageId = null"
        >✕ 关闭</button>
        <img
          :src="`/api/images/${encodeURIComponent(previewImageId)}`"
          alt="画廊原图"
          class="kd-gal-preview-img"
        />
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
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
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
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}

.kd-gal-modal button, .kd-gal-select { min-height: 44px; }
.kd-gal-note {
  margin: 0 0 var(--space-3);
  color: var(--sv-ink-soft);
  font-size: var(--text-sm);
}
.kd-gal-pages {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: var(--space-3);
  padding: var(--space-2) var(--space-3) calc(var(--space-2) + var(--safe-bottom));
  color: var(--sv-ink);
  font-size: var(--text-sm);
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
  padding: 0;
  border: 0;
  width: 100%;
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

.kd-gal-preview {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: calc(var(--space-4) + var(--safe-top)) var(--space-3) calc(var(--space-4) + var(--safe-bottom));
  background: color-mix(in srgb, var(--sv-ink) 86%, transparent);
}
.kd-gal-preview-close {
  position: fixed;
  top: calc(var(--space-3) + var(--safe-top));
  right: var(--space-3);
  padding: var(--space-1-5) var(--space-3);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-weight: 700;
  cursor: pointer;
}
.kd-gal-preview-img {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  border-radius: var(--radius);
}

@media (max-width: 767px) {
  .kd-gal-modal {
    width: 100%;
    height: 100%;
    max-height: none;
    border-radius: 0;
  }
  .kd-gal-head {
    max-height: 36dvh;
    overflow-y: auto;
    padding: var(--space-3) var(--space-3) var(--space-2-5);
  }
  .kd-gal-body {
    padding: var(--space-3) var(--space-3) calc(var(--space-4) + var(--safe-bottom));
  }
}
</style>
