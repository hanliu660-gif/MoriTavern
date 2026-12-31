import { computed, h, onBeforeUnmount, reactive, toRaw, watch, withDirectives, type ObjectDirective, type Ref, type SetupContext } from 'vue';
import type { UiMessage } from '../../sseReducer';
import { ESTIMATED_HEIGHTS, ESTIMATED_HEIGHT_FALLBACK, type useVirtualMessages } from '../../composables/useVirtualMessages';

export const groupSize = 64;
const startOf = (index: number) => index - index % groupSize;

type DepthRow = Pick<UiMessage, 'role' | 'extra'>;

// 深度只取决于该楼之后的消息。末两段无需订阅整卷，回看远端时沿用原来的整卷单遍计算。
// 同一套计算同时供正文、延迟显示和脚本使用，系统/隐藏楼仍按原规则判断。
export function useMessageDepth(
  messages: Readonly<Ref<readonly DepthRow[]>>,
  compute: (rows: readonly DepthRow[]) => number[],
) {
  const tail = computed(() => {
    const list = messages.value;
    const start = Math.max(0, list.length - groupSize * 2);
    return { start, depths: compute(start ? list.slice(start) : list) };
  });
  const full = computed(() => compute(messages.value));
  return (index: number) => {
    const { start, depths } = tail.value;
    return (index < start ? full.value[index] : depths[index - start]) ?? 0;
  };
}

type Source = { messages: UiMessage[]; stream: HTMLElement | null; editing: number | null; session: string | null };

// 长会话的远端每 64 行共用一块等高占位。块节点不替换，跨阈值时保留编辑中的焦点和草稿。
export function useReaderBlocks(props: Source, rows: ReturnType<typeof useVirtualMessages>, interactive = false) {
  const blockClass = interactive ? 'sv-history-block' : 'readerBlock';
  const enabled = computed(() => typeof IntersectionObserver !== 'undefined' && props.messages.length > 1024);
  const observed = new Map<Element, number>();
  const nearby = new Set<number>();
  const open = reactive(new Set<number>());
  let observer: IntersectionObserver | undefined;

  function refresh() {
    const wanted = new Set(nearby);
    function keep(id: number | string, radius: number) {
      const position = rows.state.position(id);
      if (position === undefined) return;
      for (let i = startOf(Math.max(0, position - radius)); i <= position + radius; i += groupSize) {
        wanted.add(i);
      }
    }
    if (props.editing) keep(props.editing, 0);
    // 两层观察器的通知顺序由浏览器决定。等可见行记完实测高度再收起远端段落。
    for (const id of rows.state.visible) keep(id, rows.state.rowWindow);
    for (const start of toRaw(open)) if (!wanted.has(start)) open.delete(start);
    for (const start of wanted) open.add(start);
  }
  watch([enabled, () => props.stream, () => props.session], ([active, root]) => {
    observer?.disconnect();
    observer = undefined;
    nearby.clear();
    open.clear();
    if (!active || !root) return;
    const current = new IntersectionObserver(entries => {
      if (observer !== current) return;
      for (const entry of entries) {
        const start = observed.get(entry.target);
        if (start === undefined) continue;
        if (entry.isIntersecting) nearby.add(start);
        else nearby.delete(start);
      }
      refresh();
    }, { root, rootMargin: '3000px 0px' });
    observer = current;
    for (const el of observed.keys()) observer.observe(el);
    refresh();
  }, { immediate: true });
  watch([rows.orderedIds, () => props.editing, () => enabled.value && [...rows.state.visible]], () => {
    if (enabled.value) refresh();
  });
  onBeforeUnmount(() => {
    observer?.disconnect();
    observer = undefined;
    observed.clear();
  });
  const directive: ObjectDirective<HTMLElement, number> = {
    mounted(el, { value }) {
      observed.set(el, value);
      observer?.observe(el);
    },
    beforeUnmount(el, { value }) {
      observer?.unobserve(el);
      observed.delete(el);
      nearby.delete(value);
      open.delete(value);
    },
  };

  function spacer(start: number) {
    if (!enabled.value || start + groupSize > props.messages.length - rows.state.tailKeep || open.has(start)) return 0;
    // 数组替换、原地增删或换序会刷新 orderedIds。收起时取一次高度快照，
    // 无需让每一条未挂载消息的高度、正文或附加字段都成为渲染依赖。
    const ids = rows.orderedIds.value;
    const messages = toRaw(props.messages);
    const heights = toRaw(rows.state.heights);
    // 卡片正文每条占位的下间距和 useVirtualMessages.placeholderStyle 保持一致。
    let height = interactive ? groupSize * 28 : 0;
    for (let index = start; index < start + groupSize; index++) {
      height += heights.get(ids[index]) ?? ESTIMATED_HEIGHTS[messages[index].role] ?? ESTIMATED_HEIGHT_FALLBACK;
    }
    return height;
  }
  function RowGroup({ start }: { start: number }, { slots }: SetupContext) {
    const height = spacer(start);
    const node = height
      ? h('div', { class: blockClass, 'aria-hidden': 'true', style: { height: height + 'px' } })
      : h('div', { class: blockClass }, slots.default?.({ start, batch: props.messages.slice(start, start + groupSize) }));
    return withDirectives(node, [[directive, start]]);
  }
  return { RowGroup };
}
