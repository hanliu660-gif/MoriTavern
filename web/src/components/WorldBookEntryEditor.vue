<script setup lang="ts">
// 世界书条目编辑器（ST 风格紧凑折叠列表 + 高频/低频参数分层）：
// 契约：本组件只渲染单条条目，**不改 prop 对象**；所有字段变更以 patch(key, value)
// 上抛，由父组件写回草稿数组（角色卡内嵌 / 独立世界书共用）。
import { computed, ref, watch } from 'vue';
import type { WorldBookEntry } from '../api';

const props = withDefaults(
  defineProps<{
    entry: WorldBookEntry;
    index: number;
    total: number;
    /** 关键词占位文案（两套编辑器语义不同，由父级传入） */
    keysPlaceholder: string;
    /** 正则占位文案 */
    regexPlaceholder: string;
    /** 初始是否展开（列表场景默认折叠，新建或单测可传 true） */
    initialExpanded?: boolean;
    /** 父级「全部展开/全部折叠」联动信号（变化时同步本条目展开态） */
    expandAllSignal?: { expanded: boolean; tick: number } | null;
  }>(),
  {
    initialExpanded: true,
    expandAllSignal: null,
  },
);

const emit = defineEmits<{
  patch: [key: keyof WorldBookEntry, value: unknown];
  toggleConstant: [];
  move: [delta: -1 | 1];
  remove: [];
}>();

const POSITION_OPTIONS = [
  { value: 0, label: '0 (角色前 before_char)', short: '角色前' },
  { value: 1, label: '1 (角色后 after_char)', short: '角色后' },
  { value: 2, label: '2 (作者注前 ANTop)', short: 'AN前' },
  { value: 3, label: '3 (作者注后 ANBottom)', short: 'AN后' },
  { value: 4, label: '4 (@D 聊天流深度)', short: '@D' },
  { value: 5, label: '5 (示例对话前 EMTop)', short: '示例前' },
  { value: 6, label: '6 (示例对话后 EMBottom)', short: '示例后' },
  { value: 7, label: '7 (Outlet 宏槽)', short: 'Outlet' },
];

const ROLE_OPTIONS = [
  { value: null, label: '自动' },
  { value: 'system', label: '系统提示词' },
  { value: 'user', label: '用户' },
  { value: 'assistant', label: '角色' },
] as const;

const isExpanded = ref(props.initialExpanded);
const showAdvanced = ref(false);

watch(
  () => props.expandAllSignal?.tick,
  () => {
    if (props.expandAllSignal) {
      isExpanded.value = props.expandAllSignal.expanded;
    }
  },
);

function keysToText(keys: string[]): string {
  return (keys ?? []).join(', ');
}
function textToKeys(text: string): string[] {
  return text
    .split(/[,，、\n]/)
    .map((s) => s.trim())
    .filter(Boolean);
}
function textValue(ev: Event): string {
  return (ev.target as HTMLInputElement).value;
}
function numberValue(ev: Event): number | '' {
  const raw = (ev.target as HTMLInputElement).value;
  return raw === '' ? '' : Number(raw);
}
function sameKeys(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((v, i) => v === b[i]);
}

const keysDraft = ref(keysToText(props.entry.keys));
const secondaryDraft = ref(keysToText(props.entry.keys_secondary ?? []));
watch(
  () => props.entry.keys,
  (next) => {
    const list = next ?? [];
    if (!sameKeys(textToKeys(keysDraft.value), list)) keysDraft.value = keysToText(list);
  },
  { deep: true },
);
watch(
  () => props.entry.keys_secondary,
  (next) => {
    const list = next ?? [];
    if (!sameKeys(textToKeys(secondaryDraft.value), list)) secondaryDraft.value = keysToText(list);
  },
  { deep: true },
);

function patchText(key: keyof WorldBookEntry, ev: Event): void {
  emit('patch', key, textValue(ev));
}
function patchNumber(key: keyof WorldBookEntry, ev: Event): void {
  emit('patch', key, numberValue(ev));
}
function patchKeys(key: 'keys' | 'keys_secondary', ev: Event): void {
  const raw = textValue(ev);
  if (key === 'keys') keysDraft.value = raw;
  else secondaryDraft.value = raw;
  emit('patch', key, textToKeys(raw));
}
function patchPosition(ev: Event): void {
  emit('patch', 'position', Number((ev.target as HTMLSelectElement).value));
}
function patchRole(ev: Event): void {
  const v = (ev.target as HTMLSelectElement).value;
  emit('patch', 'role', v === '' ? null : (v as WorldBookEntry['role']));
}

const canMoveUp = computed(() => props.index > 0);
const canMoveDown = computed(() => props.index < props.total - 1);

/** 单条正文粗估 token（中文约 1.25 字/tok，英文约 4 字符/tok） */
const estTokens = computed(() => {
  const s = props.entry.content ?? '';
  if (!s.trim()) return 0;
  let ascii = 0;
  let nonAscii = 0;
  for (let i = 0; i < s.length; i++) {
    if (s.charCodeAt(i) < 128) ascii++;
    else nonAscii++;
  }
  return Math.max(1, Math.round(ascii / 4 + nonAscii * 0.8));
});

const positionShort = computed(() => {
  const found = POSITION_OPTIONS.find((p) => p.value === props.entry.position);
  if (!found) return `P${props.entry.position}`;
  return props.entry.position === 4 ? `@D${props.entry.depth ?? 4}` : found.short;
});

const advancedActiveCount = computed(() => {
  let n = 0;
  if ((props.entry.keys_secondary?.length ?? 0) > 0) n++;
  if (props.entry.use_regex && props.entry.regex) n++;
  if (props.entry.case_sensitive) n++;
  if (props.entry.use_probability && props.entry.probability !== 100) n++;
  if (props.entry.scan_depth != null) n++;
  if ((props.entry.sticky ?? 0) > 0 || (props.entry.cooldown ?? 0) > 0) n++;
  return n;
});
</script>

<template>
  <div class="sv-wb-entry wb-card" :class="{ 'wb-card-off': !entry.enabled }">
    <!-- 单行紧凑摘要栏：永不换行错位，红叉稳居最右侧 -->
    <div class="wb-summary-bar">
      <button
        type="button"
        class="wb-expand-btn"
        :aria-expanded="isExpanded"
        :title="isExpanded ? '收起编辑区' : '展开编辑条目'"
        @click="isExpanded = !isExpanded"
      >{{ isExpanded ? '▾' : '▸' }}</button>

      <button
        type="button"
        class="wb-lamp-btn"
        :class="entry.constant ? 'lamp-const' : 'lamp-trig'"
        :title="entry.constant ? '蓝灯常驻：每轮始终注入（点击切为关键词触发）' : '绿灯触发：命中关键词/正则时注入（点击切为常驻）'"
        @click="emit('toggleConstant')"
      >
        <span class="wb-lamp-dot" />
        <span>{{ entry.constant ? '常驻' : '触发' }}</span>
      </button>

      <button
        type="button"
        class="wb-title-trigger"
        @click="isExpanded = !isExpanded"
      >
        <span class="wb-title-name">{{ entry.comment?.trim() || '未命名条目' }}</span>
        <span v-if="!entry.constant && entry.keys?.length" class="wb-title-keys">
          {{ entry.keys.slice(0, 3).join(' / ') }}{{ entry.keys.length > 3 ? '…' : '' }}
        </span>
      </button>

      <span class="wb-pill-meta">{{ positionShort }}</span>
      <span class="wb-pill-meta sv-tnum">≈{{ estTokens }}t</span>

      <button
        type="button"
        class="sv-btn ghost sv-btn-sm wb-op-btn"
        :class="{ 'sv-btn-on': entry.enabled }"
        title="启用或停用该条目"
        @click="emit('patch', 'enabled', !entry.enabled)"
      >{{ entry.enabled ? '激活' : '停用' }}</button>
      <button type="button" class="sv-btn ghost sv-btn-sm wb-op-btn" title="上移" :disabled="!canMoveUp" @click="emit('move', -1)">↑</button>
      <button type="button" class="sv-btn ghost sv-btn-sm wb-op-btn" title="下移" :disabled="!canMoveDown" @click="emit('move', 1)">↓</button>
      <button type="button" class="sv-btn danger sv-btn-sm wb-op-btn" title="删除条目" @click="emit('remove')">✕</button>
    </div>

    <!-- 展开编辑区：高频常用字段在上，低频高级参数折叠在下 -->
    <div v-if="isExpanded" class="wb-body">
      <div class="wb-basic-grid">
        <div class="sv-wb-entry-fields">
          <label class="sv-wb-field-tag">名称</label>
          <input
            :value="entry.comment"
            type="text"
            class="sv-input sv-wb-comment"
            placeholder="条目名称"
            spellcheck="false"
            @input="patchText('comment', $event)"
          />
        </div>
        <div class="sv-wb-entry-fields">
          <label class="sv-wb-field-tag">位置</label>
          <select
            :value="entry.position"
            class="sv-wb-select wb-flex-1"
            title="注入位置（酒馆 position）"
            @change="patchPosition"
          >
            <option v-for="opt in POSITION_OPTIONS" :key="String(opt.value)" :value="opt.value">
              {{ opt.label }}
            </option>
          </select>
          <select
            :value="entry.role ?? ''"
            class="sv-wb-select"
            title="注入角色：自动 = 常驻走系统提示词、触发走用户/系统"
            @change="patchRole"
          >
            <option v-for="opt in ROLE_OPTIONS" :key="String(opt.value)" :value="opt.value ?? ''">
              {{ opt.label }}
            </option>
          </select>
          <template v-if="entry.position === 4">
            <label class="sv-wb-field-tag">深度</label>
            <input
              :value="entry.depth"
              type="number"
              min="0"
              class="sv-input sv-wb-num"
              title="聊天流倒数深度（@D）"
              placeholder="4"
              @input="patchNumber('depth', $event)"
            />
          </template>
        </div>
      </div>

      <div class="sv-wb-entry-fields">
        <label class="sv-wb-field-tag">关键词</label>
        <input
          :value="keysDraft"
          type="text"
          class="sv-input"
          :placeholder="entry.constant ? '常驻条目每轮始终注入，无需填写关键词' : keysPlaceholder"
          spellcheck="false"
          @input="patchKeys('keys', $event)"
        />
      </div>

      <textarea
        :value="entry.content"
        rows="5"
        class="sv-input sv-wb-entry-content"
        placeholder="注入内容（留空则该条不注入）"
        spellcheck="false"
        @input="patchText('content', $event)"
      />

      <!-- 低频高级参数折叠抽屉 -->
      <div class="wb-adv-toggle-row">
        <button
          type="button"
          class="wb-adv-toggle"
          @click="showAdvanced = !showAdvanced"
        >
          {{ showAdvanced ? '收起高级参数 ▴' : '高级参数（副关键词 / 正则 / 深度 / 概率 / 粘性） ▾' }}
          <span v-if="!showAdvanced && advancedActiveCount > 0" class="wb-adv-badge">
            已设 {{ advancedActiveCount }}
          </span>
        </button>
      </div>

      <div v-if="showAdvanced" class="wb-adv-box">
        <div class="sv-wb-entry-fields">
          <label class="sv-wb-field-tag">副关键词</label>
          <input
            :value="secondaryDraft"
            type="text"
            class="sv-input"
            placeholder="可选，与主关键词并列，命中其一即注入（酒馆 keysecondary）"
            spellcheck="false"
            @input="patchKeys('keys_secondary', $event)"
          />
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :class="{ 'sv-btn-on': entry.case_sensitive }"
            title="大小写敏感（酒馆 caseSensitive）"
            @click="emit('patch', 'case_sensitive', !entry.case_sensitive)"
          >{{ entry.case_sensitive ? 'Aa敏感' : 'Aa不敏' }}</button>
        </div>

        <div class="sv-wb-entry-fields">
          <label class="sv-wb-field-tag">正则</label>
          <input
            :value="entry.regex ?? ''"
            type="text"
            class="sv-input"
            :placeholder="regexPlaceholder"
            spellcheck="false"
            @input="patchText('regex', $event)"
          />
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :class="{ 'sv-btn-on': entry.use_regex }"
            title="启用正则匹配"
            :disabled="!entry.regex"
            @click="emit('patch', 'use_regex', !entry.use_regex)"
          >{{ entry.use_regex ? '正则开' : '正则关' }}</button>
        </div>

        <div class="sv-wb-entry-fields wb-adv-nums">
          <label class="sv-wb-field-tag">插入深度</label>
          <input
            :value="entry.depth"
            type="number"
            min="0"
            class="sv-input sv-wb-num"
            title="插入深度（酒馆 depth）：position=4 时从末尾算注入位置"
            placeholder="4"
            @input="patchNumber('depth', $event)"
          />
          <label class="sv-wb-field-tag">扫描窗口</label>
          <input
            :value="entry.scan_depth ?? ''"
            type="number"
            min="0"
            class="sv-input sv-wb-num"
            title="关键词扫描窗口（酒馆 scanDepth，0 = 全部）"
            placeholder="默认"
            @input="patchNumber('scan_depth', $event)"
          />
          <label class="sv-wb-field-tag">注入顺序</label>
          <input
            :value="entry.order"
            type="number"
            min="0"
            class="sv-input sv-wb-num"
            title="同位置内按此值从小到大排序（酒馆 order）"
            placeholder="100"
            @input="patchNumber('order', $event)"
          />
          <label class="sv-wb-field-tag">命中概率</label>
          <input
            :value="entry.probability"
            type="number"
            min="0"
            max="100"
            class="sv-input sv-wb-num"
            title="命中后按此百分比决定是否注入（酒馆 probability）"
            placeholder="100"
            @input="patchNumber('probability', $event)"
          />
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :class="{ 'sv-btn-on': entry.use_probability }"
            title="启用命中概率（100 = 恒注入）"
            @click="emit('patch', 'use_probability', !entry.use_probability)"
          >{{ entry.use_probability ? '概率开' : '概率关' }}</button>
        </div>

        <div class="sv-wb-entry-fields">
          <label class="sv-wb-field-tag">粘性</label>
          <input
            :value="entry.sticky"
            type="number"
            min="0"
            class="sv-input sv-wb-num"
            title="命中后接下来 N 轮持续注入（酒馆 sticky）"
            placeholder="0"
            @input="patchNumber('sticky', $event)"
          />
          <label class="sv-wb-field-tag">冷却</label>
          <input
            :value="entry.cooldown"
            type="number"
            min="0"
            class="sv-input sv-wb-num"
            title="触发后 N 轮内不再重复触发（酒馆 cooldown）"
            placeholder="0"
            @input="patchNumber('cooldown', $event)"
          />
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.wb-card {
  gap: var(--space-2);
  padding: var(--space-2);
}
.wb-card-off {
  opacity: 0.65;
}
.wb-summary-bar {
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  min-width: 0;
  flex-wrap: nowrap;
}
.wb-expand-btn {
  flex: none;
  border: none;
  background: transparent;
  color: var(--sv-ink-dim);
  cursor: pointer;
  padding: 0 var(--space-1);
  font-size: var(--text-xs);
}
.wb-lamp-btn {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: var(--space-1) var(--space-1-5);
  border-radius: var(--radius-sm);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  cursor: pointer;
}
.wb-lamp-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
}
.wb-lamp-btn.lamp-const .wb-lamp-dot {
  background: var(--sv-blue);
}
.wb-lamp-btn.lamp-trig .wb-lamp-dot {
  background: var(--sv-green);
}
.wb-title-trigger {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: var(--space-2);
  border: none;
  background: transparent;
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
  padding: 0;
}
.wb-title-name {
  font-size: var(--text-sm);
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-title-keys {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wb-pill-meta {
  flex: none;
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
  padding: 0 var(--space-1);
  white-space: nowrap;
}
.wb-op-btn {
  flex: none;
}
.wb-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding-top: var(--space-1-5);
  border-top: var(--bw-thin) solid var(--sv-line);
}
.wb-basic-grid {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.wb-flex-1 {
  flex: 1 1 auto;
  min-width: 0;
}
.wb-adv-toggle-row {
  display: flex;
  align-items: center;
}
.wb-adv-toggle {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  border: none;
  background: transparent;
  color: var(--sv-ink-dim);
  font-size: var(--text-xs);
  cursor: pointer;
  padding: 0;
}
.wb-adv-toggle:hover {
  color: var(--sv-ink);
}
.wb-adv-badge {
  color: var(--sv-blue);
  font-weight: 600;
}
.wb-adv-box {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  padding-top: var(--space-1-5);
  border-top: var(--bw-thin) dashed var(--sv-line);
}
.wb-adv-nums {
  flex-wrap: wrap;
}
</style>
