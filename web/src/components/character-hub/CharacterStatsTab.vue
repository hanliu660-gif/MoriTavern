<script setup lang="ts">
// 角色档案中心 · 页签 1「存档与统计」：
// 游玩时长 / 聊天总字数 / 互动消息数三格 KPI + 角色/用户双色比例条 + 全部聊天记录/分支卡片
import type { CharacterOverview, CharacterSessionSummary } from '../../api/characterHub';
import {
  formatPlaytime,
  formatRelativeTime,
  formatStorageBytes,
  formatWordCount,
  formatWordCountCompact,
} from './hubFormat';

const props = defineProps<{
  overview: CharacterOverview | null;
  loading: boolean;
  currentSessionId: string | null;
  isCurrentCharacter: boolean;
}>();

const emit = defineEmits<{
  (e: 'refresh'): void;
  (e: 'new-session'): void;
  (e: 'open-session', sessionId: string): void;
  (e: 'rename-session', session: CharacterSessionSummary): void;
  (e: 'delete-session', session: CharacterSessionSummary): void;
  (e: 'export-session', session: CharacterSessionSummary, format: 'html' | 'md'): void;
}>();

function isActiveSession(s: CharacterSessionSummary): boolean {
  return props.isCurrentCharacter && props.currentSessionId === s.id;
}
</script>

<template>
  <div class="kd-hub-tab-wrap">
    <!-- 1. 游玩与字数统计卡 -->
    <section class="kd-hub-stats-card" aria-label="游玩与字数统计">
      <div class="kd-hub-sec-head">
        <span class="kd-hub-sec-title">
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M18 20V10M12 20V4M6 20v-6" />
          </svg>
          游玩与字数统计
        </span>
        <button
          type="button"
          class="kd-hub-scan-btn"
          :disabled="loading"
          @click="emit('refresh')"
        >
          <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" :class="{ spinning: loading }" aria-hidden="true">
            <path d="M21 12a9 9 0 1 1-2.64-6.36L21 8" />
            <path d="M21 3v5h-5" />
          </svg>
          {{ loading ? '扫描中…' : '扫描统计' }}
        </button>
      </div>

      <div class="kd-hub-kpi-grid">
        <div class="kd-hub-kpi">
          <strong class="kd-hub-kpi-val sv-tnum">
            {{ overview ? formatPlaytime(overview.stats.playtime_seconds) : '—' }}
          </strong>
          <span class="kd-hub-kpi-lbl">累计游玩时长</span>
        </div>
        <div class="kd-hub-kpi">
          <strong class="kd-hub-kpi-val sv-tnum">
            {{ overview ? formatWordCount(overview.stats.total_chars) : '—' }}
          </strong>
          <span class="kd-hub-kpi-lbl">聊天总字数</span>
        </div>
        <div class="kd-hub-kpi">
          <strong class="kd-hub-kpi-val sv-tnum">
            {{ overview ? `${overview.stats.message_count} 条消息` : '—' }}
          </strong>
          <span class="kd-hub-kpi-lbl">互动消息数</span>
        </div>
      </div>

      <div class="kd-hub-ratio-block">
        <div
          class="kd-hub-ratio-bar"
          role="img"
          :aria-label="overview ? `角色占比 ${overview.stats.assistant_ratio}%，用户占比 ${overview.stats.user_ratio}%` : '字数占比'"
        >
          <span
            class="kd-hub-ratio-char"
            :style="{ width: `${overview && overview.stats.total_chars > 0 ? overview.stats.assistant_ratio : 50}%` }"
          />
          <span
            class="kd-hub-ratio-user"
            :style="{ width: `${overview && overview.stats.total_chars > 0 ? overview.stats.user_ratio : 50}%` }"
          />
        </div>
        <div class="kd-hub-ratio-legend sv-tnum">
          <span class="kd-hub-legend-item">
            <i class="kd-hub-dot char" aria-hidden="true" />
            角色 {{ overview?.stats.assistant_ratio ?? 0 }}%
            ({{ formatWordCountCompact(overview?.stats.assistant_chars ?? 0) }})
          </span>
          <span class="kd-hub-legend-item">
            <i class="kd-hub-dot user" aria-hidden="true" />
            用户 {{ overview?.stats.user_ratio ?? 0 }}%
            ({{ formatWordCountCompact(overview?.stats.user_chars ?? 0) }})
          </span>
        </div>
      </div>
    </section>

    <!-- 2. 全部聊天记录 / 分支 -->
    <section class="kd-hub-sessions-sec" aria-label="全部聊天记录与分支">
      <div class="kd-hub-sec-head">
        <span class="kd-hub-sec-title">
          全部聊天记录 / 分支（{{ overview?.sessions.length ?? 0 }}）
        </span>
        <button type="button" class="kd-hub-new-btn" @click="emit('new-session')">
          ＋ 新开对话
        </button>
      </div>

      <div v-if="loading && !overview" class="kd-hub-empty">正在扫描会话存档…</div>
      <div v-else-if="!overview || overview.sessions.length === 0" class="kd-hub-empty">
        暂无聊天记录，点右上角「＋ 新开对话」即可开启第一条剧情线。
      </div>

      <div v-else class="kd-hub-sess-list">
        <article
          v-for="s in overview.sessions"
          :key="s.id"
          class="kd-hub-sess-card"
          :class="{ active: isActiveSession(s) }"
        >
          <div class="kd-hub-sess-top">
            <button
              type="button"
              class="kd-hub-sess-title-btn"
              @click="emit('open-session', s.id)"
            >
              <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="kd-hub-sess-ico" aria-hidden="true">
                <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
              </svg>
              <span class="kd-hub-sess-name">{{ s.title || '新会话' }}</span>
              <span v-if="isActiveSession(s)" class="kd-hub-pill active">当前</span>
              <span v-else-if="s.is_latest" class="kd-hub-pill latest">默认最新</span>
              <span v-if="s.starred" class="kd-hub-pill star" title="星标结局">★</span>
              <span v-if="s.branch_label" class="kd-hub-pill branch">{{ s.branch_label }}</span>
            </button>
            <div class="kd-hub-sess-ops">
              <button
                type="button"
                class="kd-hub-op-btn"
                title="重命名存档"
                aria-label="重命名存档"
                @click.stop="emit('rename-session', s)"
              >
                <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M12 20h9" />
                  <path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4z" />
                </svg>
              </button>
              <button
                type="button"
                class="kd-hub-op-btn"
                title="导出干净阅读 HTML"
                aria-label="导出干净阅读版"
                @click.stop="emit('export-session', s, 'html')"
              >
                <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
                  <polyline points="7 10 12 15 17 10" />
                  <line x1="12" y1="15" x2="12" y2="3" />
                </svg>
              </button>
              <button
                type="button"
                class="kd-hub-op-btn danger"
                title="删除此存档"
                aria-label="删除此存档"
                @click.stop="emit('delete-session', s)"
              >
                <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M3 6h18" />
                  <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                  <path d="M10 11v6M14 11v6" />
                  <path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" />
                </svg>
              </button>
            </div>
          </div>

          <button
            type="button"
            class="kd-hub-sess-body-btn"
            @click="emit('open-session', s.id)"
          >
            <p class="kd-hub-sess-excerpt">
              {{ s.last_excerpt || '暂无消息正文，点击进入对话继续书写。' }}
            </p>
            <div class="kd-hub-sess-meta sv-tnum">
              <span class="kd-hub-sess-meta-left">
                <span>{{ s.message_count }} 条消息</span>
                <span>{{ formatWordCountCompact(s.char_count) }}</span>
                <span>{{ formatStorageBytes(s.storage_bytes) }}</span>
              </span>
              <span class="kd-hub-sess-time">{{ formatRelativeTime(s.updated_at) }}</span>
            </div>
          </button>
        </article>
      </div>
    </section>
  </div>
</template>

<style scoped>
.kd-hub-tab-wrap {
  display: flex;
  flex-direction: column;
  gap: var(--space-3-5);
}
.kd-hub-stats-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  padding: var(--space-3-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
}
.kd-hub-sec-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-hub-sec-title {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  font-size: var(--text-sm);
  font-weight: 700;
  color: var(--sv-ink);
}
.kd-hub-scan-btn {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: var(--space-1) var(--space-2);
  border: var(--bw-thin) solid transparent;
  border-radius: var(--radius);
  background: transparent;
  color: var(--sv-ink-dim);
  font-size: var(--text-xs);
  cursor: pointer;
  transition: color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-hub-scan-btn:hover:not(:disabled) {
  color: var(--sv-ink);
  background: var(--sv-surface-elevated);
}
.kd-hub-scan-btn:disabled {
  opacity: 0.6;
  cursor: wait;
}
.spinning {
  animation: kd-hub-spin var(--dur-pulse) linear infinite;
}
@keyframes kd-hub-spin {
  to {
    transform: rotate(360deg);
  }
}
.kd-hub-kpi-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: var(--space-2);
}
.kd-hub-kpi {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
}
.kd-hub-kpi-val {
  font-size: var(--text-md);
  font-weight: 700;
  color: var(--sv-ink-supreme);
  line-height: 1.25;
  overflow: hidden;
  text-overflow: ellipsis;
}
.kd-hub-kpi-lbl {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
  line-height: 1.3;
}
.kd-hub-ratio-block {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.kd-hub-ratio-bar {
  display: flex;
  width: 100%;
  height: 8px;
  overflow: hidden;
  border-radius: 999px;
  background: var(--sv-line);
}
.kd-hub-ratio-char {
  display: block;
  height: 100%;
  background: var(--sv-pink-deep);
  transition: width var(--dur-normal) var(--ease-out);
}
.kd-hub-ratio-user {
  display: block;
  height: 100%;
  background: var(--sv-green);
  transition: width var(--dur-normal) var(--ease-out);
}
.kd-hub-ratio-legend {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
}
.kd-hub-legend-item {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
}
.kd-hub-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex: none;
}
.kd-hub-dot.char {
  background: var(--sv-pink-deep);
}
.kd-hub-dot.user {
  background: var(--sv-green);
}
.kd-hub-sessions-sec {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
}
.kd-hub-new-btn {
  padding: var(--space-1) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-hub-new-btn:hover {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-hub-empty {
  padding: var(--space-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
  text-align: center;
  font-size: var(--text-sm);
  color: var(--sv-ink-faint);
}
.kd-hub-sess-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
}
.kd-hub-sess-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-hub-sess-card:hover {
  border-color: var(--sv-pink-deep);
  background: var(--sv-surface-elevated);
}
.kd-hub-sess-card.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.kd-hub-sess-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.kd-hub-sess-title-btn {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
}
.kd-hub-sess-ico {
  flex: none;
  color: var(--sv-ink-faint);
}
.kd-hub-sess-name {
  font-size: var(--text-sm);
  font-weight: 700;
  color: var(--sv-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.kd-hub-pill {
  flex: none;
  padding: 0 var(--space-1-5);
  border-radius: 999px;
  font-size: var(--text-2xs);
  line-height: 1.65;
  font-weight: 600;
}
.kd-hub-pill.active {
  background: var(--sv-pink-deep);
  color: var(--sv-accent-fg);
}
.kd-hub-pill.latest {
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink-soft);
}
.kd-hub-pill.star {
  color: var(--sv-amber);
}
.kd-hub-pill.branch {
  border: var(--bw-thin) solid var(--sv-pink-medium);
  color: var(--sv-pink-deep);
}
.kd-hub-sess-ops {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
}
.kd-hub-op-btn {
  width: 28px;
  height: 28px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: var(--bw-thin) solid transparent;
  border-radius: var(--radius);
  background: transparent;
  color: var(--sv-ink-faint);
  cursor: pointer;
  transition: color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard), border-color var(--dur-fast) var(--ease-standard);
}
.kd-hub-op-btn:hover {
  color: var(--sv-ink);
  background: var(--sv-white);
  border-color: var(--sv-line-strong);
}
.kd-hub-op-btn.danger:hover {
  color: var(--sv-red);
  border-color: var(--sv-red);
}
.kd-hub-sess-body-btn {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  width: 100%;
  padding: 0;
  border: 0;
  background: transparent;
  text-align: left;
  cursor: pointer;
}
.kd-hub-sess-excerpt {
  margin: 0;
  font-size: var(--text-xs);
  line-height: var(--lh-body);
  color: var(--sv-ink-dim);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}
.kd-hub-sess-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-hub-sess-meta-left {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2-5);
}
.kd-hub-sess-time {
  flex: none;
}
@media (max-width: 520px) {
  .kd-hub-kpi {
    padding: var(--space-2) var(--space-2);
  }
  .kd-hub-kpi-val {
    font-size: var(--text-base);
  }
}
</style>
