// 消息列表轻量虚拟滚动(零依赖,IntersectionObserver 实现)
// 设计:
// - 消息数超过阈值才启用;以下全部真实挂载(短会话零开销)。
// - 尾部 tailKeep 条常驻真实挂载(流式生成目标与「思考中」占位总在尾部,保证自动吸底)。
// - 其余消息按 IntersectionObserver(root=滚动容器,rootMargin=上下各 overscanPx)上报:
//   进入缓冲区 → 真实挂载;离开缓冲区 → 记录实测高度后降级为等高占位 div。
// - 占位高度:渲染过的用实测缓存,未渲染过的按角色估算;会话切换时整体重置。
// DOM 结构语义不变:占位 div 与真实消息平级,不引入包裹层(style.css 无相关层级选择器)。

import { computed, onBeforeUnmount, onMounted, reactive, shallowReactive, toRaw, watch, nextTick } from 'vue';
import type { Ref } from 'vue';

/** 虚拟滚动可调参数 */
export interface VirtualListOptions {
  /** 消息总数超过该值才启用虚拟化(默认 80) */
  threshold?: number;
  /** 尾部常驻真实挂载条数(默认 30;流式目标与最新上下文总在尾部) */
  tailKeep?: number;
  /** 视口上下缓冲区像素(IntersectionObserver rootMargin,默认 1200) */
  overscanPx?: number;
  /**
   * 条数窗口(默认上下各 8 条,0 关闭):与像素窗口**取较大者**。
   * 固定像素窗口对超高卡片(整页 HTML 状态栏、长图表)覆盖不足——单条高度就可能吃掉整个
   * overscanPx,导致滚动时相邻条目频繁挂载/卸载抖动。条数窗口保证视口内的行其近邻也常驻。
   */
  rowWindow?: number;
}

/**
 * 行的唯一标识。
 *
 * 泛化到 `string | number` 是因为两个消费方的 id 类型不同:聊天消息用数据库自增
 * `number` id,任务执行轨迹用 `seq`(number 也可以)但预留字符串键的空间——
 * 一旦某批引入带前缀的合成行 id(如 `trace:12`),改这里比改消费方便宜。
 * 泛型化是**加性**改动:既有 number 调用点零修改。
 */
export type RowId = string | number;

/** 未渲染消息的占位高度估算(按角色;assistant 通常含 markdown 卡片,偏高) */
export const ESTIMATED_HEIGHTS: Record<string, number> = {
  user: 72,
  assistant: 180,
  system: 64,
};

/** 占位估算兜底(未知角色) */
export const ESTIMATED_HEIGHT_FALLBACK = 96;

/**
 * 虚拟滚动核心状态(纯逻辑,无 DOM 依赖,便于单测)。
 * visible/heights 为 Vue reactive 集合:模板按 isActive 读取,集合变化精准触发对应行重渲染。
 */
export function createVirtualListState(options: VirtualListOptions = {}) {
  const threshold = options.threshold ?? 80;
  const tailKeep = options.tailKeep ?? 30;
  const rowWindow = Math.max(0, Math.floor(options.rowWindow ?? 8));

  /** 当前处于「真实挂载」集合内的消息 id(IO 上报进入缓冲区的非尾部消息) */
  const visible = reactive(new Set<RowId>());
  /** 已渲染消息的实测高度缓存(离开缓冲区时记录,占位等高) */
  const heights = reactive(new Map<RowId, number>());
  // 每个下标被多少个可见行的邻域覆盖。按键订阅，滚动时只失效涉及的行，
  // 相邻窗口重叠时单行离开也不会误卸载另一窗口仍需保留的行。
  const neighbors = reactive(new Map<number, number>());
  let order = new Map<RowId, number>();

  function updateNeighbors(id: RowId, delta: 1 | -1): void {
    const index = order.get(id);
    if (index === undefined || !rowWindow) return;
    const counts = toRaw(neighbors);
    const end = Math.min(order.size - 1, index + rowWindow);
    for (let i = Math.max(0, index - rowWindow); i <= end; i++) {
      const count = (counts.get(i) ?? 0) + delta;
      if (count > 0) neighbors.set(i, count);
      else neighbors.delete(i);
    }
  }

  /** 列表增删或换序时重建下标与邻域，同时丢弃不在当前会话中的行缓存。 */
  function syncOrder(ids: readonly RowId[]): void {
    const next = new Map<RowId, number>();
    for (let i = 0; i < ids.length; i++) next.set(ids[i], i);
    for (const id of order.keys()) {
      if (next.has(id)) continue;
      visible.delete(id);
      heights.delete(id);
    }
    order = next;
    neighbors.clear();
    for (const id of toRaw(visible)) updateNeighbors(id, 1);
  }

  /** 是否启用虚拟化(未超阈值全部真实挂载) */
  function isEnabled(count: number): boolean {
    return count > threshold;
  }

  /**
   * 该行是否真实挂载。
   * @param id 消息 id;@param index 在列表中的下标;@param count 列表总长;@param pinnedId 强制挂载 id(编辑中)
   */
  function isActive(id: RowId, index: number, count: number, pinnedId: RowId | null = null): boolean {
    if (!isEnabled(count)) return true;
    if (id === pinnedId) return true;
    if (index >= count - tailKeep) return true;
    return visible.has(id) || neighbors.has(index);
  }

  /** IO 上报:进入视口缓冲区 → 真实挂载 */
  function markVisible(id: RowId): void {
    if (visible.has(id)) return;
    visible.add(id);
    updateNeighbors(id, 1);
  }

  /** IO 上报:离开视口缓冲区 → 记录实测高度并降级为占位 */
  function markHidden(id: RowId, measuredHeight: number): void {
    if (measuredHeight > 0) heights.set(id, measuredHeight);
    if (visible.delete(id)) updateNeighbors(id, -1);
  }

  /** 占位高度:优先实测缓存,否则按角色估算 */
  function placeholderHeight(id: RowId, role: string): number {
    return heights.get(id) ?? ESTIMATED_HEIGHTS[role] ?? ESTIMATED_HEIGHT_FALLBACK;
  }

  /** 会话切换等场景整体重置 */
  function reset(): void {
    visible.clear();
    heights.clear();
    order = new Map();
    neighbors.clear();
  }

  const position = (id: RowId) => order.get(id);
  return { threshold, tailKeep, rowWindow, position, visible, heights, isEnabled, isActive, markVisible, markHidden, placeholderHeight, reset, syncOrder };
}

export type VirtualListState = ReturnType<typeof createVirtualListState>;

/** 行宿主元素解析目标:模板 ref 回调收到的组件实例(取 expose 的 rootEl)或原生元素 */
type RowRefTarget = { rootEl?: HTMLElement | null } | HTMLElement | null;

function resolveRowEl(target: RowRefTarget): HTMLElement | null {
  if (!target) return null;
  if (target instanceof HTMLElement) return target;
  return target.rootEl ?? null;
}

export interface UseVirtualMessagesOptions extends VirtualListOptions {
  /** 消息列表(store 响应式引用) */
  messages: Ref<Array<{ id: RowId; role: string }>>;
  /** 滚动容器元素 ref */
  scrollArea: Ref<HTMLElement | null>;
  /** 强制真实挂载的消息 id(编辑中的消息;无则传 Ref<null>) */
  pinnedId: Ref<RowId | null>;
  /** 行挂载状态变化(占位↔真实)后的回调:父组件用于补跑资源水合/脚本执行 */
  onRowsChanged?: () => void;
  /** 会话标识:变化时重置高度缓存与可见集 */
  resetKey?: Ref<string | null | undefined>;
}

/**
 * 消息列表虚拟滚动 composable:模板配合 `v-if="!vm.isActive(...)"` 渲染占位 div,
 * 并通过 `:ref="(el) => vm.bindRow(m.id, el)"` 登记行元素(占位与真实行都登记)。
 */
export function useVirtualMessages(opts: UseVirtualMessagesOptions) {
  const state = createVirtualListState(opts);
  const overscanPx = opts.overscanPx ?? 1200;

  const enabled = computed(() => typeof IntersectionObserver !== 'undefined' && state.isEnabled(opts.messages.value.length));

  // 消息 id 在行生命周期内不变，换 id 时替换整行。共享原数组的浅代理只订阅
  // 数组本身的增删、替换和换序，避免为数万条未挂载的历史创建深代理与逐条依赖。
  const orderedIds = computed(() => {
    if (!enabled.value) return [];
    const source = opts.messages.value;
    const rows = source.length > 1024 ? shallowReactive(toRaw(source)) : source;
    return rows.map(m => m.id);
  });
  function isActive(id: RowId, index: number): boolean {
    return !enabled.value || state.isActive(id, index, opts.messages.value.length, opts.pinnedId.value);
  }

  /** 占位 div 内联样式:等高 + 与 .sv-msg 相同的下间距(28px),不新增全局样式 */
  function placeholderStyle(m: { id: RowId; role: string }): { height: string; marginBottom: string } {
    return { height: `${state.placeholderHeight(m.id, m.role)}px`, marginBottom: '28px' };
  }

  // ===== IntersectionObserver 接线(DOM 侧薄胶水,核心逻辑在 createVirtualListState) =====
  let observer: IntersectionObserver | null = null;
  /** 已观察的行元素(按消息 id) */
  const observed = new Map<RowId, HTMLElement>();
  // 按元素身份反查原始键，替换下来的旧占位即使同 id 也不能影响新行。
  const idByElement = new WeakMap<Element, RowId>();

  // 消息按列表顺序自上而下排列。二分第一条底边越过视口顶部的行，保留部分可见行。
  // 不使用观察器缓存的旧坐标：图片加载和内容更新可能已改变实际高度。
  function findAnchor(scroller: HTMLElement) {
    if (scroller.scrollTop <= 0 || scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight <= 80) return;
    const top = scroller.getBoundingClientRect().top;
    // 合并成整段占位后可能间隔数万行。只在稀疏时对已挂载的行按当前顺序排序。
    const ids = observed.size * 4 < orderedIds.value.length
      ? [...observed.keys()].sort((a, b) => (state.position(a) ?? -1) - (state.position(b) ?? -1))
      : orderedIds.value;
    let lo = 0;
    let hi = ids.length;
    let anchor: { id: RowId; offset: number } | undefined;
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2);
      // 组件替换期间可能短暂缺行，跳过空位，保留左半段的候选。
      let i = mid;
      let row: HTMLElement | undefined;
      while (i < hi) {
        const candidate = observed.get(ids[i]);
        if (candidate?.isConnected) { row = candidate; break; }
        i++;
      }
      if (!row) {
        hi = mid;
        continue;
      }
      const rect = row.getBoundingClientRect();
      if (rect.bottom > top) {
        anchor = { id: ids[i], offset: rect.top - top };
        hi = mid;
      } else {
        lo = i + 1;
      }
    }
    return anchor;
  }

  function handleEntries(entries: IntersectionObserverEntry[], source: IntersectionObserver): void {
    let changed = false;
    for (const entry of entries) {
      const el = entry.target as HTMLElement;
      const id = idByElement.get(el);
      if (id === undefined || state.visible.has(id) === entry.isIntersecting) continue;
      if (entry.isIntersecting) {
        state.markVisible(id);
      } else {
        // 离开缓冲区时仍是真实行，按此刻已加载的内容实测。
        state.markHidden(id, el.offsetHeight || Math.round(entry.boundingClientRect.height));
      }
      changed = true;
    }
    // Vue 在下一轮刷新 DOM。重复通知不读布局，有变化才在替换前记录相对视口的位置。
    if (!changed) return;
    const scroller = opts.scrollArea.value;
    const anchor = scroller && findAnchor(scroller);
    void nextTick(() => {
      if (observer !== source) return;
      if (scroller && anchor) {
        const live = observed.get(anchor.id);
        if (live?.isConnected) {
          const shift = live.getBoundingClientRect().top - scroller.getBoundingClientRect().top - anchor.offset;
          if (Math.abs(shift) >= 1) scroller.scrollTop = Math.max(0, scroller.scrollTop + shift);
        }
      }
      opts.onRowsChanged?.();
    });
  }

  /** 模板行 ref 回调:登记/注销行元素并纳入观察(占位与真实行共用) */
  function bindRow(id: RowId, target: RowRefTarget): void {
    const prev = observed.get(id);
    const el = resolveRowEl(target);
    if (prev === el) return;
    if (prev) {
      observer?.unobserve(prev);
      observed.delete(id);
      idByElement.delete(prev);
    }
    if (!el) return;
    // 资源帧等外部消费者依赖此前缀，数字键与字符串键不能混用。
    el.dataset.kdVmId = typeof id === 'number' ? `n:${id}` : `s:${id}`;
    idByElement.set(el, id);
    observed.set(id, el);
    observer?.observe(el);
  }

  /** 只取实际挂载的行及原始顺序。短列表没有下标缓存，调用方沿用原顺序遍历。 */
  function mountedRows() {
    if (!enabled.value) return;
    const rows: Array<{ id: RowId; index: number; element: HTMLElement }> = [];
    for (const [id, element] of observed) {
      const index = state.position(id);
      if (index !== undefined && isActive(id, index)) rows.push({ id, index, element });
    }
    return rows.sort((a, b) => a.index - b.index);
  }

  function connect() {
    observer?.disconnect();
    observer = null;
    if (!enabled.value || typeof IntersectionObserver === 'undefined') return;
    const current = new IntersectionObserver(entries => {
      if (observer === current) handleEntries(entries, current);
    }, {
      root: opts.scrollArea.value ?? null,
      rootMargin: `${overscanPx}px 0px`,
    });
    observer = current;
    for (const el of observed.values()) current.observe(el);
  }

  onMounted(connect);
  // 同一批 id 切换会话时也应重新上报可见行并重建下标。短会话只保留行引用。
  watch(
    [orderedIds, opts.scrollArea, () => opts.resetKey?.value],
    ([ids, area, key], [previous, prevArea, prevKey]) => {
      const reset = previous && (area !== prevArea || key !== prevKey || enabled.value !== state.isEnabled(previous.length));
      if (reset) state.reset();
      state.syncOrder(ids);
      if (reset) connect();
    },
    { immediate: true },
  );
  onBeforeUnmount(() => {
    observer?.disconnect();
    observer = null;
    observed.clear();
  });

  return {
    enabled,
    orderedIds,
    isActive,
    placeholderStyle,
    mountedRows,
    bindRow,
    /** 内部状态(测试与调试可见) */
    state,
  };
}
