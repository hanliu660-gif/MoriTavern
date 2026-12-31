<script setup lang="ts">
import ToolWindowHead from './reader/ToolWindowHead.vue';
import { computed, ref, onUnmounted } from 'vue';
import { openReaderTarget } from './reader/readerTarget';
import { useCharacterCatalog } from './reader/characterCatalog';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useDialogFocus } from '../composables/useDialogFocus';
import type { CharacterRecord } from '../api';

const store = useAppStore();
const { characters, currentCharacterId, pinnedCharacterIds } = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
const query = ref('');
const { matchingCharacters, selectedTag, shownTags, allTags, statsMap, loading, statsFailed, loadShelf } =
  useCharacterCatalog(characters, query, 'bookshelf');
const onlyFavorites = ref(false);
const sortBy = ref<'recent' | 'words' | 'name'>('recent');
const selectionError = ref('');
const selecting = ref(false);
let active = true;
onUnmounted(() => { active = false; });

const pinnedSet = computed(() => new Set(pinnedCharacterIds.value));

function close(): void {
  active = false;
  store.closeBookshelf();
}
useDialogFocus(modalMask, close);

function avatarFile(avatarPath: string | null): string {
  if (!avatarPath) return '';
  return avatarPath.split(/[\\/]/).pop() ?? '';
}

function formatWords(n: number): string {
  if (!n) return '新开档';
  if (n >= 10000) return `${(n / 10000).toFixed(1)}万字`;
  return `${n}字`;
}

function formatLastPlayed(iso: string | null | undefined): string {
  if (!iso) return '尚未开聊';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleDateString('zh-CN', { month: 'numeric', day: 'numeric' });
}

const visibleCharacters = computed<CharacterRecord[]>(() => {
  const list = onlyFavorites.value
    ? matchingCharacters.value.filter(c => pinnedSet.value.has(c.id))
    : matchingCharacters.value;
  return [...list].sort((a, b) => {
    const pa = pinnedSet.value.has(a.id) ? 0 : 1;
    const pb = pinnedSet.value.has(b.id) ? 0 : 1;
    if (pa !== pb) return pa - pb;
    const sa = statsMap.value[a.id];
    const sb = statsMap.value[b.id];
    if (sortBy.value === 'words') {
      return (sb?.total_chars ?? 0) - (sa?.total_chars ?? 0);
    }
    if (sortBy.value === 'name') {
      return a.chara_name.localeCompare(b.chara_name, 'zh-CN');
    }
    const ta = sa?.last_played_at ?? a.created_at ?? '';
    const tb = sb?.last_played_at ?? b.created_at ?? '';
    return tb.localeCompare(ta);
  });
});

async function pickCharacter(c: CharacterRecord): Promise<void> {
  if (selecting.value || store.generating) return;
  selecting.value = true;
  selectionError.value = '';
  try {
    if (await openReaderTarget(store, c.id, true)) {
      if (active) close();
    } else if (active) {
      selectionError.value = c.id;
    }
  } catch {
    if (active) selectionError.value = c.id;
  } finally {
    selecting.value = false;
  }
}

function clearFilters() {
  query.value = '';
  selectedTag.value = '';
  onlyFavorites.value = false;
}

function openCharacterDetail(c: CharacterRecord): void {
  store.openCharacterHub(c.id, 'stats');
}

</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal kd-bs-modal" role="dialog" aria-modal="true" aria-label="角色书架">
      <ToolWindowHead title="角色书架" icon="users-round" close-label="关闭角色书架" @close="close">
        <template #detail>
          <span class="kd-bs-total">{{ visibleCharacters.length }} 张角色卡</span>
        </template>
      </ToolWindowHead>

      <div class="sv-modal-body kd-bs-body">
        <div class="kd-bs-toolbar">
          <input
            v-model="query"
            type="search"
            class="kd-bs-search"
            placeholder="搜索角色名、设定关键词或标签…"
            aria-label="搜索角色书架"
          />
          <div class="kd-bs-sorts" role="group" aria-label="排序方式">
            <button
              type="button"
              class="kd-bs-pill"
              :class="{ active: onlyFavorites }" :aria-pressed="onlyFavorites"
              @click="onlyFavorites = !onlyFavorites"
            >★ 收藏</button>
            <button
              type="button"
              class="kd-bs-pill"
              :class="{ active: sortBy === 'recent' }" :aria-pressed="sortBy === 'recent'"
              @click="sortBy = 'recent'"
            >最近游玩</button>
            <button
              type="button"
              class="kd-bs-pill"
              :class="{ active: sortBy === 'words' }" :aria-pressed="sortBy === 'words'" :disabled="loading || statsFailed"
              @click="sortBy = 'words'"
            >字数最多</button>
            <button
              type="button"
              class="kd-bs-pill"
              :class="{ active: sortBy === 'name' }" :aria-pressed="sortBy === 'name'"
              @click="sortBy = 'name'"
            >按名称</button>
          </div>
        </div>

        <div v-if="allTags.length > 0" class="kd-bs-tags">
          <button
            type="button"
            class="kd-bs-tag"
            :class="{ active: !selectedTag }" :aria-pressed="!selectedTag"
            @click="selectedTag = ''"
          >全部标签</button>
          <button
            v-for="tag in allTags"
            :key="tag"
            type="button"
            class="kd-bs-tag"
            :class="{ active: selectedTag === tag }" :aria-pressed="selectedTag === tag"
            @click="selectedTag = selectedTag === tag ? '' : tag"
          >{{ tag }}</button>
        </div>

        <div v-if="statsFailed" class="kd-bs-notice" role="alert">
          统计暂时无法读取。仍可打开角色和档案。
          <button type="button" class="kd-bs-pill" @click="loadShelf">重试</button>
        </div>
        <div v-if="loading" class="kd-bs-notice" role="status">正在读取书架统计…</div>
        <div v-if="store.generating" class="kd-bs-notice" role="status">生成结束或停止后可切换角色。</div>
        <p v-if="!characters.length" class="kd-bs-empty">还没有角色。返回角色库后，点击「导入角色卡」。</p>
        <div v-else-if="!loading && !visibleCharacters.length" class="kd-bs-empty">
          没有匹配的角色卡。
          <button type="button" class="kd-bs-pill" @click="clearFilters">清空筛选</button>
        </div>
        <div v-else class="kd-bs-grid">
          <article
            v-for="c in visibleCharacters"
            :key="c.id"
            class="kd-bs-card"
            :class="{ active: c.id === currentCharacterId }"
          >
            <button
              type="button" class="kd-bs-open" :aria-label="'进入「' + c.chara_name + '」对话'"
              :disabled="selecting || store.generating" @click="pickCharacter(c)" />
            <div class="kd-bs-cover">
              <img v-if="c.avatar_path" loading="lazy" decoding="async" :src="`/api/avatars/${avatarFile(c.avatar_path)}`" :alt="c.chara_name" />
              <span v-else class="kd-bs-initial">{{ c.chara_name.charAt(0) }}</span>
              <span v-if="pinnedSet.has(c.id)" class="kd-bs-badge pin">★ 收藏</span>
              <span v-if="c.id === currentCharacterId" class="kd-bs-badge now">当前</span>
              <span v-if="statsMap[c.id]" class="kd-bs-badge stat">
                {{ formatWords(statsMap[c.id]?.total_chars ?? 0) }} · {{ statsMap[c.id]?.session_count ?? 0 }}线
              </span>
              <button
                type="button"
                class="kd-bs-detail-btn" :disabled="selecting"
                :title="`查看「${c.chara_name}」档案与统计`"
                :aria-label="`查看「${c.chara_name}」档案与统计`"
                @click.stop="openCharacterDetail(c)"
              >档案</button>
            </div>
            <div class="kd-bs-info">
              <div class="kd-bs-name-row">
                <strong class="kd-bs-name">{{ c.chara_name }}</strong>
                <span v-if="statsMap[c.id]" class="kd-bs-date">{{ formatLastPlayed(statsMap[c.id]?.last_played_at) }}</span>
              </div>
              <p class="kd-bs-desc">{{ c.description || '点击进入对话' }}</p>
              <span v-if="selectionError === c.id" role="alert" class="kd-bs-notice">未能进入对话，请重试。</span>
              <div class="kd-bs-card-tags">
                <span v-for="t in shownTags(c.id)" :key="t" :title="t" class="kd-bs-mini-tag">{{ t }}</span>
              </div>
            </div>
          </article>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.kd-bs-modal {
  width: min(1080px, calc(100vw - 48px));
  max-height: min(88vh, 840px);
}
.kd-bs-total {
  font-size: var(--text-xs);
  font-weight: 500;
  color: var(--sv-ink-faint);
}
.kd-bs-body {
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-bs-body > * {
  flex: none;
}
.kd-bs-notice {
  color: var(--sv-ink);
  font-size: var(--text-sm);
  line-height: 1.6;
  overflow-wrap: anywhere;
}
.kd-bs-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}
.kd-bs-search {
  flex: 1 1 220px;
  min-height: 42px;
  min-width: 0;
  padding: var(--space-1-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink);
  font-size: var(--text-sm);
}
.kd-bs-sorts {
  display: inline-flex;
  flex-wrap: wrap;
  min-width: 0;
  gap: var(--space-1);
}
.kd-bs-pill,
.kd-bs-tag {
  min-height: 36px;
  max-width: 100%;
  overflow-wrap: anywhere;
  padding: var(--space-1) var(--space-2-5);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  cursor: pointer;
  transition: background var(--dur-fast) var(--ease-standard), border-color var(--dur-fast) var(--ease-standard);
}
.kd-bs-pill.active,
.kd-bs-tag.active {
  background: var(--sv-pink-deep);
  border-color: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}
.kd-bs-tags {
  display: flex;
  max-height: min(24dvh, 8rem);
  overflow-y: auto;
  padding: 3px;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}
.kd-bs-empty {
  padding: var(--space-8);
  text-align: center;
  font-size: var(--text-sm);
  color: var(--sv-ink-faint);
}
.kd-bs-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
  gap: var(--space-3-5);
}
.kd-bs-open {
  position: absolute;
  inset: 0;
  z-index: 1;
  cursor: pointer;
  border: 0;
  border-radius: inherit;
  background: transparent;
}
.kd-bs-open:focus-visible {
  outline: 3px solid var(--sv-pink-deep);
  outline-offset: -4px;
}
.kd-bs-open:disabled { cursor: default; }
.kd-bs-card {
  position: relative;
  isolation: isolate;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  transition: transform var(--dur-fast) var(--ease-out), border-color var(--dur-fast) var(--ease-standard), box-shadow var(--dur-fast) var(--ease-standard);
}
.kd-bs-card:hover {
  transform: translateY(-2px);
  border-color: var(--sv-pink-deep);
  box-shadow: var(--shadow-hover);
}
.kd-bs-card.active {
  border-color: var(--sv-pink-deep);
  box-shadow: var(--shadow-pink);
}
.kd-bs-cover {
  position: relative;
  aspect-ratio: 3 / 4;
  width: 100%;
  background: var(--sv-surface);
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}
.kd-bs-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.kd-bs-initial {
  font-size: var(--text-2xl);
  font-weight: 700;
  color: var(--sv-ink-soft);
}
.kd-bs-badge {
  position: absolute;
  padding: 0 var(--space-2);
  border-radius: 999px;
  font-size: var(--text-2xs);
  line-height: 1.8;
  backdrop-filter: blur(8px);
  -webkit-backdrop-filter: blur(8px);
}
.kd-bs-badge.pin {
  top: var(--space-2);
  right: var(--space-2);
  background: color-mix(in srgb, var(--sv-ink) 74%, transparent);
  color: var(--sv-white);
}
.kd-bs-badge.now {
  top: var(--space-2);
  left: var(--space-2);
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
  font-weight: 700;
}
.kd-bs-badge.stat {
  left: var(--space-2);
  bottom: var(--space-2);
  background: color-mix(in srgb, var(--sv-ink) 74%, transparent);
  color: var(--sv-white);
}
.kd-bs-detail-btn {
  position: absolute;
  z-index: 2;
  min-width: 48px;
  min-height: 38px;
  right: var(--space-2);
  bottom: var(--space-2);
  padding: 0 var(--space-2);
  border-radius: 999px;
  border: var(--bw-thin) solid color-mix(in srgb, var(--sv-white) 45%, transparent);
  background: color-mix(in srgb, var(--sv-ink) 78%, transparent);
  color: var(--sv-white);
  font-size: var(--text-2xs);
  line-height: 1.8;
  cursor: pointer;
  backdrop-filter: blur(8px);
  -webkit-backdrop-filter: blur(8px);
  transition: background var(--dur-fast) var(--ease-standard), border-color var(--dur-fast) var(--ease-standard);
}
.kd-bs-detail-btn:hover {
  background: var(--sv-pink-deep);
  border-color: var(--sv-pink-deep);
}
.kd-bs-info {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  padding: var(--space-2-5) var(--space-3);
}
.kd-bs-name-row {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-1-5);
}
.kd-bs-name {
  font-size: var(--text-sm);
  color: var(--sv-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.kd-bs-date {
  flex-shrink: 0;
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-bs-desc {
  margin: 0;
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
  line-height: 1.45;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.kd-bs-card-tags {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1);
  margin-top: var(--space-1);
}
.kd-bs-card-tags:empty { display: none; }
.kd-bs-mini-tag {
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  padding: 0 var(--space-1-5);
  border-radius: 999px;
  background: var(--sv-surface);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
}
@media (max-width: 767px) {
  .kd-bs-modal {
    width: 100%;
    max-height: none;
  }
  .kd-bs-badge.stat {
    left: 0;
    right: 0;
    bottom: 0;
    text-align: center;
    line-height: 2;
    border-radius: 0;
  }
  .kd-bs-detail-btn { bottom: calc(var(--space-2) + var(--text-2xs) * 2); }
  .kd-bs-name-row { flex-wrap: wrap; }
  .kd-bs-info { overflow-wrap: anywhere; }
  .kd-bs-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2-5);
  }
}
</style>
