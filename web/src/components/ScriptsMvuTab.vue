<script setup lang="ts">
// 脚本与正则 · 页签 2「MVU 变量」：
// 只读可视化查看当前会话实时 MVU 状态树（stat_data）与 [InitVar] 种子数量，
// 零新增接口，直接读取 store.mvuVariables 与 store.initVarEntries。
import { computed, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';

interface FlatEntry {
  path: string;
  valueText: string;
  reason?: string;
}

interface MvuGroup {
  key: string;
  entries: FlatEntry[];
}

const store = useAppStore();
const { mvuVariables, initVarEntries, currentSessionId } = storeToRefs(store);

const query = ref('');
const collapsedGroups = ref<Record<string, boolean>>({});
const copyHint = ref('');

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

/** 识别 MVU 经典的 [值, 原因] 包装结构 */
function unwrapTuple(v: unknown): { value: unknown; reason?: string } {
  if (Array.isArray(v) && v.length === 2 && typeof v[1] === 'string' && !Array.isArray(v[0])) {
    return { value: v[0], reason: v[1] };
  }
  return { value: v };
}

function formatPrimitive(v: unknown): string {
  if (v === null) return 'null';
  if (v === undefined) return 'undefined';
  if (typeof v === 'string') return v;
  if (typeof v === 'number' || typeof v === 'boolean') return String(v);
  try {
    return JSON.stringify(v);
  } catch {
    return String(v);
  }
}

function flattenNode(node: unknown, prefix = '', out: FlatEntry[] = []): FlatEntry[] {
  const unwrapped = unwrapTuple(node);
  if (isPlainObject(unwrapped.value)) {
    const keys = Object.keys(unwrapped.value).filter((k) => k !== '$meta');
    if (keys.length === 0 && prefix) {
      out.push({ path: prefix, valueText: '{}', reason: unwrapped.reason });
      return out;
    }
    for (const k of keys) {
      const nextPath = prefix ? `${prefix}.${k}` : k;
      flattenNode(unwrapped.value[k], nextPath, out);
    }
    return out;
  }
  out.push({
    path: prefix || '值',
    valueText: formatPrimitive(unwrapped.value),
    reason: unwrapped.reason,
  });
  return out;
}

const groups = computed<MvuGroup[]>(() => {
  const stat = mvuVariables.value?.stat_data;
  if (!isPlainObject(stat)) return [];
  const out: MvuGroup[] = [];
  for (const key of Object.keys(stat)) {
    if (key === '$meta') continue;
    const entries = flattenNode(stat[key]);
    out.push({ key, entries });
  }
  return out;
});

const visibleGroups = computed<MvuGroup[]>(() => {
  const kw = query.value.trim().toLowerCase();
  if (!kw) return groups.value;
  const out: MvuGroup[] = [];
  for (const g of groups.value) {
    if (g.key.toLowerCase().includes(kw)) {
      out.push(g);
      continue;
    }
    const matched = g.entries.filter(
      (e) =>
        e.path.toLowerCase().includes(kw) ||
        e.valueText.toLowerCase().includes(kw) ||
        (e.reason ?? '').toLowerCase().includes(kw),
    );
    if (matched.length > 0) out.push({ key: g.key, entries: matched });
  }
  return out;
});

const initVarCount = computed<number>(() => Object.keys(initVarEntries.value ?? {}).length);
const lorebookInitCount = computed<number>(
  () => Object.keys(mvuVariables.value?.initialized_lorebooks ?? {}).length,
);

function toggleGroup(key: string): void {
  collapsedGroups.value = {
    ...collapsedGroups.value,
    [key]: !collapsedGroups.value[key],
  };
}

function setAllCollapsed(collapsed: boolean): void {
  const next: Record<string, boolean> = {};
  for (const g of groups.value) next[g.key] = collapsed;
  collapsedGroups.value = next;
}

async function copyJson(): Promise<void> {
  try {
    const text = JSON.stringify(mvuVariables.value?.stat_data ?? {}, null, 2);
    await navigator.clipboard.writeText(text);
    copyHint.value = '已复制 stat_data JSON';
    setTimeout(() => {
      if (copyHint.value === '已复制 stat_data JSON') copyHint.value = '';
    }, 2200);
  } catch {
    copyHint.value = '复制失败（当前环境不支持剪贴板）';
  }
}
</script>

<template>
  <div class="mvu-wrap">
    <!-- 状态总览条 -->
    <div class="mvu-summary">
      <div class="mvu-summary-left">
        <span class="sv-tag" :class="{ 'sv-tag-on': groups.length > 0 }">
          {{ groups.length > 0 ? `已激活 · ${groups.length} 组变量` : '未检测到 MVU 变量' }}
        </span>
        <span v-if="initVarCount > 0" class="sv-tag sv-tag-muted">InitVar 种子 {{ initVarCount }} 条</span>
        <span v-if="lorebookInitCount > 0" class="sv-tag sv-tag-muted">已初始化世界书 {{ lorebookInitCount }}</span>
      </div>
      <div class="mvu-summary-ops">
        <button v-if="groups.length > 0" type="button" class="sv-btn ghost sv-btn-sm" @click="setAllCollapsed(false)">
          全部展开
        </button>
        <button v-if="groups.length > 0" type="button" class="sv-btn ghost sv-btn-sm" @click="setAllCollapsed(true)">
          全部折叠
        </button>
        <button v-if="groups.length > 0" type="button" class="sv-btn ghost sv-btn-sm" @click="copyJson">
          复制 JSON
        </button>
      </div>
    </div>

    <div v-if="copyHint" class="sv-feedback ok">{{ copyHint }}</div>

    <!-- 搜索栏 -->
    <div v-if="groups.length > 0" class="sv-inp-row">
      <input
        v-model="query"
        type="search"
        class="sv-input"
        placeholder="搜索变量名、数值或变动说明…"
        spellcheck="false"
      />
    </div>

    <!-- 空态 -->
    <div v-if="groups.length === 0" class="sv-empty" style="padding: var(--space-5) var(--space-3)">
      <p style="font-size: 12px; margin: 0">
        {{ currentSessionId ? '当前会话尚未写入 MVU 变量。' : '请先进入一个会话以查看实时 MVU 变量。' }}
      </p>
      <p style="font-size: 11px; margin: var(--space-1-5) 0 0">
        使用带 <code>[InitVar]</code> 世界书或 <code>&lt;UpdateVariable&gt;</code> 指令的角色卡对话后，状态树会自动同步显示在这里。
      </p>
    </div>

    <div v-else-if="visibleGroups.length === 0" class="sv-empty" style="padding: var(--space-4) var(--space-3)">
      <p style="font-size: 12px; margin: 0">没有匹配「{{ query }}」的 MVU 变量项。</p>
    </div>

    <!-- 分组变量树 -->
    <div v-else class="mvu-groups">
      <div v-for="g in visibleGroups" :key="g.key" class="mvu-group">
        <button type="button" class="mvu-group-head" @click="toggleGroup(g.key)">
          <span class="mvu-group-title">{{ collapsedGroups[g.key] ? '▸' : '▾' }} {{ g.key }}</span>
          <span class="sv-tag sv-tag-muted">{{ g.entries.length }} 项</span>
        </button>
        <div v-if="!collapsedGroups[g.key]" class="mvu-entries">
          <div v-for="entry in g.entries" :key="`${g.key}:${entry.path}`" class="mvu-entry">
            <div class="mvu-entry-key">{{ entry.path }}</div>
            <div class="mvu-entry-val">
              <span class="mvu-val-text">{{ entry.valueText }}</span>
              <span v-if="entry.reason" class="mvu-val-reason">{{ entry.reason }}</span>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.mvu-wrap {
  display: flex;
  flex-direction: column;
  gap: var(--space-2-5);
}
.mvu-summary {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
}
.mvu-summary-left,
.mvu-summary-ops {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
}
.mvu-groups {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.mvu-group {
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface);
  overflow: hidden;
}
.mvu-group-head {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border: none;
  background: transparent;
  color: var(--sv-ink);
  cursor: pointer;
  text-align: left;
}
.mvu-group-title {
  font-size: var(--text-sm);
  font-weight: 700;
}
.mvu-entries {
  border-top: var(--bw-thin) solid var(--sv-line);
  padding: var(--space-2) var(--space-3);
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.mvu-entry {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-2);
  padding-bottom: var(--space-1-5);
  border-bottom: var(--bw-thin) dashed var(--sv-line);
}
.mvu-entry:last-child {
  padding-bottom: 0;
  border-bottom: none;
}
.mvu-entry-key {
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
  font-family: var(--font-mono);
}
.mvu-entry-val {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: var(--space-0-5);
  max-width: 100%;
}
.mvu-val-text {
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--sv-ink);
  word-break: break-word;
}
.mvu-val-reason {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
</style>
