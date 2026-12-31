<script setup lang="ts">
import ToolWindowHead from '../reader/ToolWindowHead.vue';
import { useReaderMode } from '../reader/readerMode';
// 角色档案与存档统计中心（Character Hub）：
// 集角色头卡、标签、收藏(置顶)、游玩时长与字数占比统计、全部存档/分支列表、世界书绑定、用户设定与概览编辑于一体。
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useHubSessions } from './useHubSessions';
import { isAndroid } from '../../platform';
import { useAppStore } from '../../store';
import { useCharacterEditor } from '../../stores/characterEditor';
import {
  getCharacterOverview,
  type CharacterHubTab,
  type CharacterOverview,
} from '../../api/characterHub';
import { useDialogFocus } from '../../composables/useDialogFocus';
import { askConfirm, showToast } from '../../composables/useFeedback';
import type { CharacterRecord } from '../../api';
import { avatarFileName, formatRelativeTime } from './hubFormat';
import CharacterTags from './CharacterTags.vue';
import { readerPage } from '../reader/readerTool';

const CharacterStatsTab = readerPage(() => import('./CharacterStatsTab.vue'), 'sv-btn ghost');
const CharacterWorldBookTab = readerPage(() => import('./CharacterWorldBookTab.vue'), 'sv-btn ghost');
const CharacterPersonaTab = readerPage(() => import('./CharacterPersonaTab.vue'), 'sv-btn ghost');
const CharacterOverviewTab = readerPage(() => import('./CharacterOverviewTab.vue'), 'sv-btn ghost');
const GreetingPickerModal = defineAsyncComponent(() => import('../GreetingPickerModal.vue'));
const CharacterExtractModal = defineAsyncComponent(() => import('./CharacterExtractModal.vue'));

const store = useAppStore();
const {
  characters,
  currentCharacterId,
  currentSessionId,
  pinnedCharacterIds,
  characterHubTargetId,
  characterHubTab,
} = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
const activeTab = ref<CharacterHubTab>(characterHubTab.value || 'stats');
const overview = ref<CharacterOverview | null>(null);
const detail = ref<CharacterRecord | null>(null);
const loading = ref(false);
const overviewError = ref('');
const tagSaving = ref(false);
const tagEditor = ref<InstanceType<typeof CharacterTags>>();
const exportMenuOpen = ref(false);
const moreMenuOpen = ref(false);
const busyDup = ref(false);
const busyDelete = ref(false);
let deletionVersion = 0;
function invalidateDeletion() {
  deletionVersion++;
  busyDelete.value = false;
}
const extractOpen = ref(false);
const tabRefs = ref<Array<HTMLButtonElement | null>>([]);

const TABS: ReadonlyArray<{ id: CharacterHubTab; label: string }> = [
  { id: 'stats', label: '存档与统计' },
  { id: 'worldbook', label: '世界书与绑定' },
  { id: 'persona', label: '用户设定' },
  { id: 'overview', label: '概览' },
];

const targetCharacterId = computed<string | null>(
  () => characterHubTargetId.value || currentCharacterId.value,
);
const character = computed<CharacterRecord | null>(() => {
  const id = targetCharacterId.value;
  if (!id) return null;
  return characters.value.find((c) => c.id === id) ?? null;
});
const isCurrentCharacter = computed(
  () => !!targetCharacterId.value && targetCharacterId.value === currentCharacterId.value,
);
const isFavorite = computed(() =>
  !!targetCharacterId.value && pinnedCharacterIds.value.includes(targetCharacterId.value),
);
const avatarFile = computed(() => avatarFileName(character.value?.avatar_path));
const activeRelativeLabel = computed(() =>
  formatRelativeTime(overview.value?.stats.last_active_at ?? character.value?.created_at),
);

const { all, rows, local, fetching, busy: sessionBusy, error, greetingPickerOpen, importInput,
  refresh, enter, rename, remove, chooseFile, importFile, exportSession } =
  useHubSessions(character, overview, loadOverview, () => {
    store.cancelSettingsReturn();
    if (store.bookshelfOpen) store.closeBookshelf();
    window.dispatchEvent(new CustomEvent('kedai:settings-navigate', { detail: { close: true } }));
    closeMenus();
    store.closeCharacterHub();
  });

const busy = computed(() => sessionBusy.value || tagSaving.value || busyDelete.value);
function close(): void {
  if (busy.value) return;
  exportMenuOpen.value = false;
  moreMenuOpen.value = false;
  store.closeCharacterHub();
}
function back() {
  if (busy.value) return;
  if (exportMenuOpen.value || moreMenuOpen.value) {
    const anchor = modalMask.value?.querySelector<HTMLButtonElement>('.kd-hub-dropdown-wrap > button[aria-expanded="true"]');
    closeMenus();
    void nextTick(() => anchor?.focus({ preventScroll: true }));
    return;
  }
  if (tagEditor.value?.dismiss()) return;
  close();
}
useDialogFocus(modalMask, back);

function closeMenus(): void {
  exportMenuOpen.value = false;
  moreMenuOpen.value = false;
}

function tabId(id: CharacterHubTab): string {
  return `kd-hub-tab-${id}`;
}

function selectTab(id: CharacterHubTab, focusEl?: HTMLButtonElement | null): void {
  activeTab.value = id;
  closeMenus();
  const btn = focusEl ?? tabRefs.value[TABS.findIndex((t) => t.id === id)];
  btn?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
}

function onTabKeydown(e: KeyboardEvent, idx: number): void {
  let nextIdx: number;
  if (e.key === 'ArrowRight') nextIdx = (idx + 1) % TABS.length;
  else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + TABS.length) % TABS.length;
  else if (e.key === 'Home') nextIdx = 0;
  else if (e.key === 'End') nextIdx = TABS.length - 1;
  else return;
  e.preventDefault();
  const btn = tabRefs.value[nextIdx];
  selectTab(TABS[nextIdx].id, btn);
  btn?.focus();
}

let overviewRequest = 0;
async function loadOverview(): Promise<void> {
  if (tagSaving.value) return;
  overviewError.value = '';
  const request = ++overviewRequest;
  const id = targetCharacterId.value;
  if (!id) {
    overview.value = null;
    detail.value = null;
    loading.value = false;
    return;
  }
  loading.value = true;
  try {
    const [ov, det] = await Promise.all([
      getCharacterOverview(id),
      store.fetchCharacterDetail(id),
    ]);
    if (request !== overviewRequest || targetCharacterId.value !== id) return;
    if (ov.character_id !== id || (det && det.id !== id)) throw new Error('档案与所选角色不一致');
    overview.value = ov;
    detail.value = det;
    if (!det) overviewError.value = '角色详情未能读取，暂时无法编辑设定。';
  } catch {
    if (request !== overviewRequest || targetCharacterId.value !== id) return;
    overviewError.value = '角色档案未能读取。';
  } finally {
    if (request === overviewRequest) loading.value = false;
  }
}

function toggleFavorite(): void {
  const id = targetCharacterId.value;
  if (!id) return;
  const wasFav = isFavorite.value;
  store.togglePinCharacter(id);
  showToast(wasFav ? '已取消收藏（置顶）' : '已收藏并置顶到列表首位', 'success');
}

async function exportCard(format: 'json' | 'png'): Promise<void> {
  closeMenus();
  const card = character.value;
  if (!card) return;
  const request = overviewRequest;
  const current = () => request === overviewRequest && card.id === targetCharacterId.value && store.characterHubOpen;
  try {
    const { exportCardJson, exportCardPng } = await import('./hubExports');
    if (!current()) return;
    if (format === 'json') await exportCardJson(card, store.fetchCharacterDetail, current);
    else await exportCardPng(card);
  } catch (error) {
    if (current()) showToast(`导出角色卡 ${format.toUpperCase()} 失败：${error instanceof Error ? error.message : String(error)}`, 'error');
  }
}

async function onExportLatestChat(format: 'html' | 'md'): Promise<void> {
  closeMenus();
  const latest = local.value[0];
  if (!latest) {
    closeMenus();
    showToast('当前角色暂无可导出的聊天记录', 'info');
    return;
  }
  await exportSession(latest, format);
}

async function onDuplicate(): Promise<void> {
  const c = character.value;
  if (!c || busyDup.value) return;
  busyDup.value = true;
  closeMenus();
  try {
    const copied = await store.duplicateCharacter(c.id);
    showToast(`已创建角色副本「${copied.chara_name}」`, 'success');
  } catch (e: unknown) {
    showToast(`复制失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    busyDup.value = false;
  }
}

async function onDeleteCharacter(): Promise<void> {
  const c = character.value;
  if (!c || busy.value || busyDup.value || !store.characterHubOpen) return;
  const version = ++deletionVersion;
  const current = () => version === deletionVersion && targetCharacterId.value === c.id && store.characterHubOpen;
  busyDelete.value = true;
  closeMenus();
  try {
    const ok = await askConfirm({
      title: '删除角色',
      message: `确定删除角色「${c.chara_name}」吗？其全部聊天记录与分支也将一并删除。`,
      confirmText: '确认删除',
      danger: true,
    });
    if (!ok || !current() || character.value !== c || sessionBusy.value || tagSaving.value) return;
    await store.deleteCharacter(c.id);
    if (!current()) return;
    showToast(`已删除角色「${c.chara_name}」`, 'success');
    store.closeCharacterHub();
  } catch {
    if (current()) showToast('删除角色未完成，请核对角色列表后重试。', 'error');
  } finally {
    if (version === deletionVersion) busyDelete.value = false;
  }
}

function onGreetingPickerClose(): void {
  greetingPickerOpen.value = false;
  void refresh();
}

function openExternalModal(flag: 'worldBooksOpen' | 'scriptsOpen'): void {
  const id = character.value?.id;
  if (!id || busy.value) return;
  close();
  useCharacterEditor().open(flag, id, activeTab.value);
}

async function openBranchTree(): Promise<void> {
  closeMenus();
  const id = targetCharacterId.value;
  if (!id || busy.value || store.generating) return;
  if (currentCharacterId.value !== id) await store.selectCharacter(id);
  else if (store.chatLoadFailure) await store.retryDataLoad();
  if (currentCharacterId.value !== id || targetCharacterId.value !== id ||
      store.chatUnavailable || !store.characterHubOpen || busy.value) return;
  if (store.bookshelfOpen) store.closeBookshelf();
  close();
  store.openBranchTree();
}

function openPersonaSettings(): void {
  if (busy.value) return;
  if (store.bookshelfOpen) store.closeBookshelf();
  close();
  store.openSettingsAt('userPersona');
}

function onDocClick(): void {
  closeMenus();
}

watch([targetCharacterId, () => store.characterHubOpen], invalidateDeletion, { flush: 'sync' });
watch(targetCharacterId, () => {
  overview.value = null;
  detail.value = null;
  tagSaving.value = false;
  closeMenus();
  void loadOverview();
}, { flush: 'sync' });

watch(characterHubTab, (tab) => {
  if (tab) activeTab.value = tab;
});

onMounted(() => {
  activeTab.value = characterHubTab.value || 'stats';
  void loadOverview();
  document.addEventListener('click', onDocClick);
});

onUnmounted(() => {
  invalidateDeletion();
  ++overviewRequest;
  document.removeEventListener('click', onDocClick);
});

const reading = useReaderMode();
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="back">
    <div
      class="sv-modal kd-hub-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="kd-hub-title"
    >
      <!-- 顶部角色头卡 + 操作栏 -->
      <ToolWindowHead v-if="reading" title="角色档案" icon="contact" :disabled="busy" :back="back" @close="close" />
      <div class="kd-hub-scroll" :inert="busyDelete">
      <header class="kd-hub-header" :inert="busy">
        <div class="kd-hub-head-main">
          <div class="kd-hub-cover">
            <img v-if="avatarFile" :src="`/api/avatars/${encodeURIComponent(avatarFile)}`" :alt="character?.chara_name || '角色头像'" />
            <span v-else class="kd-hub-cover-initial">{{ (character?.chara_name || '角').charAt(0) }}</span>
          </div>

          <div class="kd-hub-identity">
            <div class="kd-hub-title-row">
              <h2 id="kd-hub-title" class="kd-hub-name">
                {{ character?.chara_name || '未选择角色' }}
              </h2>
              <button
                v-if="!reading"
                type="button"
                class="sv-btn ghost sv-btn-square kd-hub-close-x"
                aria-label="关闭角色档案"
                @click="close"
              >✕</button>
            </div>
            <div class="kd-hub-sub-time">{{ activeRelativeLabel }}</div>

            <CharacterTags
              v-if="overview && character" :id="character.id" ref="tagEditor" :key="character.id" v-model:saving="tagSaving"
              :tags="overview.tags" :disabled="sessionBusy || loading || !!overviewError"
              @saved="tags => { if (overview) overview.tags = tags; }" />
            <div v-if="overviewError" class="kd-hub-retry" role="alert">
              {{ overviewError }}<button type="button" class="sv-btn ghost" :disabled="busy || loading" @click="loadOverview">重试</button>
            </div>
          </div>
        </div>

        <!-- 快捷操作条（与参考图呼应：收藏 / 世界书 / 导出 / 复制 / 更多 / 删除） -->
        <div class="kd-hub-actions">
          <button
            type="button"
            class="kd-hub-act-btn"
            :class="{ fav: isFavorite }"
            :aria-pressed="isFavorite"
            @click="toggleFavorite"
          >
            <svg viewBox="0 0 24 24" width="14" height="14" :fill="isFavorite ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" />
            </svg>
            {{ isFavorite ? '已收藏' : '收藏' }}
          </button>

          <button
            type="button"
            class="kd-hub-act-btn"
            :class="{ active: activeTab === 'worldbook' }"
            @click="selectTab('worldbook')"
          >
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="12" cy="12" r="10" />
              <line x1="2" y1="12" x2="22" y2="12" />
              <path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z" />
            </svg>
            世界书
          </button>

          <div class="kd-hub-dropdown-wrap" @click.stop>
            <button
              type="button"
              class="kd-hub-act-btn"
              :aria-expanded="exportMenuOpen"
              aria-haspopup="menu"
              @click="exportMenuOpen = !exportMenuOpen; moreMenuOpen = false"
            >
              <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
                <polyline points="7 10 12 15 17 10" />
                <line x1="12" y1="15" x2="12" y2="3" />
              </svg>
              导出 ▾
            </button>
            <div v-if="exportMenuOpen" class="kd-hub-menu" role="menu">
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="exportCard('png')">
                导出角色卡 PNG（V2/V3）
              </button>
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="exportCard('json')">
                导出角色卡 JSON
              </button>
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="onExportLatestChat('html')">
                导出最新存档（干净 HTML）
              </button>
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="onExportLatestChat('md')">
                导出最新存档（干净 MD）
              </button>
            </div>
          </div>

          <button
            type="button"
            class="kd-hub-act-btn"
            :disabled="busyDup"
            @click="onDuplicate"
          >
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect x="9" y="9" width="13" height="13" rx="2" ry="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
            {{ busyDup ? '复制中…' : '复制' }}
          </button>

          <div class="kd-hub-dropdown-wrap" @click.stop>
            <button
              type="button"
              class="kd-hub-act-btn"
              :aria-expanded="moreMenuOpen"
              aria-haspopup="menu"
              @click="moreMenuOpen = !moreMenuOpen; exportMenuOpen = false"
            >
              ⋯ 更多 ▾
            </button>
            <div v-if="moreMenuOpen" class="kd-hub-menu" role="menu">
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="openBranchTree">
                剧情分支树视图
              </button>
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="closeMenus(); extractOpen = true">
                提取单人角色
              </button>
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="openExternalModal('scriptsOpen')">
                {{ isCurrentCharacter ? '脚本与正则管理' : '角色脚本管理' }}
              </button>
            </div>
          </div>

          <button type="button" class="kd-hub-act-btn danger" :disabled="busy || busyDup" @click="onDeleteCharacter">
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M3 6h18" />
              <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
              <path d="M10 11v6M14 11v6" />
              <path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" />
            </svg>
            删除
          </button>
        </div>
      </header>

      <!-- 单行可横滑无障碍页签栏 -->
      <nav class="kd-hub-tabs" role="tablist" aria-label="角色档案分区">
        <button
          v-for="(t, idx) in TABS"
          :id="tabId(t.id)"
          :key="t.id"
          :ref="(el) => { tabRefs[idx] = el as HTMLButtonElement | null; }"
          type="button"
          role="tab"
          class="kd-hub-tab"
          :disabled="busy"
          :aria-selected="activeTab === t.id"
          :tabindex="activeTab === t.id ? 0 : -1"
          @click="selectTab(t.id)"
          @keydown="onTabKeydown($event, idx)"
        >
          {{ t.label }}
        </button>
      </nav>

      <!-- 可滚动主体区 -->
      <div
        class="kd-hub-body"
        role="tabpanel"
        :aria-labelledby="tabId(activeTab)"
      >
        <input ref="importInput" type="file" hidden :accept="isAndroid ? undefined : '.json,.jsonl,.ndjson,application/json'" @change="importFile" />
        <p v-if="error" class="sv-feedback err" role="alert">{{ error }}</p>
        <div v-if="!character" class="kd-hub-empty-root">请先选择一张角色卡。</div>

        <CharacterStatsTab
          v-else-if="activeTab === 'stats'"
          v-model:all="all"
          :overview="overview"
          :loading="loading"
          :current-session-id="currentSessionId"
          :rows="rows"
          :owner="character.chara_name || character.name"
          :owner-id="character.id"
          :busy="busy || fetching"
          :generating="store.generating"
          @refresh="refresh"
          @new-session="id => enter(id, undefined, true)"
          @open-session="s => enter(s.character_id, s)"
          @rename-session="rename"
          @delete-session="remove"
          @import-session="chooseFile"
          @export-session="exportSession"
        />

        <CharacterWorldBookTab
          v-else-if="activeTab === 'worldbook'"
          :character-id="character.id"
          :embedded-entry-count="overview?.embedded_worldbook_entries ?? 0"
          @open-worldbooks="openExternalModal('worldBooksOpen')"
        />

        <CharacterPersonaTab
          v-else-if="activeTab === 'persona'"
          :character-id="character.id"
          :is-current-character="isCurrentCharacter"
          @open-persona-settings="openPersonaSettings"
        />

        <p v-else-if="!detail || loading || overviewError" class="kd-hub-empty-root">
          {{ loading ? '正在读取角色详情…' : '请在上方重试，读取完整详情后可编辑设定。' }}
        </p>
        <CharacterOverviewTab
          v-else
          :character="character"
          :detail="detail"
          :greeting-count="overview?.greeting_count ?? 0"
          @updated="loadOverview"
        />
      </div>

      </div>

      <!-- 底部固定操作栏 -->
      <footer class="kd-hub-foot">
        <button type="button" class="sv-btn ghost" :disabled="busy" @click="close">关闭</button>
        <button type="button" class="sv-btn primary" :disabled="busy || store.generating" @click="character && enter(character.id)">
          {{ isCurrentCharacter ? '返回阅读' : '进入对话' }}
        </button>
      </footer>
    </div>

    <GreetingPickerModal
      v-if="greetingPickerOpen"
      mode="new"
      @close="onGreetingPickerClose"
    />

    <CharacterExtractModal
      v-if="extractOpen && character"
      :character="character"
      @close="extractOpen = false"
    />
  </div>
</template>

<style scoped>
.kd-hub-scroll { display: contents; }
.kd-hub-modal {
  width: min(640px, calc(100vw - 32px));
  max-height: min(88dvh, 840px);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  padding: 0;
  background: var(--sv-bg);
  backdrop-filter: none;
}
.kd-hub-header {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  padding: var(--space-4) var(--space-4) var(--space-3);
  background: var(--sv-surface-elevated);
}
.kd-hub-head-main {
  display: flex;
  align-items: flex-start;
  gap: var(--space-3-5);
}
.kd-hub-cover {
  flex: none;
  width: 68px;
  height: 90px;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
  overflow: hidden;
  display: flex;
  align-items: center;
  justify-content: center;
}
.kd-hub-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.kd-hub-cover-initial {
  font-size: var(--text-xl);
  font-weight: 700;
  color: var(--sv-ink-soft);
}
.kd-hub-identity {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.kd-hub-title-row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-hub-name {
  margin: 0;
  font-size: var(--text-lg);
  font-weight: 700;
  color: var(--sv-ink-supreme);
  line-height: 1.3;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.kd-hub-close-x {
  flex: none;
}
.kd-hub-sub-time {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.kd-hub-retry {
  color: var(--sv-red);
  font-size: var(--text-sm);
  overflow-wrap: anywhere;
}
.kd-hub-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}
.kd-hub-act-btn {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  min-height: 34px;
  padding: var(--space-1-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
  white-space: nowrap;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard), color var(--dur-fast) var(--ease-standard);
}
.kd-hub-act-btn:hover {
  border-color: var(--sv-pink-deep);
  background: var(--sv-white);
}
.kd-hub-act-btn.fav,
.kd-hub-act-btn.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
}
.kd-hub-act-btn.danger {
  border-color: color-mix(in srgb, var(--sv-red) 45%, var(--sv-line-strong));
  color: var(--sv-red);
}
.kd-hub-act-btn.danger:hover {
  border-color: var(--sv-red);
  background: color-mix(in srgb, var(--sv-red) 12%, var(--sv-surface));
}
.kd-hub-dropdown-wrap {
  position: relative;
}
.kd-hub-menu {
  position: absolute;
  top: calc(100% + var(--space-1));
  left: 0;
  z-index: var(--z-ctx-menu);
  min-width: 184px;
  display: flex;
  flex-direction: column;
  padding: var(--space-1);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  box-shadow: var(--shadow-ctx);
}
.kd-hub-dropdown-wrap:last-of-type .kd-hub-menu {
  right: 0;
  left: auto;
}
.kd-hub-menu-item {
  width: 100%;
  padding: var(--space-2) var(--space-2-5);
  border: 0;
  border-radius: var(--radius);
  background: transparent;
  color: var(--sv-ink);
  font-size: var(--text-xs);
  text-align: left;
  cursor: pointer;
  transition: background var(--dur-fast) var(--ease-standard);
}
.kd-hub-menu-item:hover {
  background: var(--sv-pink-light);
}
.kd-hub-tabs {
  display: flex;
  flex-wrap: nowrap;
  overflow-x: auto;
  overscroll-behavior-x: contain;
  scroll-snap-type: inline proximity;
  scrollbar-width: none;
  gap: var(--space-1);
  padding: 0 var(--space-4);
  border-bottom: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-hub-tabs::-webkit-scrollbar {
  display: none;
}
.kd-hub-tab {
  position: relative;
  flex: none;
  scroll-snap-align: start;
  padding: var(--space-2-5) var(--space-3);
  border: 0;
  background: transparent;
  color: var(--sv-ink-dim);
  font-size: var(--text-sm);
  font-weight: 600;
  white-space: nowrap;
  cursor: pointer;
  transition: color var(--dur-fast) var(--ease-standard);
}
.kd-hub-tab:hover {
  color: var(--sv-ink);
}
.kd-hub-tab[aria-selected='true'] {
  color: var(--sv-pink-deep);
}
.kd-hub-tab[aria-selected='true']::after {
  content: '';
  position: absolute;
  inset: auto var(--space-2) 0 var(--space-2);
  border-block-end: 2px solid var(--sv-pink-deep);
}
.kd-hub-body > [role="alert"] { position: sticky; top: 0; z-index: 1; overflow-wrap: anywhere; }
.kd-hub-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: var(--space-3-5) var(--space-4);
  background: var(--sv-bg);
}
.kd-hub-empty-root {
  padding: var(--space-8) var(--space-4);
  text-align: center;
  color: var(--sv-ink-faint);
  font-size: var(--text-sm);
}
.kd-hub-foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: var(--space-2-5);
  padding: var(--space-3) var(--space-4) calc(var(--space-3) + var(--safe-bottom, 0px));
  border-top: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
/* 小窗口和软键盘出现时让档案标题、菜单和内容一同滚动，保留顶部返回和底部操作。 */
@media (max-height: 720px) {
  .kd-hub-scroll {
    display: block;
    flex: 1 1 auto;
    min-height: 0;
    overflow-x: hidden;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .kd-hub-body { overflow-y: visible; }
  .kd-hub-foot { flex: none; }
}
@media (max-width: 767px) {
  .kd-hub-actions { position: relative; }
  .kd-hub-dropdown-wrap { position: static; }
  .kd-hub-dropdown-wrap .kd-hub-menu,
  .kd-hub-dropdown-wrap:last-of-type .kd-hub-menu {
    left: 0;
    right: 0;
    min-width: 0;
    max-height: 34dvh;
    overflow-y: auto;
  }
  .kd-hub-menu-item { min-height: 40px; }

  .kd-hub-modal {
    width: 100%;
    max-width: none;
    height: 100%;
    max-height: none;
    border-radius: 0;
  }
  .kd-hub-header {
    padding: calc(var(--space-3) + var(--safe-top, 0px)) var(--space-3-5) var(--space-2-5);
  }
  .kd-hub-cover {
    width: 60px;
    height: 80px;
  }
  .kd-hub-tabs {
    padding: 0 var(--space-3);
  }
  .kd-hub-body {
    padding: var(--space-3);
  }
  .kd-hub-foot {
    padding: var(--space-2-5) var(--space-3-5) calc(var(--space-3) + var(--safe-bottom, 0px));
  }
}
</style>
