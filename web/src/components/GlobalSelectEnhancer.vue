<script setup lang="ts">
// 全局现代下拉选择器增强层（GlobalSelectEnhancer）：
// - 自动接管全仓所有单选原生 <select>（覆盖设置页、世界书、导入导出、生图、任务栏等全部 120+ 下拉框），
//   彻底告别 Windows WebView2 灰黑老式弹窗与 Android 系统白底单选框；
// - 桌面端：跟随当前六大世界观与深/浅色的磨砂浮层（自动上下翻转、视口避让、>=10 项自动开启搜索过滤、支持 optgroup 与键盘导航）；
// - 移动端：原生感底部抽屉 Sheet（大触控热区、自动提取字段标题、长文案完整折行、支持安卓返回键）；
// - 选中后同步写入 select.selectedIndex 并派发标准 input + change 事件，100% 兼容既有 v-model / @change / 单测。
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';

interface SelectRow {
  kind: 'group' | 'option';
  key: string;
  label: string;
  value?: string;
  optionIndex?: number;
  disabled?: boolean;
  selected?: boolean;
}

const open = ref(false);
const activeSelect = ref<HTMLSelectElement | null>(null);
// 每次展开都重新快照，单个选项无需深层响应式代理。
const rows = shallowRef<SelectRow[]>([]);
const sheetTitle = ref('请选择');
const query = ref('');
const highlightIdx = ref(-1);
const narrow = ref(typeof window !== 'undefined' ? window.innerWidth <= 767 : false);
const popStyle = ref<Record<string, string>>({});
const popDirection = ref<'down' | 'up'>('down');

const popoverRef = ref<HTMLElement | null>(null);
const sheetRef = ref<HTMLElement | null>(null);
const listRef = ref<HTMLElement | null>(null);
const searchRef = ref<HTMLInputElement | null>(null);

let touchStartX = 0;
let touchStartY = 0;
let touchMoved = false;
let trackingTouch = false;
let lastTouchAt = 0;
let lastOpenHandledAt = 0;

const totalOptions = ref(0);
const showSearch = computed(() => totalOptions.value >= 10);

const filteredRows = computed<SelectRow[]>(() => {
  const q = query.value.trim().toLowerCase();
  if (!q) return rows.value;
  const out: SelectRow[] = [];
  let pendingGroup: SelectRow | null = null;
  for (const row of rows.value) {
    if (row.kind === 'group') {
      pendingGroup = row;
      continue;
    }
    const matched =
      row.label.toLowerCase().includes(q) || (row.value ?? '').toLowerCase().includes(q);
    if (!matched) continue;
    if (pendingGroup) {
      out.push(pendingGroup);
      pendingGroup = null;
    }
    out.push(row);
  }
  return out;
});

const selectableIndices = computed<number[]>(() => {
  const list: number[] = [];
  filteredRows.value.forEach((row, idx) => {
    if (row.kind === 'option' && !row.disabled) list.push(idx);
  });
  return list;
});

function findTargetSelect(target: EventTarget | null): HTMLSelectElement | null {
  if (!(target instanceof Element)) return null;
  const sel = target.closest('select');
  if (!(sel instanceof HTMLSelectElement)) return null;
  if (sel.disabled || sel.multiple || sel.size > 1) return null;
  if (sel.hasAttribute('data-native-select')) return null;
  return sel;
}

function inferSelectTitle(sel: HTMLSelectElement): string {
  const aria = sel.getAttribute('aria-label')?.trim();
  if (aria) return aria;
  if (sel.id) {
    const escapedId =
      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
        ? CSS.escape(sel.id)
        : sel.id.replace(/["\\]/g, '\\$&');
    const byFor = document.querySelector(`label[for="${escapedId}"]`)?.textContent?.trim();
    if (byFor) return byFor;
  }
  const row = sel.closest('.sv-inp-row, .sv-data-row, .kd-conn-field, .sv-field');
  if (row) {
    const tag = row.querySelector(':scope > .sv-inp-tag, :scope > label, :scope > .kd-conn-label')?.textContent?.trim();
    if (tag && tag.length <= 24) return tag;
  }
  const titleAttr = sel.getAttribute('title')?.trim();
  if (titleAttr && titleAttr.length <= 18) return titleAttr;
  return '请选择';
}

function snapshotOptions(sel: HTMLSelectElement): SelectRow[] {
  const result: SelectRow[] = [];
  let seq = 0;
  for (const child of Array.from(sel.children)) {
    if (child.tagName === 'OPTGROUP') {
      const grp = child as HTMLOptGroupElement;
      if (grp.hidden) continue;
      if (grp.label) {
        result.push({
          kind: 'group',
          key: `g-${seq++}`,
          label: grp.label,
          disabled: grp.disabled,
        });
      }
      for (const optNode of Array.from(grp.children)) {
        if (optNode.tagName !== 'OPTION') continue;
        const opt = optNode as HTMLOptionElement;
        if (opt.hidden) continue;
        result.push({
          kind: 'option',
          key: `o-${opt.index}-${seq++}`,
          label: (opt.textContent ?? opt.label ?? '').trim() || opt.value,
          value: opt.value,
          optionIndex: opt.index,
          disabled: grp.disabled || opt.disabled,
          selected: opt.index === sel.selectedIndex,
        });
      }
    } else if (child.tagName === 'OPTION') {
      const opt = child as HTMLOptionElement;
      if (opt.hidden) continue;
      result.push({
        kind: 'option',
        key: `o-${opt.index}-${seq++}`,
        label: (opt.textContent ?? opt.label ?? '').trim() || opt.value,
        value: opt.value,
        optionIndex: opt.index,
        disabled: opt.disabled,
        selected: opt.index === sel.selectedIndex,
      });
    }
  }
  return result;
}

function computePopoverPosition(sel: HTMLSelectElement, rowCount: number, hasSearch: boolean): void {
  const rect = sel.getBoundingClientRect();
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const margin = 12;
  const gap = 6;
  const maxViewportWidth = Math.max(160, vw - margin * 2);
  const width = Math.min(Math.max(rect.width, 240), Math.min(520, maxViewportWidth));
  let left = rect.left;
  if (left + width > vw - margin) left = vw - margin - width;
  if (left < margin) left = margin;

  const maxPopHeight = Math.min(400, Math.floor(vh * 0.56));
  const estHeight = Math.min(maxPopHeight, rowCount * 38 + (hasSearch ? 52 : 0) + 16);
  const spaceBelow = vh - rect.bottom - margin - gap;
  const spaceAbove = rect.top - margin - gap;

  if (spaceBelow >= Math.min(240, estHeight) || spaceBelow >= spaceAbove) {
    popDirection.value = 'down';
    popStyle.value = {
      left: `${Math.round(left)}px`,
      top: `${Math.round(rect.bottom + gap)}px`,
      width: `${Math.round(width)}px`,
      maxHeight: `${Math.max(160, Math.min(maxPopHeight, Math.floor(spaceBelow)))}px`,
    };
  } else {
    popDirection.value = 'up';
    popStyle.value = {
      left: `${Math.round(left)}px`,
      bottom: `${Math.round(vh - rect.top + gap)}px`,
      width: `${Math.round(width)}px`,
      maxHeight: `${Math.max(160, Math.min(maxPopHeight, Math.floor(spaceAbove)))}px`,
    };
  }
}

function clearSelectOpenAttr(sel: HTMLSelectElement | null): void {
  sel?.removeAttribute('data-sv-select-open');
}

function openFor(sel: HTMLSelectElement): void {
  if (open.value && activeSelect.value === sel) {
    close(false);
    return;
  }
  const items = snapshotOptions(sel);
  const count = items.reduce((n, row) => n + Number(row.kind === 'option'), 0);
  if (!count) return;

  clearSelectOpenAttr(activeSelect.value);
  narrow.value = window.innerWidth <= 767;
  activeSelect.value = sel;
  rows.value = items;
  totalOptions.value = count;
  sheetTitle.value = inferSelectTitle(sel);
  query.value = '';
  sel.setAttribute('data-sv-select-open', 'true');

  const selectedPos = items.findIndex((r) => r.kind === 'option' && r.selected && !r.disabled);
  highlightIdx.value = selectedPos >= 0 ? selectedPos : items.findIndex((r) => r.kind === 'option' && !r.disabled);

  if (!narrow.value) {
    computePopoverPosition(sel, items.length, showSearch.value);
  }
  open.value = true;

  void nextTick(() => {
    if (!open.value || activeSelect.value !== sel) return;
    scrollActiveIntoView();
    if (!narrow.value && showSearch.value) {
      searchRef.value?.focus({ preventScroll: true });
    }
  });
}

function close(restoreFocus = false): void {
  const prev = activeSelect.value;
  clearSelectOpenAttr(prev);
  open.value = false;
  activeSelect.value = null;
  query.value = '';
  rows.value = [];
  totalOptions.value = 0;
  // 收起后模板不再读取筛选结果，主动刷新缓存，避免常驻组件保留上一批选项。
  void filteredRows.value;
  if (restoreFocus && prev && prev.isConnected && !narrow.value) {
    prev.focus({ preventScroll: true });
  }
}

function pickOption(row: SelectRow): void {
  if (row.kind !== 'option' || row.disabled || row.optionIndex === undefined) return;
  const sel = activeSelect.value;
  const targetIdx = row.optionIndex;
  close(true);
  if (!sel || !sel.isConnected) return;
  const changed = sel.selectedIndex !== targetIdx;
  sel.selectedIndex = targetIdx;
  if (changed) {
    sel.dispatchEvent(new Event('input', { bubbles: true }));
    sel.dispatchEvent(new Event('change', { bubbles: true }));
  }
}

function scrollActiveIntoView(): void {
  const list = listRef.value;
  if (!list) return;
  const target = list.querySelector<HTMLElement>('.sv-gs-item.active, .sv-gs-item.highlighted');
  target?.scrollIntoView?.({ block: 'nearest' });
}

function moveHighlight(delta: 1 | -1): void {
  const valid = selectableIndices.value;
  if (!valid.length) {
    highlightIdx.value = -1;
    return;
  }
  const curPos = valid.indexOf(highlightIdx.value);
  const nextPos = curPos < 0 ? 0 : (curPos + delta + valid.length) % valid.length;
  highlightIdx.value = valid[nextPos];
  void nextTick(() => {
    const el = listRef.value?.querySelector<HTMLElement>(`[data-gs-idx="${highlightIdx.value}"]`);
    el?.scrollIntoView?.({ block: 'nearest' });
  });
}

watch(query, () => {
  const valid = selectableIndices.value;
  highlightIdx.value = valid.length ? valid[0] : -1;
});

function isInsideOverlay(target: EventTarget | null): boolean {
  if (!(target instanceof Node)) return false;
  return Boolean(popoverRef.value?.contains(target) || sheetRef.value?.contains(target));
}

function stopTrackingTouch(): void {
  if (!trackingTouch) return;
  trackingTouch = false;
  document.removeEventListener('touchmove', onTouchMove, true);
  document.removeEventListener('touchend', stopTrackingTouch, true);
  document.removeEventListener('touchcancel', stopTrackingTouch, true);
}

function onTouchStart(e: TouchEvent): void {
  stopTrackingTouch();
  touchMoved = false;
  lastTouchAt = 0;
  const t = e.touches[0];
  if (!t || !(e.target instanceof Element)) return;
  // 标签点击也会转发到关联的选择框。普通正文滚动不需要跟踪每次移动。
  const source = e.target.closest('select,label');
  if (!findTargetSelect(source instanceof HTMLLabelElement ? source.control : source)) return;
  touchStartX = t.clientX;
  touchStartY = t.clientY;
  lastTouchAt = Date.now();
  trackingTouch = true;
  document.addEventListener('touchmove', onTouchMove, { capture: true, passive: true });
  document.addEventListener('touchend', stopTrackingTouch, { capture: true, passive: true });
  document.addEventListener('touchcancel', stopTrackingTouch, { capture: true, passive: true });
}

function onTouchMove(e: TouchEvent): void {
  const t = e.touches[0];
  if (!t) return;
  if (Math.hypot(t.clientX - touchStartX, t.clientY - touchStartY) > 8) {
    touchMoved = true;
    stopTrackingTouch();
  }
}

function onDocMouseDown(e: MouseEvent): void {
  if (e.button !== 0) return;
  if (isInsideOverlay(e.target)) return;

  const sel = findTargetSelect(e.target);
  if (sel) {
    e.preventDefault();
    const isFromTouch = Date.now() - lastTouchAt < 700;
    if (isFromTouch && touchMoved) return;
    lastOpenHandledAt = Date.now();
    if (!isFromTouch) sel.focus({ preventScroll: true });
    openFor(sel);
    return;
  }

  if (open.value) {
    close(false);
  }
}

function onDocClick(e: MouseEvent): void {
  if (isInsideOverlay(e.target)) return;
  const sel = findTargetSelect(e.target);
  if (!sel) return;
  e.preventDefault();
  // 处理点击关联 <label for="..."> 或纯 click 触发且未经过上面 mousedown 的场景
  if (Date.now() - lastOpenHandledAt > 350) {
    const isFromTouch = Date.now() - lastTouchAt < 700;
    if (isFromTouch && touchMoved) return;
    lastOpenHandledAt = Date.now();
    openFor(sel);
  }
}

function onDocKeyDown(e: KeyboardEvent): void {
  if (open.value) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close(true);
      return;
    }
    if (e.key === 'Tab') {
      close(false);
      return;
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      e.stopPropagation();
      moveHighlight(1);
      return;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      e.stopPropagation();
      moveHighlight(-1);
      return;
    }
    if (e.key === 'Home') {
      const valid = selectableIndices.value;
      if (valid.length) {
        e.preventDefault();
        highlightIdx.value = valid[0];
      }
      return;
    }
    if (e.key === 'End') {
      const valid = selectableIndices.value;
      if (valid.length) {
        e.preventDefault();
        highlightIdx.value = valid[valid.length - 1];
      }
      return;
    }
    if (e.key === 'Enter') {
      const row = filteredRows.value[highlightIdx.value];
      if (row && row.kind === 'option' && !row.disabled) {
        e.preventDefault();
        e.stopPropagation();
        pickOption(row);
      }
      return;
    }
    return;
  }

  const sel = findTargetSelect(e.target);
  if (!sel) return;
  if (e.key === ' ' || e.key === 'Enter' || e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    e.preventDefault();
    openFor(sel);
  }
}

function onDocScroll(e: Event): void {
  if (!open.value || narrow.value) return;
  if (isInsideOverlay(e.target)) return;
  close(false);
}

function onResize(): void {
  narrow.value = window.innerWidth <= 767;
  if (open.value && !narrow.value && activeSelect.value?.isConnected) {
    computePopoverPosition(activeSelect.value, rows.value.length, showSearch.value);
  } else if (open.value && (!activeSelect.value || !activeSelect.value.isConnected)) {
    close(false);
  }
}

function onDismissEvent(e: Event): void {
  if (!open.value) return;
  e.preventDefault();
  if (e.type === 'kedai:back') e.stopImmediatePropagation();
  close(false);
}

watch(open, (active, _, onCleanup) => {
  if (!active) return;
  document.addEventListener('scroll', onDocScroll, true);
  window.addEventListener('resize', onResize);
  onCleanup(() => {
    document.removeEventListener('scroll', onDocScroll, true);
    window.removeEventListener('resize', onResize);
  });
}, { flush: 'sync' });

onMounted(() => {
  document.addEventListener('touchstart', onTouchStart, { capture: true, passive: true });
  document.addEventListener('mousedown', onDocMouseDown, true);
  document.addEventListener('click', onDocClick, true);
  document.addEventListener('keydown', onDocKeyDown, true);
  window.addEventListener('kedai:back', onDismissEvent, true);
  window.addEventListener('kedai:android-back', onDismissEvent);
  window.addEventListener('kedai:close-local-modals', onDismissEvent);
});

onBeforeUnmount(() => {
  clearSelectOpenAttr(activeSelect.value);
  stopTrackingTouch();
  document.removeEventListener('touchstart', onTouchStart, true);
  document.removeEventListener('mousedown', onDocMouseDown, true);
  document.removeEventListener('click', onDocClick, true);
  document.removeEventListener('keydown', onDocKeyDown, true);
  window.removeEventListener('kedai:back', onDismissEvent, true);
  window.removeEventListener('kedai:android-back', onDismissEvent);
  window.removeEventListener('kedai:close-local-modals', onDismissEvent);
});
</script>

<template>
  <Teleport to="body">
    <!-- 桌面端：现代主题浮层（自动定位、自动上下翻转、高选项自动搜索） -->
    <Transition name="sv-pop">
      <div
        v-if="open && !narrow"
        ref="popoverRef"
        class="sv-gs-popover"
        :class="{ 'is-up': popDirection === 'up' }"
        :style="popStyle"
        role="listbox"
        :aria-label="sheetTitle"
      >
        <div v-if="showSearch" class="sv-gs-search-wrap">
          <input
            ref="searchRef"
            v-model="query"
            type="text"
            class="sv-gs-search"
            :placeholder="`筛选选项（共 ${totalOptions} 项）…`"
            aria-label="筛选选项"
          />
          <button
            v-if="query"
            type="button"
            class="sv-gs-clear"
            aria-label="清空筛选"
            @click="query = ''"
          >✕</button>
        </div>
        <div ref="listRef" class="sv-gs-list">
          <template v-for="(row, i) in filteredRows" :key="row.key">
            <div v-if="row.kind === 'group'" class="sv-gs-group">{{ row.label }}</div>
            <button
              v-else
              type="button"
              role="option"
              class="sv-gs-item"
              :data-gs-idx="i"
              :disabled="row.disabled"
              :class="{
                active: row.selected,
                highlighted: i === highlightIdx && !row.disabled,
                disabled: row.disabled,
              }"
              :aria-selected="Boolean(row.selected)"
              :title="row.label"
              @mouseenter="!row.disabled && (highlightIdx = i)"
              @click="pickOption(row)"
            >
              <span class="sv-gs-item-text">{{ row.label }}</span>
              <svg v-if="row.selected" class="sv-gs-check" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                <path d="M3.5 8.5L6.5 11.5L12.5 4.5" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
            </button>
          </template>
          <div v-if="filteredRows.length === 0" class="sv-gs-empty">没有匹配选项</div>
        </div>
      </div>
    </Transition>

    <!-- 移动端：底部现代抽屉 Sheet -->
    <Transition name="sv-fade">
      <div
        v-if="open && narrow"
        class="sv-gs-backdrop"
        aria-hidden="true"
        @click="close(false)"
      />
    </Transition>
    <Transition name="sv-sheet">
      <div
        v-if="open && narrow"
        ref="sheetRef"
        class="sv-gs-sheet"
        role="dialog"
        aria-modal="true"
        :aria-label="sheetTitle"
      >
        <div class="sv-gs-handle" aria-hidden="true" />
        <div class="sv-gs-sheet-head">
          <div class="sv-gs-sheet-title-wrap">
            <strong class="sv-gs-sheet-title">{{ sheetTitle }}</strong>
            <span class="sv-gs-sheet-count sv-tnum">{{ totalOptions }} 项</span>
          </div>
          <button type="button" class="sv-gs-sheet-close" aria-label="关闭" @click="close(false)">✕</button>
        </div>
        <div v-if="showSearch" class="sv-gs-search-wrap is-sheet">
          <input
            v-model="query"
            type="text"
            class="sv-gs-search"
            placeholder="搜索选项…"
            aria-label="搜索选项"
          />
          <button
            v-if="query"
            type="button"
            class="sv-gs-clear"
            aria-label="清空搜索"
            @click="query = ''"
          >✕</button>
        </div>
        <div ref="listRef" class="sv-gs-list is-sheet" role="listbox">
          <template v-for="(row, i) in filteredRows" :key="row.key">
            <div v-if="row.kind === 'group'" class="sv-gs-group is-sheet">{{ row.label }}</div>
            <button
              v-else
              type="button"
              role="option"
              class="sv-gs-item is-sheet"
              :data-gs-idx="i"
              :disabled="row.disabled"
              :class="{ active: row.selected, disabled: row.disabled }"
              :aria-selected="Boolean(row.selected)"
              @click="pickOption(row)"
            >
              <span class="sv-gs-item-text">{{ row.label }}</span>
              <svg v-if="row.selected" class="sv-gs-check" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                <path d="M3.5 8.5L6.5 11.5L12.5 4.5" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
            </button>
          </template>
          <div v-if="filteredRows.length === 0" class="sv-gs-empty">没有匹配选项</div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.sv-gs-popover {
  position: fixed;
  z-index: 95;
  display: flex;
  flex-direction: column;
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  box-shadow: var(--shadow-modal);
  overflow: hidden;
  backdrop-filter: blur(18px) saturate(160%);
  -webkit-backdrop-filter: blur(18px) saturate(160%);
}
.sv-gs-search-wrap {
  position: relative;
  display: flex;
  align-items: center;
  padding: var(--space-2);
  border-bottom: 1px solid var(--sv-line);
  flex: none;
}
.sv-gs-search-wrap.is-sheet {
  padding: var(--space-2) var(--space-4);
}
.sv-gs-search {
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
.sv-gs-search-wrap.is-sheet .sv-gs-search {
  height: 40px;
  font-size: 16px;
}
.sv-gs-search:focus {
  border-color: var(--sv-pink-deep);
}
.sv-gs-clear {
  position: absolute;
  right: var(--space-3);
  border: 0;
  background: transparent;
  color: var(--sv-ink-faint);
  font-size: var(--text-xs);
  cursor: pointer;
  padding: var(--space-1);
}
.sv-gs-search-wrap.is-sheet .sv-gs-clear {
  right: var(--space-5);
}
.sv-gs-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: var(--space-1-5);
  display: flex;
  flex-direction: column;
  gap: calc(var(--space-1) / 2);
}
.sv-gs-list.is-sheet {
  max-height: 58dvh;
  padding: var(--space-2) var(--space-3) calc(var(--space-4) + var(--safe-bottom, 0px));
  gap: var(--space-1);
}
.sv-gs-group {
  padding: var(--space-1-5) var(--space-2-5) var(--space-1);
  font-size: 11px;
  font-weight: 700;
  color: var(--sv-ink-faint);
  letter-spacing: 0.04em;
  user-select: none;
}
.sv-gs-group.is-sheet {
  padding: var(--space-2) var(--space-3) var(--space-1);
  font-size: var(--text-xs);
}
.sv-gs-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  width: 100%;
  min-height: 36px;
  padding: var(--space-2) var(--space-2-5);
  border: 1px solid transparent;
  border-radius: calc(var(--radius) * 0.72);
  background: transparent;
  color: var(--sv-ink);
  font-size: var(--text-sm);
  line-height: 1.35;
  text-align: left;
  cursor: pointer;
  transition: background var(--dur-fast) var(--ease-standard),
    color var(--dur-fast) var(--ease-standard),
    border-color var(--dur-fast) var(--ease-standard);
}
.sv-gs-item.is-sheet {
  min-height: 46px;
  padding: var(--space-2-5) var(--space-3);
  font-size: var(--text-sm);
}
.sv-gs-item.highlighted,
.sv-gs-item:hover:not(:disabled) {
  background: var(--sv-pink-light);
}
.sv-gs-item.active {
  background: var(--sv-pink-light);
  border-color: var(--sv-pink-medium);
  color: var(--sv-pink-deep);
  font-weight: 700;
}
.sv-gs-item.disabled,
.sv-gs-item:disabled {
  color: var(--sv-ink-faint);
  opacity: 0.55;
  cursor: not-allowed;
}
.sv-gs-item-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sv-gs-item.is-sheet .sv-gs-item-text {
  white-space: normal;
  word-break: break-word;
}
.sv-gs-check {
  width: 16px;
  height: 16px;
  flex: none;
  color: var(--sv-pink-deep);
}
.sv-gs-empty {
  padding: var(--space-5) var(--space-3);
  text-align: center;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}

/* 移动端现代底部抽屉 Sheet */
.sv-gs-backdrop {
  position: fixed;
  inset: 0;
  z-index: 94;
  background: rgba(0, 0, 0, 0.46);
  backdrop-filter: blur(4px);
  -webkit-backdrop-filter: blur(4px);
}
.sv-gs-sheet {
  position: fixed;
  left: 0;
  right: 0;
  bottom: 0;
  z-index: 95;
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
.sv-gs-handle {
  width: 36px;
  height: 4px;
  border-radius: 999px;
  background: var(--sv-line-strong);
  margin: var(--space-2) auto var(--space-1);
  flex: none;
}
.sv-gs-sheet-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-1) var(--space-4) var(--space-2);
  border-bottom: 1px solid var(--sv-line);
}
.sv-gs-sheet-title-wrap {
  display: flex;
  align-items: baseline;
  gap: var(--space-2);
  min-width: 0;
}
.sv-gs-sheet-title {
  font-size: var(--text-md);
  font-weight: 700;
  color: var(--sv-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sv-gs-sheet-count {
  flex: none;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.sv-gs-sheet-close {
  width: 32px;
  height: 32px;
  flex: none;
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
</style>
