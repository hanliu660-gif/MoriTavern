<script setup lang="ts">
// 自定义主题会话列表抽屉：替代手机原生 <select> 单选圆圈弹窗，
// 点击顶栏角色名呼出，支持一键切换、新建会话、✏️ 重命名、✕ 删除。
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import type { SessionInfo } from '../api';
import { askConfirm, askPrompt, showToast } from '../composables/useFeedback';

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'open-greeting-picker', mode: 'new' | 'switch'): void;
}>();

const store = useAppStore();
const { currentSessionId, currentCharacterId, currentCharacterName, sessions, currentGreetings, generating } =
  storeToRefs(store);

const searchQuery = ref('');

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) searchQuery.value = '';
  },
);

function formatTime(raw: string): string {
  const d = new Date(raw);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleString('zh-CN', {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  });
}

function sessionMessageCount(s: SessionInfo): number | null {
  if ('message_count' in s && typeof s.message_count === 'number' && Number.isFinite(s.message_count)) {
    return s.message_count;
  }
  return null;
}

const filteredSessions = computed(() => {
  const q = searchQuery.value.trim().toLowerCase();
  if (!q) return sessions.value;
  return sessions.value.filter((s) => {
    const title = (s.title || '新会话').toLowerCase();
    const updated = formatTime(s.updated_at).toLowerCase();
    const rawDate = (s.updated_at || '').toLowerCase();
    return title.includes(q) || updated.includes(q) || rawDate.includes(q);
  });
});

async function onSelectSession(s: SessionInfo): Promise<void> {
  if (s.id !== currentSessionId.value) {
    await store.switchSession(s.id);
  }
  emit('close');
}

function onNewSession(): void {
  emit('close');
  if (currentGreetings.value.length > 1) {
    emit('open-greeting-picker', 'new');
  } else {
    void store.newSession();
  }
}

async function onRename(s: SessionInfo): Promise<void> {
  const next = await askPrompt({
    title: '重命名会话',
    message: '为这条剧情线起个容易记住的名字：',
    defaultValue: s.title || '',
    placeholder: '例如：雨夜重逢 / 学院支线',
    confirmText: '保存',
  });
  if (!next || !next.trim() || next.trim() === s.title) return;
  try {
    await store.renameSession(s.id, next.trim());
    showToast('已更新会话标题', 'success');
  } catch (e: unknown) {
    showToast(`重命名失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

async function onDelete(s: SessionInfo): Promise<void> {
  if (generating.value) {
    showToast('当前正在生成回复，请稍后再删除会话', 'info');
    return;
  }
  const ok = await askConfirm({
    title: '删除会话',
    message: `确认删除会话「${s.title || '未命名会话'}」吗？该会话下的聊天记录将被永久删除。`,
    confirmText: '确认删除',
    danger: true,
  });
  if (!ok) return;
  try {
    await store.deleteSession(s.id);
    showToast('已删除会话', 'success');
  } catch (e: unknown) {
    showToast(`删除失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

function onKeydown(e: KeyboardEvent): void {
  if (props.open && e.key === 'Escape') {
    emit('close');
  }
}

onMounted(() => {
  document.addEventListener('keydown', onKeydown);
});
onBeforeUnmount(() => {
  document.removeEventListener('keydown', onKeydown);
});
</script>

<template>
  <Transition name="sv-fade">
    <div v-if="props.open" class="sv-sess-mask" @click.self="emit('close')">
      <div class="sv-sess-sheet" role="dialog" aria-modal="true" aria-label="会话列表">
        <div class="sv-sess-head">
          <div class="sv-sess-head-text">
            <span class="sv-sess-title truncate">{{ currentCharacterName || '会话列表' }}</span>
            <span class="sv-sess-count sv-tnum">
              {{
                searchQuery.trim()
                  ? `匹配 ${filteredSessions.length} / ${sessions.length} 条`
                  : `${sessions.length} 条会话`
              }}
            </span>
          </div>
          <div class="sv-sess-head-actions">
            <button
              v-if="currentCharacterId"
              type="button"
              class="sv-btn primary sv-btn-sm sv-sess-new-btn"
              @click="onNewSession"
            >
              ＋ 新建
            </button>
            <button type="button" class="sv-icon-btn" aria-label="关闭会话列表" @click="emit('close')">✕</button>
          </div>
        </div>

        <div v-if="sessions.length >= 6" class="sv-sess-search-wrap">
          <input
            v-model="searchQuery"
            type="text"
            class="sv-sess-search"
            :placeholder="`按标题或日期搜索（共 ${sessions.length} 条）…`"
            aria-label="搜索会话"
          />
          <button
            v-if="searchQuery"
            type="button"
            class="sv-sess-search-clear"
            aria-label="清空搜索"
            @click="searchQuery = ''"
          >✕</button>
        </div>

        <div class="sv-sess-list">
          <div v-if="sessions.length === 0" class="sv-sess-empty">
            暂无会话，点击上方「＋ 新建」开始聊天。
          </div>
          <div v-else-if="filteredSessions.length === 0" class="sv-sess-empty">
            没有匹配的会话，试试换个关键词。
          </div>
          <div
            v-for="s in filteredSessions"
            :key="s.id"
            class="sv-sess-row"
            :class="{ active: s.id === currentSessionId }"
          >
            <button
              type="button"
              class="sv-sess-main"
              @click="onSelectSession(s)"
            >
              <span class="sv-sess-name-row">
                <span class="sv-sess-name">{{ s.title || '新会话' }}</span>
                <span v-if="s.id === currentSessionId" class="sv-sess-badge">✓ 当前</span>
              </span>
              <span class="sv-sess-meta sv-tnum">
                <span>{{ formatTime(s.updated_at) }}</span>
                <span v-if="sessionMessageCount(s) !== null">· {{ sessionMessageCount(s) }} 条消息</span>
              </span>
            </button>
            <div class="sv-sess-ops">
              <button
                type="button"
                class="sv-sess-op-btn"
                title="编辑会话标题"
                aria-label="编辑会话标题"
                @click.stop="onRename(s)"
              >
                <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M12 20h9" />
                  <path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4 12.5-12.5z" />
                </svg>
              </button>
              <button
                type="button"
                class="sv-sess-op-btn danger"
                title="删除此会话"
                aria-label="删除此会话"
                @click.stop="onDelete(s)"
              >
                <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M3 6h18" />
                  <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                  <path d="M10 11v6M14 11v6" />
                  <path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" />
                </svg>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.sv-sess-mask {
  position: fixed;
  inset: 0;
  z-index: 60;
  background: rgba(0, 0, 0, 0.42);
  display: flex;
  align-items: flex-end;
  justify-content: center;
  padding: 0;
}
.sv-sess-sheet {
  width: 100%;
  max-width: 520px;
  max-height: 76dvh;
  display: flex;
  flex-direction: column;
  background: var(--sv-surface-elevated);
  border-top: 1px solid var(--sv-line-strong);
  border-radius: 16px 16px 0 0;
  box-shadow: var(--shadow-modal);
  padding: var(--space-3) var(--space-3-5) calc(var(--space-3-5) + var(--safe-bottom, 0px));
  gap: var(--space-2-5);
}
@media (min-width: 768px) {
  .sv-sess-mask {
    align-items: center;
    padding: var(--space-4);
  }
  .sv-sess-sheet {
    width: min(560px, 92vw);
    max-width: 560px;
    max-height: 78vh;
    border: 1px solid var(--sv-line-strong);
    border-radius: var(--radius);
    padding: var(--space-4);
  }
}
.sv-sess-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding-bottom: var(--space-2);
  border-bottom: 1px solid var(--sv-line);
}
.sv-sess-head-text {
  min-width: 0;
  display: flex;
  align-items: baseline;
  gap: var(--space-2);
}
.sv-sess-title {
  font-size: var(--text-md);
  font-weight: 700;
  color: var(--sv-ink);
}
.sv-sess-count {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
  flex: none;
}
.sv-sess-head-actions {
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  flex: none;
}
.sv-sess-new-btn {
  white-space: nowrap;
  height: 36px;
  min-height: 36px;
  padding: 0 12px;
}
.sv-sess-head-actions .sv-icon-btn {
  width: 36px;
  height: 36px;
  min-width: 36px;
  min-height: 36px;
  padding: 0;
}
.sv-sess-search-wrap {
  position: relative;
  display: flex;
  align-items: center;
  flex: none;
}
.sv-sess-search {
  width: 100%;
  height: 34px;
  padding: 0 var(--space-6) 0 var(--space-2-5);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-white);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  outline: none;
  transition: border-color var(--dur-fast) var(--ease-standard);
}
.sv-sess-search:focus {
  border-color: var(--sv-pink-deep);
}
.sv-sess-search-clear {
  position: absolute;
  right: var(--space-1-5);
  border: 0;
  background: transparent;
  color: var(--sv-ink-faint);
  font-size: var(--text-xs);
  cursor: pointer;
  padding: var(--space-1);
}
.sv-sess-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.sv-sess-empty {
  padding: var(--space-5) var(--space-2);
  text-align: center;
  font-size: var(--text-sm);
  color: var(--sv-ink-dim);
}
.sv-sess-row {
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  border: 1px solid var(--sv-line);
  border-radius: var(--radius);
  background: var(--sv-surface);
  padding: 2px var(--space-1-5) 2px 0;
  transition: border-color var(--dur-fast) var(--ease-out), background var(--dur-fast) var(--ease-out);
}
.sv-sess-row.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.sv-sess-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 2px;
  padding: var(--space-2) var(--space-2-5);
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}
.sv-sess-name-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
}
.sv-sess-name {
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--sv-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sv-sess-badge {
  flex: none;
  font-size: 10px;
  font-weight: 700;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}
.sv-sess-meta {
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.sv-sess-ops {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: none;
}
.sv-sess-op-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border: 1px solid transparent;
  border-radius: var(--radius);
  background: transparent;
  color: var(--sv-ink-dim);
  cursor: pointer;
  transition: background var(--dur-fast), color var(--dur-fast), border-color var(--dur-fast);
}
.sv-sess-op-btn:hover,
.sv-sess-op-btn:active {
  background: var(--sv-white);
  border-color: var(--sv-line-strong);
  color: var(--sv-ink);
}
.sv-sess-op-btn.danger:hover,
.sv-sess-op-btn.danger:active {
  color: var(--sv-red);
  border-color: var(--sv-red);
}
</style>
