<script setup lang="ts">
// 自定义模型选择器（替代原生 <select>）：
// - 桌面端：向上平滑展开的磨砂弹层（sv-pop），自带模型搜索与键盘上下导航；
// - 移动端：原生 App 级底部抽屉 Sheet（sv-sheet），彻底告别老旧 Android 白底单选框，
//   完美适配深/浅色与六大世界观主题，支持搜索过滤与安全区底部融合。
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useDialogFocus } from '../composables/useDialogFocus';

const props = withDefaults(defineProps<{
  modelValue: string;
  models: readonly string[];
  disabled?: boolean;
  /** 移动端抽屉开关；未传时自动按视口宽度 <= 767px 判定 */
  narrow?: boolean;
  /** 桌面端弹层方向：up（底栏聊天输入默认）/ down / auto（按视口余量自动翻转） */
  placement?: 'up' | 'down' | 'auto';
  /** 是否允许选择空值（如副 API 留空跟随连接默认） */
  allowEmpty?: boolean;
  /** allowEmpty 为 true 时的空值展示文案 */
  emptyLabel?: string;
  /** 未选模型时的触发按钮占位文案 */
  placeholder?: string;
  /** 表单模式：在桌面与移动端均保持与 .sv-select 一致的边框与高度 */
  formField?: boolean;
}>(), {
  disabled: false,
  narrow: undefined,
  placement: 'up',
  allowEmpty: false,
  emptyLabel: '留空（跟随默认）',
  placeholder: '— 模型 —',
  formField: false,
});

const emit = defineEmits<{
  (e: 'select', value: string): void;
  (e: 'update:modelValue', value: string): void;
}>();

const open = ref(false);
const sheet = ref<HTMLElement | null>(null);
useDialogFocus(sheet, close);
const query = ref('');
const highlightIdx = ref(0);
const wrapRef = ref<HTMLElement | null>(null);
const searchRef = ref<HTMLInputElement | null>(null);
const listRef = ref<HTMLElement | null>(null);
const autoNarrow = ref(typeof window !== 'undefined' ? window.innerWidth <= 767 : false);
const effectiveNarrow = computed(() => (props.narrow !== undefined ? props.narrow : autoNarrow.value));
const resolvedDirection = ref<'up' | 'down'>(props.placement === 'down' ? 'down' : 'up');

interface PickerOption {
  value: string;
  label: string;
  isEmpty?: boolean;
}

const allModels = computed(() =>
  [...new Set([props.modelValue, ...props.models].filter(Boolean))],
);

const allOptions = computed<PickerOption[]>(() => {
  const list: PickerOption[] = allModels.value.map((m) => ({ value: m, label: m }));
  if (props.allowEmpty) {
    list.unshift({ value: '', label: props.emptyLabel, isEmpty: true });
  }
  return list;
});

const filteredOptions = computed<PickerOption[]>(() => {
  const q = query.value.trim().toLowerCase();
  if (!q) return allOptions.value;
  return allOptions.value.filter(
    (o) => o.label.toLowerCase().includes(q) || o.value.toLowerCase().includes(q),
  );
});

const showSearch = computed(() => effectiveNarrow.value || allModels.value.length > 6);
const displayLabel = computed(() => {
  if (props.modelValue) return props.modelValue;
  if (props.allowEmpty) return props.emptyLabel;
  return props.placeholder;
});

function computeDirection(): 'up' | 'down' {
  if (props.placement === 'up' || props.placement === 'down') return props.placement;
  const el = wrapRef.value;
  if (!el || typeof window === 'undefined') return 'down';
  const rect = el.getBoundingClientRect();
  const spaceBelow = window.innerHeight - rect.bottom;
  const spaceAbove = rect.top;
  return spaceBelow >= 260 || spaceBelow >= spaceAbove ? 'down' : 'up';
}

function toggle(): void {
  if (props.disabled) return;
  if (!open.value) {
    resolvedDirection.value = computeDirection();
  }
  open.value = !open.value;
}

function close(): void {
  open.value = false;
}

function pick(value: string): void {
  close();
  if (!props.allowEmpty && !value) return;
  if (value !== props.modelValue) {
    emit('update:modelValue', value);
    emit('select', value);
  }
}

function scrollActiveIntoView(): void {
  const list = listRef.value;
  if (!list) return;
  const active = list.querySelector<HTMLElement>('.sv-mp-item.active');
  active?.scrollIntoView({ block: 'nearest' });
}

watch(open, (isOpen) => {
  if (!isOpen) {
    query.value = '';
    return;
  }
  const idx = filteredOptions.value.findIndex((o) => o.value === props.modelValue);
  highlightIdx.value = idx >= 0 ? idx : 0;
  void nextTick(() => {
    scrollActiveIntoView();
    if (!effectiveNarrow.value && showSearch.value) {
      searchRef.value?.focus();
    }
  });
});

watch(filteredOptions, (list) => {
  if (highlightIdx.value >= list.length) highlightIdx.value = 0;
});

function onKeydown(e: KeyboardEvent): void {
  if (!open.value || e.defaultPrevented || e.isComposing) return;
  // 移动端由弹层处理 Escape，保留按钮的原生回车行为。
  if (effectiveNarrow.value) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    if (!(e.target instanceof Node) || !sheet.value?.contains(e.target)) return;
    const items = [...sheet.value.querySelectorAll<HTMLButtonElement>('.sv-mp-item')];
    if (!items.length) return;
    e.preventDefault();
    const index = items.findIndex((item) => item === e.target);
    const next = e.key === 'ArrowDown' ? index + 1 : (index <= 0 ? items.length - 1 : index - 1);
    items[next % items.length].focus();
    return;
  }
  const list = filteredOptions.value;
  if (e.key === 'Escape') {
    e.preventDefault();
    close();
    return;
  }
  if (!list.length) return;
  if (e.key === 'ArrowDown') {
    e.preventDefault();
    highlightIdx.value = (highlightIdx.value + 1) % list.length;
  } else if (e.key === 'ArrowUp') {
    e.preventDefault();
    highlightIdx.value = (highlightIdx.value - 1 + list.length) % list.length;
  } else if (e.key === 'Enter') {
    e.preventDefault();
    const target = list[highlightIdx.value];
    if (target) pick(target.value);
  }
}

function onDocPointerDown(e: PointerEvent): void {
  if (!open.value || effectiveNarrow.value) return;
  const target = e.target as Node | null;
  if (target && !wrapRef.value?.contains(target)) close();
}

function onAndroidBack(e: Event): void {
  if (!open.value) return;
  e.preventDefault();
  close();
}

function onWindowResize(): void {
  if (typeof window !== 'undefined') {
    autoNarrow.value = window.innerWidth <= 767;
  }
}

onMounted(() => {
  if (typeof document !== 'undefined') {
    document.addEventListener('pointerdown', onDocPointerDown);
    document.addEventListener('keydown', onKeydown);
  }
  if (typeof window !== 'undefined') {
    window.addEventListener('kedai:back', onAndroidBack);
    window.addEventListener('resize', onWindowResize);
  }
});

onBeforeUnmount(() => {
  if (typeof document !== 'undefined') {
    document.removeEventListener('pointerdown', onDocPointerDown);
    document.removeEventListener('keydown', onKeydown);
  }
  if (typeof window !== 'undefined') {
    window.removeEventListener('kedai:back', onAndroidBack);
    window.removeEventListener('resize', onWindowResize);
  }
});
</script>

<template>
  <div ref="wrapRef" class="sv-mp-wrap">
    <button
      type="button"
      class="sv-model-select sv-mp-trigger"
      :class="{ open, placeholder: !modelValue, 'is-form': formField }"
      :disabled="disabled"
      :aria-expanded="open"
      aria-haspopup="listbox"
      :title="modelValue ? `当前模型：${modelValue}（点击切换）` : displayLabel"
      @click="toggle"
    >
      <span class="sv-mp-label">{{ displayLabel }}</span>
      <svg class="sv-mp-caret" viewBox="0 0 12 12" fill="none" aria-hidden="true">
        <path d="M2.5 4.25L6 7.75L9.5 4.25" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    </button>

    <!-- 桌面端：磨砂弹层（按 placement / 视口余量自动向上或向下展开） -->
    <Transition name="sv-pop">
      <div
        v-if="open && !effectiveNarrow"
        class="sv-mp-popover"
        :class="{ 'is-down': resolvedDirection === 'down' }"
        role="listbox"
        aria-label="选择模型"
      >
        <div v-if="showSearch" class="sv-mp-search-wrap">
          <input
            ref="searchRef"
            v-model="query"
            type="text"
            class="sv-mp-search"
            :placeholder="`搜索模型（共 ${allModels.length} 个）…`"
            aria-label="搜索模型"
          />
          <button
            v-if="query"
            type="button"
            class="sv-mp-clear"
            aria-label="清空搜索"
            @click="query = ''"
          >✕</button>
        </div>
        <div ref="listRef" class="sv-mp-list">
          <button
            v-for="(opt, i) in filteredOptions"
            :key="opt.isEmpty ? '__empty__' : opt.value"
            type="button"
            role="option"
            class="sv-mp-item"
            :class="{ active: opt.value === modelValue, highlighted: i === highlightIdx, 'is-empty-opt': opt.isEmpty }"
            :aria-selected="opt.value === modelValue"
            :title="opt.label"
            @mouseenter="highlightIdx = i"
            @click="pick(opt.value)"
          >
            <span class="sv-mp-item-text">{{ opt.label }}</span>
            <svg v-if="opt.value === modelValue" class="sv-mp-check" viewBox="0 0 16 16" fill="none" aria-hidden="true">
              <path d="M3.5 8.5L6.5 11.5L12.5 4.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </button>
          <div v-if="filteredOptions.length === 0" class="sv-mp-empty">
            {{ allModels.length === 0 ? '暂无可用模型，请先在设置中测试连接' : '没有匹配的模型' }}
          </div>
        </div>
      </div>
    </Transition>

    <!-- 移动端：底部平滑滑升现代 Sheet -->
    <Teleport to="body">
      <Transition name="sv-fade">
        <div
          v-if="open && effectiveNarrow"
          class="sv-mp-backdrop"
          aria-hidden="true"
          @click="close"
        />
      </Transition>
      <Transition name="sv-sheet">
        <div
          v-if="open && effectiveNarrow"
          ref="sheet"
          data-dialog-sheet
          class="sv-mp-sheet"
          role="dialog"
          aria-modal="true"
          aria-label="选择模型"
        >
          <div class="sv-mp-handle" aria-hidden="true" />
          <div class="sv-mp-sheet-head">
            <div class="sv-mp-sheet-title-wrap">
              <strong class="sv-mp-sheet-title">选择模型</strong>
              <span class="sv-mp-sheet-count sv-tnum">{{ filteredOptions.length }} 个</span>
            </div>
            <button type="button" class="sv-mp-sheet-close" data-dialog-initial aria-label="关闭" @click="close">✕</button>
          </div>
          <div v-if="showSearch" class="sv-mp-search-wrap is-sheet">
            <input
              v-model="query"
              type="text"
              class="sv-mp-search"
              placeholder="搜索模型名称…"
              aria-label="搜索模型"
            />
            <button
              v-if="query"
              type="button"
              class="sv-mp-clear"
              aria-label="清空搜索"
              @click="query = ''"
            >✕</button>
          </div>
          <div ref="listRef" class="sv-mp-list is-sheet" role="listbox">
            <button
              v-for="opt in filteredOptions"
              :key="opt.isEmpty ? '__empty__' : opt.value"
              type="button"
              role="option"
              class="sv-mp-item is-sheet"
              :class="{ active: opt.value === modelValue, 'is-empty-opt': opt.isEmpty }"
              :aria-selected="opt.value === modelValue"
              @click="pick(opt.value)"
            >
              <span class="sv-mp-item-text">{{ opt.label }}</span>
              <svg v-if="opt.value === modelValue" class="sv-mp-check" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                <path d="M3.5 8.5L6.5 11.5L12.5 4.5" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
            </button>
            <div v-if="filteredOptions.length === 0" class="sv-mp-empty">
              {{ allModels.length === 0 ? '暂无可用模型，请先在设置中测试连接' : '没有匹配的模型' }}
            </div>
          </div>
        </div>
      </Transition>
    </Teleport>
  </div>
</template>

<style scoped>
.sv-mp-wrap {
  position: relative;
  flex: 1 1 180px;
  min-width: 0;
  display: flex;
}
.sv-model-select {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-1-5);
  flex: 1 1 180px;
  min-width: 0;
  width: 100%;
  height: calc(var(--control-h-sm) + 2px);
  padding: 0 var(--space-2-5);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-white);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  text-align: left;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard),
    background var(--dur-fast) var(--ease-standard),
    box-shadow var(--dur-fast) var(--ease-standard);
}
.sv-model-select:hover:not(:disabled) {
  border-color: var(--sv-pink-medium);
  background: var(--sv-surface-elevated);
}
.sv-model-select.open,
.sv-model-select:focus-visible {
  border-color: var(--sv-pink-deep);
  box-shadow: var(--shadow-pink-strong);
  outline: none;
}
.sv-model-select:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}
.sv-model-select.placeholder .sv-mp-label {
  color: var(--sv-ink-faint);
}
.sv-mp-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sv-mp-caret {
  width: 14px;
  height: 14px;
  flex: none;
  color: var(--sv-ink-faint);
  transition: transform var(--dur-fast) var(--ease-out), color var(--dur-fast) var(--ease-standard);
}
.sv-model-select.open .sv-mp-caret {
  transform: rotate(180deg);
  color: var(--sv-pink-deep);
}

/* 桌面端向上弹出列表 */
.sv-model-select.is-form {
  height: var(--control-h, 36px);
  font-size: var(--text-sm);
}
.sv-mp-popover {
  position: absolute;
  left: 0;
  bottom: calc(100% + var(--space-2));
  z-index: var(--z-popover);
  width: max(100%, 280px);
  max-width: min(440px, 82vw);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-surface-elevated);
  box-shadow: var(--shadow-modal);
  overflow: hidden;
  display: flex;
  flex-direction: column;
}
.sv-mp-popover.is-down {
  top: calc(100% + var(--space-1-5));
  bottom: auto;
}
.sv-mp-search-wrap {
  position: relative;
  display: flex;
  align-items: center;
  padding: var(--space-2);
  border-bottom: 1px solid var(--sv-line);
}
.sv-mp-search-wrap.is-sheet {
  padding: var(--space-2) var(--space-4);
}
.sv-mp-search {
  width: 100%;
  height: 32px;
  padding: 0 var(--space-6) 0 var(--space-2-5);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-white);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  outline: none;
  transition: border-color var(--dur-fast) var(--ease-standard);
}
.sv-mp-search-wrap.is-sheet .sv-mp-search {
  height: 40px;
  font-size: 16px;
}
.sv-mp-search:focus {
  border-color: var(--sv-pink-deep);
}
.sv-mp-clear {
  position: absolute;
  right: var(--space-3);
  border: 0;
  background: transparent;
  color: var(--sv-ink-faint);
  font-size: var(--text-xs);
  cursor: pointer;
  padding: var(--space-1);
}
.sv-mp-search-wrap.is-sheet .sv-mp-clear {
  right: var(--space-5);
}
.sv-mp-list {
  max-height: 300px;
  overflow-y: auto;
  padding: var(--space-1);
  display: flex;
  flex-direction: column;
  gap: calc(var(--space-1) / 2);
}
.sv-mp-list.is-sheet {
  max-height: 58dvh;
  padding: var(--space-2) var(--space-3) calc(var(--space-4) + var(--safe-bottom, 0px));
  gap: var(--space-1);
}
.sv-mp-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  width: 100%;
  min-height: 34px;
  padding: var(--space-1-5) var(--space-2-5);
  border: 1px solid transparent;
  border-radius: calc(var(--radius) * 0.75);
  background: transparent;
  color: var(--sv-ink);
  font-size: var(--text-xs);
  text-align: left;
  cursor: pointer;
  transition: background var(--dur-fast) var(--ease-standard),
    color var(--dur-fast) var(--ease-standard),
    border-color var(--dur-fast) var(--ease-standard);
}
.sv-mp-item.is-sheet {
  min-height: 46px;
  padding: var(--space-2-5) var(--space-3);
  font-size: var(--text-sm);
}
.sv-mp-item.highlighted,
.sv-mp-item:hover {
  background: var(--sv-pink-light);
}
.sv-mp-item.is-empty-opt {
  color: var(--sv-ink-dim);
  border-bottom: 1px dashed var(--sv-line);
  margin-bottom: calc(var(--space-1) / 2);
}
.sv-mp-item.active {
  background: var(--sv-pink-light);
  border-color: var(--sv-pink-medium);
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.sv-mp-item-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sv-mp-item.is-sheet .sv-mp-item-text {
  white-space: normal;
  word-break: break-word;
  line-height: 1.35;
}
.sv-mp-check {
  width: 16px;
  height: 16px;
  flex: none;
  color: var(--sv-pink-deep);
}
.sv-mp-empty {
  padding: var(--space-5) var(--space-3);
  text-align: center;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}

/* 移动端原生感底部抽屉 Sheet（Teleport 到 body，不受输入卡层叠裁切） */
.sv-mp-backdrop {
  position: fixed;
  inset: 0;
  z-index: 64;
  background: rgba(0, 0, 0, 0.46);
  backdrop-filter: blur(4px);
  -webkit-backdrop-filter: blur(4px);
}
.sv-mp-sheet {
  position: fixed;
  left: 0;
  right: 0;
  bottom: 0;
  z-index: 65;
  display: flex;
  flex-direction: column;
  max-height: 78dvh;
  border-radius: 20px 20px 0 0;
  border-top: 1px solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  box-shadow: var(--shadow-modal);
  overflow: hidden;
}
.sv-mp-handle {
  width: 36px;
  height: 4px;
  border-radius: 999px;
  background: var(--sv-line-strong);
  margin: var(--space-2) auto var(--space-1);
  flex: none;
}
.sv-mp-sheet-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-1) var(--space-4) var(--space-2);
  border-bottom: 1px solid var(--sv-line);
}
.sv-mp-sheet-title-wrap {
  display: flex;
  align-items: baseline;
  gap: var(--space-2);
}
.sv-mp-sheet-title {
  font-size: var(--text-md);
  font-weight: 700;
  color: var(--sv-ink);
}
.sv-mp-sheet-count {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.sv-mp-sheet-close {
  width: 32px;
  height: 32px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 0;
  border-radius: 999px;
  background: var(--sv-surface);
  color: var(--sv-ink-soft);
  font-size: var(--text-sm);
  cursor: pointer;
}

@media (max-width: 767px) {
  .sv-mp-wrap {
    flex: 1 1 80px;
  }
  .sv-model-select {
    height: 30px;
    min-height: 30px;
    padding: 0 var(--space-1-5);
    border: 0;
    background-color: transparent;
    font-size: var(--text-xs);
    color: var(--sv-ink-soft);
  }
  .sv-model-select.open,
  .sv-model-select:focus-visible {
    box-shadow: none;
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
  .sv-model-select.is-form {
    height: var(--control-h, 36px);
    min-height: var(--control-h, 36px);
    padding: 0 var(--space-2-5);
    border: 1px solid var(--sv-line-strong);
    background-color: var(--sv-white);
    font-size: var(--text-sm);
    color: var(--sv-ink);
  }
}
</style>
