<script setup lang="ts">
// 角色档案与存档统计中心（Character Hub）：
// 集角色头卡、标签、收藏(置顶)、游玩时长与字数占比统计、全部存档/分支列表、世界书绑定、用户设定与概览编辑于一体。
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import {
  downloadCharacterPng,
  getCharacterOverview,
  type CharacterHubTab,
  type CharacterOverview,
  type CharacterSessionSummary,
} from '../../api/characterHub';
import { fetchCleanChatExport } from '../../api/phase3';
import { deleteSession as apiDeleteSession } from '../../api/sessions';
import { useDialogFocus } from '../../composables/useDialogFocus';
import { askConfirm, askPrompt, showToast } from '../../composables/useFeedback';
import { reportExportSuccess } from '../../composables/useExportFeedback';
import {
  sanitizeExportFileName,
  saveExportFile,
  saveHtmlFile,
  saveMarkdownFile,
} from '../../exportFile';
import type { CharacterRecord } from '../../api';
import { avatarFileName, formatRelativeTime } from './hubFormat';
import CharacterStatsTab from './CharacterStatsTab.vue';

const CharacterWorldBookTab = defineAsyncComponent(() => import('./CharacterWorldBookTab.vue'));
const CharacterPersonaTab = defineAsyncComponent(() => import('./CharacterPersonaTab.vue'));
const CharacterOverviewTab = defineAsyncComponent(() => import('./CharacterOverviewTab.vue'));
const GreetingPickerModal = defineAsyncComponent(() => import('../GreetingPickerModal.vue'));
const CharacterExtractModal = defineAsyncComponent(() => import('../sidebar/CharacterExtractModal.vue'));

const store = useAppStore();
const {
  characters,
  currentCharacterId,
  currentSessionId,
  pinnedCharacterIds,
  generating,
  characterHubTargetId,
  characterHubTab,
} = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
const activeTab = ref<CharacterHubTab>(characterHubTab.value || 'stats');
const overview = ref<CharacterOverview | null>(null);
const detail = ref<CharacterRecord | null>(null);
const loading = ref(false);
const tags = ref<string[]>([]);
const addingTag = ref(false);
const tagDraft = ref('');
const tagInputRef = ref<HTMLInputElement | null>(null);
const exportMenuOpen = ref(false);
const moreMenuOpen = ref(false);
const busyDup = ref(false);
const greetingPickerOpen = ref(false);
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

function close(): void {
  exportMenuOpen.value = false;
  moreMenuOpen.value = false;
  store.closeCharacterHub();
}
useDialogFocus(modalMask, close);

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

async function loadOverview(): Promise<void> {
  const id = targetCharacterId.value;
  if (!id) {
    overview.value = null;
    detail.value = null;
    tags.value = [];
    return;
  }
  loading.value = true;
  try {
    const [ov, det] = await Promise.all([
      getCharacterOverview(id),
      store.fetchCharacterDetail(id),
    ]);
    if (targetCharacterId.value !== id) return;
    overview.value = ov;
    detail.value = det;
    tags.value = [...(ov.tags ?? [])];
  } catch (e: unknown) {
    showToast(`加载角色档案失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    loading.value = false;
  }
}

async function persistTags(nextTags: string[]): Promise<void> {
  const id = targetCharacterId.value;
  if (!id) return;
  const cleaned: string[] = [];
  for (const raw of nextTags) {
    const t = raw.trim().slice(0, 24);
    if (t && !cleaned.includes(t)) cleaned.push(t);
    if (cleaned.length >= 20) break;
  }
  try {
    await store.updateCharacterPrompt(id, { tags: cleaned });
    tags.value = cleaned;
    if (overview.value) overview.value.tags = cleaned;
  } catch (e: unknown) {
    showToast(`保存标签失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function openTagInput(): Promise<void> {
  addingTag.value = true;
  tagDraft.value = '';
  await nextTick();
  tagInputRef.value?.focus();
}

async function commitTag(): Promise<void> {
  const raw = tagDraft.value.trim();
  addingTag.value = false;
  tagDraft.value = '';
  if (!raw) return;
  if (tags.value.includes(raw)) return;
  await persistTags([...tags.value, raw]);
}

async function removeTag(tag: string): Promise<void> {
  await persistTags(tags.value.filter((t) => t !== tag));
}

function toggleFavorite(): void {
  const id = targetCharacterId.value;
  if (!id) return;
  const wasFav = isFavorite.value;
  store.togglePinCharacter(id);
  showToast(wasFav ? '已取消收藏（置顶）' : '已收藏并置顶到列表首位', 'success');
}

async function onExportPng(): Promise<void> {
  closeMenus();
  const c = character.value;
  if (!c) return;
  try {
    const res = await downloadCharacterPng(c.id, c.chara_name || c.name);
    if (!res.saved) return;
    reportExportSuccess(res, '已导出角色卡 PNG（V2/V3 兼容）');
  } catch (e: unknown) {
    showToast(e instanceof Error ? e.message : String(e), 'error');
  }
}

async function onExportJson(): Promise<void> {
  closeMenus();
  const c = character.value;
  if (!c) return;
  try {
    const det = detail.value ?? (await store.fetchCharacterDetail(c.id));
    const payload = det?.data_raw ?? { name: c.chara_name, description: c.description, first_mes: c.first_mes };
    const fileName = `${sanitizeExportFileName(c.chara_name || c.name || 'character', 'character')}.json`;
    const res = await saveExportFile(fileName, JSON.stringify(payload, null, 2));
    if (!res.saved) return;
    reportExportSuccess(res, '已导出角色卡 JSON');
  } catch (e: unknown) {
    showToast(`导出角色卡 JSON 失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function onExportSession(s: CharacterSessionSummary, format: 'html' | 'md'): Promise<void> {
  closeMenus();
  try {
    const text = await fetchCleanChatExport(s.id, format);
    const fileName = `${sanitizeExportFileName(s.title || 'chat', 'chat')}-干净阅读版.${format}`;
    const res = format === 'html' ? await saveHtmlFile(fileName, text) : await saveMarkdownFile(fileName, text);
    if (!res.saved) return;
    reportExportSuccess(res, `已导出干净阅读版（.${format}）`);
  } catch (e: unknown) {
    showToast(`导出失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function onExportLatestChat(format: 'html' | 'md'): Promise<void> {
  const latest = overview.value?.sessions[0];
  if (!latest) {
    closeMenus();
    showToast('当前角色暂无可导出的聊天记录', 'info');
    return;
  }
  await onExportSession(latest, format);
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
  if (!c) return;
  closeMenus();
  const ok = await askConfirm({
    title: '删除角色',
    message: `确定删除角色「${c.chara_name}」吗？其全部聊天记录与分支也将一并删除。`,
    confirmText: '确认删除',
    danger: true,
  });
  if (!ok) return;
  try {
    await store.deleteCharacter(c.id);
    showToast(`已删除角色「${c.chara_name}」`, 'success');
    close();
  } catch (e: unknown) {
    showToast(`删除角色失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function onOpenSession(sessionId: string): Promise<void> {
  const id = targetCharacterId.value;
  if (!id) return;
  if (currentCharacterId.value !== id) {
    await store.selectCharacter(id);
  }
  if (store.currentSessionId !== sessionId) {
    await store.switchSession(sessionId);
  }
  close();
}

async function onNewSession(): Promise<void> {
  const id = targetCharacterId.value;
  if (!id) return;
  if (currentCharacterId.value !== id) {
    await store.selectCharacter(id);
  }
  if (store.currentGreetings.length > 1) {
    greetingPickerOpen.value = true;
    return;
  }
  await store.newSession();
  close();
}

function onGreetingPickerClose(): void {
  greetingPickerOpen.value = false;
  void loadOverview();
}

async function onRenameSession(s: CharacterSessionSummary): Promise<void> {
  const next = await askPrompt({
    title: '重命名存档',
    message: '为这条剧情线起个容易记住的名字：',
    defaultValue: s.title || '',
    placeholder: '例如：雨夜重逢 / 学院支线',
    confirmText: '保存',
  });
  if (!next || !next.trim() || next.trim() === s.title) return;
  try {
    await store.renameSession(s.id, next.trim());
    s.title = next.trim();
    showToast('已更新存档名称', 'success');
  } catch (e: unknown) {
    showToast(`重命名失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function onDeleteSession(s: CharacterSessionSummary): Promise<void> {
  if (generating.value && isCurrentCharacter.value && currentSessionId.value === s.id) {
    showToast('当前存档正在生成回复，请稍后再删除', 'info');
    return;
  }
  const ok = await askConfirm({
    title: '删除聊天存档',
    message: `确定删除「${s.title || '未命名会话'}」（${s.message_count} 条消息）吗？删除后无法恢复。`,
    confirmText: '确认删除',
    danger: true,
  });
  if (!ok) return;
  try {
    if (isCurrentCharacter.value) {
      await store.deleteSession(s.id);
    } else {
      await apiDeleteSession(s.id);
    }
    showToast('已删除聊天存档', 'success');
    await loadOverview();
  } catch (e: unknown) {
    showToast(`删除失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function onReturnToChat(): Promise<void> {
  const id = targetCharacterId.value;
  if (id && currentCharacterId.value !== id) {
    await store.selectCharacter(id);
  }
  close();
}

function openExternalModal(flag: 'worldBooksOpen' | 'contractsOpen' | 'scriptsOpen'): void {
  closeMenus();
  close();
  window.dispatchEvent(new CustomEvent('kedai:open-modal', { detail: flag }));
}

async function openBranchTree(): Promise<void> {
  closeMenus();
  const id = targetCharacterId.value;
  if (id && currentCharacterId.value !== id) {
    await store.selectCharacter(id);
  }
  close();
  store.openBranchTree();
}

function openPersonaSettings(): void {
  close();
  store.openSettingsAt('userPersona');
}

function onDocClick(): void {
  closeMenus();
}

watch(targetCharacterId, () => {
  void loadOverview();
});

watch(characterHubTab, (tab) => {
  if (tab) activeTab.value = tab;
});

onMounted(() => {
  activeTab.value = characterHubTab.value || 'stats';
  void loadOverview();
  document.addEventListener('click', onDocClick);
});

onUnmounted(() => {
  document.removeEventListener('click', onDocClick);
});
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div
      class="sv-modal kd-hub-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="kd-hub-title"
    >
      <!-- 顶部角色头卡 + 操作栏 -->
      <header class="kd-hub-header">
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
                type="button"
                class="sv-btn ghost sv-btn-square kd-hub-close-x"
                aria-label="关闭角色档案"
                @click="close"
              >✕</button>
            </div>
            <div class="kd-hub-sub-time">{{ activeRelativeLabel }}</div>

            <!-- 标签条 -->
            <div class="kd-hub-tags-row">
              <span v-for="t in tags" :key="t" class="kd-hub-tag-pill">
                <span>{{ t }}</span>
                <button
                  type="button"
                  class="kd-hub-tag-rm"
                  :aria-label="`移除标签 ${t}`"
                  @click="removeTag(t)"
                >×</button>
              </span>
              <input
                v-if="addingTag"
                ref="tagInputRef"
                v-model="tagDraft"
                type="text"
                class="kd-hub-tag-input"
                placeholder="输入标签回车"
                maxlength="24"
                @keydown.enter.prevent="commitTag"
                @keydown.esc.stop="addingTag = false"
                @blur="commitTag"
              />
              <button
                v-else
                type="button"
                class="kd-hub-tag-add"
                @click="openTagInput"
              >＋ 标签</button>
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
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="onExportPng">
                导出角色卡 PNG（V2/V3）
              </button>
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="onExportJson">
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
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="openExternalModal('contractsOpen')">
                契约编辑
              </button>
              <button type="button" class="kd-hub-menu-item" role="menuitem" @click="openExternalModal('scriptsOpen')">
                脚本与正则管理
              </button>
            </div>
          </div>

          <button type="button" class="kd-hub-act-btn danger" @click="onDeleteCharacter">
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
        <div v-if="!character" class="kd-hub-empty-root">请先选择一张角色卡。</div>

        <CharacterStatsTab
          v-else-if="activeTab === 'stats'"
          :overview="overview"
          :loading="loading"
          :current-session-id="currentSessionId"
          :is-current-character="isCurrentCharacter"
          @refresh="loadOverview"
          @new-session="onNewSession"
          @open-session="onOpenSession"
          @rename-session="onRenameSession"
          @delete-session="onDeleteSession"
          @export-session="onExportSession"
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

        <CharacterOverviewTab
          v-else
          :character="character"
          :detail="detail"
          :greeting-count="overview?.greeting_count ?? 0"
          @updated="loadOverview"
        />
      </div>

      <!-- 底部固定操作栏 -->
      <footer class="kd-hub-foot">
        <button type="button" class="sv-btn ghost" @click="close">关闭</button>
        <button type="button" class="sv-btn primary" @click="onReturnToChat">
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
.kd-hub-tags-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
  margin-top: var(--space-1);
}
.kd-hub-tag-pill {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: 0 var(--space-2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  line-height: 1.9;
}
.kd-hub-tag-rm {
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--sv-ink-faint);
  font-size: var(--text-xs);
  cursor: pointer;
}
.kd-hub-tag-rm:hover {
  color: var(--sv-red);
}
.kd-hub-tag-add {
  padding: 0 var(--space-2-5);
  border-radius: 999px;
  border: var(--bw-thin) dashed var(--sv-line-strong);
  background: transparent;
  color: var(--sv-ink-dim);
  font-size: var(--text-2xs);
  line-height: 1.9;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), color var(--dur-fast) var(--ease-standard);
}
.kd-hub-tag-add:hover {
  border-color: var(--sv-pink-deep);
  color: var(--sv-ink);
}
.kd-hub-tag-input {
  width: 112px;
  padding: 0 var(--space-2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-pink-deep);
  background: var(--sv-white);
  color: var(--sv-ink);
  font-size: var(--text-2xs);
  line-height: 1.9;
  outline: none;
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
@media (max-width: 767px) {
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
