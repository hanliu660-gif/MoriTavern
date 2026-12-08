<script setup lang="ts">
// 角色模式中栏:搜索 / 空态 / 角色列表 / 长按与右键菜单（C-2A，2026-10-25）。
// 点击选中、长按等价右键；提示词编辑交给 CharacterPromptEditor，删除仍走 store action。
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import { askConfirm, showToast } from '../../composables/useFeedback';
import CharacterPromptEditor from './CharacterPromptEditor.vue';
import {
  deleteGroupChat,
  listGroupChats,
  type GroupChatListItem,
  type GroupStrategy,
} from '../../api/phase4';
import type { CharacterRecord } from '../../api';

const CharacterExtractModal = defineAsyncComponent(() => import('./CharacterExtractModal.vue'));

const store = useAppStore();
const { filteredCharacters, characters, currentCharacterId, currentSessionId, pinnedCharacterIds, characterSortMode } = storeToRefs(store);

const pinnedSet = computed(() => new Set(pinnedCharacterIds.value));
const SORT_LABELS: Record<'default' | 'name' | 'recent', string> = {
  default: '默认排序',
  name: '按名称',
  recent: '最近导入',
};
const sortOrderCycle: Array<'default' | 'name' | 'recent'> = ['default', 'name', 'recent'];
function cycleSortMode(): void {
  const idx = sortOrderCycle.indexOf(characterSortMode.value);
  const next = sortOrderCycle[(idx + 1) % sortOrderCycle.length];
  store.setCharacterSortMode(next);
}

function togglePinChar(c: CharacterRecord): void {
  store.togglePinCharacter(c.id);
  closeCtx();
}

function openBookshelfGallery(): void {
  store.openBookshelf();
}

function openGroupChatModal(): void {
  store.openGroupChat();
}

// ===== 侧栏一等公民群聊列表（桌面 + 手机抽屉直达） =====
const sidebarGroups = ref<GroupChatListItem[]>([]);
const GROUP_STRATEGY_TAG: Record<GroupStrategy, string> = {
  ensemble: '合写',
  natural: '接话',
  round_robin: '轮流',
  manual: '点将',
};

const activeGroupSessionId = computed(() =>
  sidebarGroups.value.some((g) => g.session_id === currentSessionId.value)
    ? currentSessionId.value
    : null,
);

const filteredGroups = computed(() => {
  const q = store.searchQuery.trim().toLowerCase();
  if (!q) return sidebarGroups.value;
  return sidebarGroups.value.filter(
    (g) =>
      g.name.toLowerCase().includes(q) ||
      g.members.some((m) => m.chara_name.toLowerCase().includes(q)),
  );
});

async function loadSidebarGroups(): Promise<void> {
  try {
    sidebarGroups.value = await listGroupChats();
  } catch {
    sidebarGroups.value = [];
  }
}

function onGroupsUpdated(): void {
  void loadSidebarGroups();
}

async function onGroupClick(g: GroupChatListItem): Promise<void> {
  if (suppressClick) {
    suppressClick = false;
    return;
  }
  try {
    if (g.character_id) {
      await store.selectCharacter(g.character_id);
    }
    await store.switchSession(g.session_id);
    window.dispatchEvent(
      new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: g.session_id } }),
    );
  } catch (e: unknown) {
    showToast(`进入群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

// ===== 群聊右键 / 长按菜单与快捷删除 =====
const groupCtxMenu = ref<{ x: number; y: number; group: GroupChatListItem } | null>(null);

function openGroupCtxMenuAt(x: number, y: number, g: GroupChatListItem): void {
  ctxMenu.value = null;
  const clampedX = Math.min(x, window.innerWidth - 176);
  const clampedY = Math.min(y, window.innerHeight - 144);
  groupCtxMenu.value = { x: clampedX, y: clampedY, group: g };
}

function openGroupCtxMenu(e: MouseEvent, g: GroupChatListItem): void {
  e.preventDefault();
  openGroupCtxMenuAt(e.clientX, e.clientY, g);
}

function onGroupTouchStart(e: TouchEvent, g: GroupChatListItem): void {
  const touch = e.touches[0];
  if (!touch) return;
  longPressOrigin = { x: touch.clientX, y: touch.clientY };
  cancelLongPressTimerOnly();
  longPressTimer = setTimeout(() => {
    longPressTimer = null;
    const origin = longPressOrigin;
    longPressOrigin = null;
    if (!origin) return;
    suppressClick = true;
    openGroupCtxMenuAt(origin.x, origin.y, g);
  }, LONG_PRESS_MS);
}

function closeGroupCtx(): void {
  groupCtxMenu.value = null;
  cancelLongPress();
  suppressClick = false;
}

async function openManageGroup(g: GroupChatListItem): Promise<void> {
  closeGroupCtx();
  await onGroupClick(g);
  store.openGroupChat();
}

async function deleteGroupItem(g: GroupChatListItem): Promise<void> {
  closeGroupCtx();
  const ok = await askConfirm({
    title: '删除群聊',
    message: `确定删除群聊「${g.name}」？该群聊会话与聊天记录将一并删除。`,
    confirmText: '删除',
    danger: true,
  });
  if (!ok) return;
  try {
    const wasActive = currentSessionId.value === g.session_id;
    await deleteGroupChat(g.session_id, undefined, true);
    sidebarGroups.value = sidebarGroups.value.filter((x) => x.session_id !== g.session_id);
    window.dispatchEvent(
      new CustomEvent('kedai:group-chat-updated', { detail: { sessionId: g.session_id } }),
    );
    if (wasActive) {
      const fallbackCharId = currentCharacterId.value || g.character_id || characters.value[0]?.id;
      if (fallbackCharId) {
        await store.selectCharacter(fallbackCharId);
      }
    }
    showToast(`已删除群聊「${g.name}」`, 'success');
  } catch (e: unknown) {
    showToast(`删除群聊失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

onMounted(() => {
  void loadSidebarGroups();
  window.addEventListener('kedai:group-chat-updated', onGroupsUpdated);
});

onUnmounted(() => {
  cancelLongPress();
  window.removeEventListener('kedai:group-chat-updated', onGroupsUpdated);
});

/** 角色搜索框只读 store + action 写入;纯 UI 过滤草稿,无持久化。 */
function onSearchInput(ev: Event): void {
  store.setSearchQuery((ev.target as HTMLInputElement).value);
}

function avatarFile(avatarPath: string | null): string {
  if (!avatarPath) return '';
  return avatarPath.split(/[\\/]/).pop() ?? '';
}

function avatarClass(id: string): string {
  const n = id.charCodeAt(0) || 0;
  if (n % 3 === 1) return 'alt-blue';
  if (n % 3 === 2) return 'alt-red';
  return '';
}

// ===== 右键菜单(编辑提示词 / 删除) =====
const ctxMenu = ref<{ x: number; y: number; char: CharacterRecord } | null>(null);

/** 长按菜单的坐标基准:「右键」在触屏上不存在,以长按等价替代。
 *  长按触发后需吞掉随后到来的 click,否则会连带选中该角色(用户本意只是开菜单)。 */
let longPressTimer: ReturnType<typeof setTimeout> | null = null;
let longPressOrigin: { x: number; y: number } | null = null;
let suppressClick = false;

const LONG_PRESS_MS = 500;
/** 手指位移超过此阈值视为滚动/拖拽,取消长按(避免滑动列表时误弹菜单) */
const LONG_PRESS_MOVE_TOLERANCE = 10;

function openCtxMenuAt(x: number, y: number, c: CharacterRecord): void {
  const clampedX = Math.min(x, window.innerWidth - 176);
  const clampedY = Math.min(y, window.innerHeight - 176);
  ctxMenu.value = { x: clampedX, y: clampedY, char: c };
}

function openCtxMenu(e: MouseEvent, c: CharacterRecord): void {
  e.preventDefault();
  openCtxMenuAt(e.clientX, e.clientY, c);
}

function cancelLongPress(): void {
  if (longPressTimer) {
    clearTimeout(longPressTimer);
    longPressTimer = null;
  }
  longPressOrigin = null;
}

function onCharTouchStart(e: TouchEvent, c: CharacterRecord): void {
  const touch = e.touches[0];
  if (!touch) return;
  longPressOrigin = { x: touch.clientX, y: touch.clientY };
  cancelLongPressTimerOnly();
  longPressTimer = setTimeout(() => {
    longPressTimer = null;
    const origin = longPressOrigin;
    longPressOrigin = null;
    if (!origin) return;
    suppressClick = true;
    openCtxMenuAt(origin.x, origin.y, c);
  }, LONG_PRESS_MS);
}

function onCharTouchMove(e: TouchEvent): void {
  if (!longPressTimer || !longPressOrigin) return;
  const touch = e.touches[0];
  if (!touch) return;
  const moved = Math.abs(touch.clientX - longPressOrigin.x) + Math.abs(touch.clientY - longPressOrigin.y);
  if (moved > LONG_PRESS_MOVE_TOLERANCE) cancelLongPressTimerOnly();
}

function cancelLongPressTimerOnly(): void {
  if (longPressTimer) {
    clearTimeout(longPressTimer);
    longPressTimer = null;
  }
}

/** 点击角色:长按已弹菜单时吞掉本次 click(仅吞一次) */
function onCharClick(c: CharacterRecord): void {
  if (suppressClick) {
    suppressClick = false;
    return;
  }
  void store.selectCharacter(c.id);
}

function closeCtx(): void {
  ctxMenu.value = null;
  cancelLongPress();
  suppressClick = false;
}

// ===== 编辑角色提示词 / 开场白 / 提取单人角色 =====
const editingChar = ref<CharacterRecord | null>(null);
const extractingChar = ref<CharacterRecord | null>(null);

function openPromptEditor(c: CharacterRecord): void {
  editingChar.value = c;
  closeCtx();
}

function openCharacterHubFor(c: CharacterRecord): void {
  closeCtx();
  store.openCharacterHub(c.id, 'stats');
}

function openExtractModal(c: CharacterRecord): void {
  extractingChar.value = c;
  closeCtx();
}

// ===== 删除角色 =====
async function deleteChar(c: CharacterRecord): Promise<void> {
  closeCtx();
  const ok = await askConfirm({
    title: '删除角色',
    message: `确定删除角色「${c.chara_name}」？其会话与消息将一并删除。`,
    confirmText: '删除',
    danger: true,
  });
  if (!ok) return;
  try {
    await store.deleteCharacter(c.id);
  } catch (e) {
    showToast(`删除角色失败：${(e as Error).message}`, 'error');
  }
}
</script>

<template>
  <div class="min-h-0 flex-1 flex flex-col">
    <div class="sv-char-toolbar">
      <input
        :value="store.searchQuery"
        type="text"
        placeholder="搜索角色..."
        class="sv-search sv-char-search"
        @input="onSearchInput"
      />
      <button
        type="button"
        class="sv-char-sort-btn"
        :title="`切换排序（当前：${SORT_LABELS[characterSortMode]}）`"
        @click="cycleSortMode"
      >
        {{ SORT_LABELS[characterSortMode] }}
      </button>
      <button
        type="button"
        class="sv-char-sort-btn"
        title="打开宽屏角色封面书架展厅"
        @click="openBookshelfGallery"
      >
        书架
      </button>
      <button
        type="button"
        class="sv-char-sort-btn"
        title="创建或管理多角色群聊"
        @click="openGroupChatModal"
      >
        群聊
      </button>
    </div>

    <div v-if="characters.length === 0" class="sv-empty compact">
      <div class="sv-empty-geo mb10">
        <span class="sq black" />
        <i class="diag" />
      </div>
      <p class="sub">暂无角色</p>
      <p class="hint">点击下方「导入角色卡」开始</p>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto pr-1">
      <section v-if="filteredGroups.length > 0" class="kd-sb-groups" aria-label="多角色群聊">
        <div class="kd-sb-section-head">
          <span class="kd-sb-section-title">群聊（{{ filteredGroups.length }}）</span>
          <button
            type="button"
            class="kd-sb-section-act"
            title="新建或管理群聊"
            @click="openGroupChatModal"
          >＋ 新建</button>
        </div>
        <div
          v-for="g in filteredGroups"
          :key="g.session_id"
          class="kd-sb-group-row"
          :class="{ active: g.session_id === activeGroupSessionId }"
          @contextmenu="openGroupCtxMenu($event, g)"
          @touchstart.passive="onGroupTouchStart($event, g)"
          @touchmove.passive="onCharTouchMove($event)"
          @touchend="cancelLongPress"
          @touchcancel="cancelLongPress"
        >
          <button
            type="button"
            class="kd-sb-group-item"
            @click="onGroupClick(g)"
          >
            <span class="kd-sb-group-avs" aria-hidden="true">
              <span
                v-for="m in g.members.slice(0, 3)"
                :key="m.id"
                class="kd-sb-group-av"
              >
                <img v-if="m.avatar_file" :src="`/api/avatars/${encodeURIComponent(m.avatar_file)}`" alt="" />
                <template v-else>{{ m.chara_name.charAt(0) }}</template>
              </span>
            </span>
            <span class="min-w-0 flex-1">
              <span class="sv-char-name-row">
                <span class="sv-char-name">{{ g.name }}</span>
                <span class="kd-sb-group-tag">{{ GROUP_STRATEGY_TAG[g.strategy] ?? '群聊' }}</span>
              </span>
              <span class="sv-char-desc">{{ g.members.map((m) => m.chara_name).join(' · ') }}</span>
            </span>
          </button>
          <button
            type="button"
            class="kd-sb-group-del"
            :title="`删除群聊「${g.name}」`"
            :aria-label="`删除群聊「${g.name}」`"
            @click.stop="deleteGroupItem(g)"
          >✕</button>
        </div>
      </section>

      <div v-if="filteredGroups.length > 0 && filteredCharacters.length > 0" class="kd-sb-section-head kd-sb-section-sep">
        <span class="kd-sb-section-title">角色卡（{{ filteredCharacters.length }}）</span>
      </div>

      <button
        v-for="c in filteredCharacters"
        :key="c.id"
        class="sv-char-item"
        :class="{ active: !activeGroupSessionId && c.id === currentCharacterId }"
        @click="onCharClick(c)"
        @contextmenu="openCtxMenu($event, c)"
        @touchstart.passive="onCharTouchStart($event, c)"
        @touchmove.passive="onCharTouchMove($event)"
        @touchend="cancelLongPress"
        @touchcancel="cancelLongPress"
      >
        <span class="sv-avatar small char" :class="avatarClass(c.id)">
          <img v-if="c.avatar_path" :src="`/api/avatars/${avatarFile(c.avatar_path)}`" alt="" />
          <template v-else>{{ c.chara_name.charAt(0) }}</template>
        </span>
        <span class="min-w-0 flex-1">
          <span class="sv-char-name-row">
            <span class="sv-char-name">{{ c.chara_name }}</span>
            <span v-if="pinnedSet.has(c.id)" class="sv-char-pin" title="已置顶">置顶</span>
          </span>
          <span class="sv-char-desc">{{ c.description || '无提示词' }}</span>
        </span>
      </button>

      <!-- 列表下方引导(UIPOL-2/A4):角色只有一两张时,角色区剩下 400 余 px 没有任何内容的
           粉色空地,一张卡孤零零贴在顶部,观感像「没排完」。这里补一条低调的引导语,
           与任务历史空态的 01/02/03 三步引导同一套语气(次级灰 + 12px,不用装饰色块),
           内容归零时不重复——上面的「暂无角色」空态已经讲清楚了。 -->
      <p v-if="characters.length > 0 && !store.searchQuery.trim()" class="sv-char-empty">
        更多角色可从下方「导入角色卡」继续添加 · 右键或长按可编辑提示词或提取单人角色
      </p>
      <p v-else-if="characters.length > 0 && filteredCharacters.length === 0 && filteredGroups.length === 0" class="sv-char-empty">没有匹配的角色或群聊</p>
    </div>

    <!-- 角色操作菜单(编辑提示词 / 删除)。
         Teleport 到 body 是必需的:移动端侧栏抽屉带 transform + overflow-y:auto,
         而 transform 祖先会成为 position:fixed 后代的包含块,导致菜单定位偏移、
         遮罩只盖住侧栏、且被 overflow 裁切。挂到 body 后按视口坐标正常定位。 -->
    <Teleport to="body">
      <div v-if="ctxMenu" class="sv-ctx-mask" @click="closeCtx" @contextmenu.prevent="closeCtx">
        <div class="sv-ctx-menu" :style="{ left: `${ctxMenu.x}px`, top: `${ctxMenu.y}px` }" @click.stop>
          <div class="sv-ctx-title">{{ ctxMenu.char.chara_name }}</div>
          <button class="sv-ctx-item" @click="openCharacterHubFor(ctxMenu.char)">
            <svg viewBox="0 0 24 24">
              <path d="M18 20V10M12 20V4M6 20v-6" />
            </svg>
            角色档案与统计
          </button>
          <button class="sv-ctx-item" @click="openPromptEditor(ctxMenu.char)">
            <svg viewBox="0 0 24 24">
              <path d="M12 20h9" />
              <path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z" />
            </svg>
            编辑提示词
          </button>
          <button class="sv-ctx-item" @click="openExtractModal(ctxMenu.char)">
            <svg viewBox="0 0 24 24">
              <circle cx="9" cy="7" r="4" />
              <path d="M3 21v-2a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v2" />
              <path d="M19 8v6" />
              <path d="M16 11h6" />
            </svg>
            提取单人角色
          </button>
          <button class="sv-ctx-item" @click="togglePinChar(ctxMenu.char)">
            <svg viewBox="0 0 24 24">
              <path d="M12 17v5" />
              <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16h14v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
            </svg>
            {{ pinnedSet.has(ctxMenu.char.id) ? '取消收藏（置顶）' : '收藏并置顶' }}
          </button>
          <button class="sv-ctx-item danger" @click="deleteChar(ctxMenu.char)">
            <svg viewBox="0 0 24 24">
              <path d="M3 6h18" />
              <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" />
              <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
              <path d="M10 11v6" />
              <path d="M14 11v6" />
            </svg>
            删除角色
          </button>
        </div>
      </div>

      <div v-if="groupCtxMenu" class="sv-ctx-mask" @click="closeGroupCtx" @contextmenu.prevent="closeGroupCtx">
        <div class="sv-ctx-menu" :style="{ left: `${groupCtxMenu.x}px`, top: `${groupCtxMenu.y}px` }" @click.stop>
          <div class="sv-ctx-title">{{ groupCtxMenu.group.name }}</div>
          <button class="sv-ctx-item" @click="openManageGroup(groupCtxMenu.group)">
            <svg viewBox="0 0 24 24">
              <circle cx="12" cy="12" r="3" />
              <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
            </svg>
            管理群聊
          </button>
          <button class="sv-ctx-item danger" @click="deleteGroupItem(groupCtxMenu.group)">
            <svg viewBox="0 0 24 24">
              <path d="M3 6h18" />
              <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" />
              <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
              <path d="M10 11v6" />
              <path d="M14 11v6" />
            </svg>
            删除群聊
          </button>
        </div>
      </div>
    </Teleport>

    <!-- 编辑角色提示词模态框(同样 Teleport:见上,侧栏 transform 会破坏 fixed 定位) -->
    <CharacterPromptEditor
      v-if="editingChar"
      :character="editingChar"
      @close="editingChar = null"
    />

    <!-- 从重型/多角色卡提取干净单人角色弹窗 -->
    <CharacterExtractModal
      v-if="extractingChar"
      :character="extractingChar"
      @close="extractingChar = null"
    />
  </div>
</template>

<style scoped>
.sv-char-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
  margin: var(--space-2) 0 var(--space-2);
}
.sv-char-search {
  flex: 1 0 100%;
  min-width: 0;
  margin: 0;
}
.sv-char-sort-btn {
  flex: 1 1 0;
  min-width: 0;
  min-height: 28px;
  padding: var(--space-1) var(--space-1-5);
  border: var(--bw) solid var(--sv-line-strong);
  background: var(--sv-white);
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  line-height: 1.35;
  text-align: center;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  cursor: pointer;
}
.sv-char-sort-btn:first-of-type {
  flex: 1.4 1 0;
}
@media (max-width: 767px) {
  .sv-char-sort-btn {
    min-height: 36px;
  }
}
.sv-char-sort-btn:hover {
  border-color: var(--sv-ink);
  color: var(--sv-ink);
}
.sv-char-name-row {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  min-width: 0;
}
.sv-char-pin {
  flex-shrink: 0;
  font-size: var(--text-xs);
  padding: 0 var(--space-1);
  border: 1px solid var(--sv-line-strong);
  color: var(--sv-ink);
  line-height: 1.3;
}
/* 角色区引导(UIPOL-2/A4):只在列表有内容时出现,补住「角色区下半截一片空地」的失重感。
   语气与任务历史空态一致——次级灰 + 12px,不做卡片、不加边框,避免与真实条目抢注意力。 */
.sv-char-empty {
  margin: var(--space-3) 0 var(--space-2);
  padding-top: var(--space-3);
  border-top: 1px dashed var(--sv-line-strong);
  font-size: var(--text-xs);
  line-height: var(--lh-body);
  color: var(--sv-ink-faint);
}
.kd-sb-groups {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  margin-bottom: var(--space-2);
}
.kd-sb-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-1-5);
  padding: var(--space-1) var(--space-1-5);
}
.kd-sb-section-sep {
  margin-top: var(--space-1);
  padding-top: var(--space-2);
  border-top: var(--bw-thin) dashed var(--sv-line);
}
.kd-sb-section-title {
  font-size: var(--text-2xs);
  font-weight: 700;
  color: var(--sv-ink-faint);
  letter-spacing: 0.04em;
}
.kd-sb-section-act {
  border: 0;
  background: transparent;
  padding: 0 var(--space-1);
  font-size: var(--text-2xs);
  font-weight: 600;
  color: var(--sv-pink-deep);
  cursor: pointer;
}
.kd-sb-group-row {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  border-radius: var(--radius);
  border: var(--bw-thin) solid transparent;
  background: var(--sv-surface);
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-sb-group-row:hover {
  border-color: var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-sb-group-row.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-sb-group-item {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex: 1;
  min-width: 0;
  padding: var(--space-2) var(--space-1-5) var(--space-2) var(--space-2-5);
  border: 0;
  background: transparent;
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
}
.kd-sb-group-del {
  flex-shrink: 0;
  width: 24px;
  height: 24px;
  margin-right: var(--space-1-5);
  border: 0;
  border-radius: var(--radius);
  background: transparent;
  color: var(--sv-ink-faint);
  font-size: var(--text-2xs);
  line-height: 1;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  opacity: 0;
  transition: opacity var(--dur-fast) var(--ease-standard), color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-sb-group-row:hover .kd-sb-group-del,
.kd-sb-group-row:focus-within .kd-sb-group-del {
  opacity: 1;
}
.kd-sb-group-del:hover {
  color: var(--sv-red);
  background: var(--sv-white);
}
.kd-sb-group-avs {
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
  width: 34px;
  height: 34px;
  justify-content: center;
}
.kd-sb-group-av {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  overflow: hidden;
  border: var(--bw-thin) solid var(--sv-white);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: var(--text-2xs);
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  margin-left: calc(var(--space-1-5) * -1);
}
.kd-sb-group-av:first-child {
  margin-left: 0;
}
.kd-sb-group-av img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.kd-sb-group-tag {
  flex-shrink: 0;
  padding: 0 var(--space-1);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  font-size: var(--text-2xs);
  color: var(--sv-ink-soft);
  line-height: 1.4;
}
@media (max-width: 767px), (hover: none) {
  .kd-sb-group-item {
    min-height: 44px;
  }
  .kd-sb-group-del {
    opacity: 0.72;
    width: 34px;
    height: 34px;
  }
  .kd-sb-section-act {
    min-height: 32px;
    padding: var(--space-1) var(--space-1-5);
  }
}
</style>
