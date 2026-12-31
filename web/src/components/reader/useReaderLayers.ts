import { nextTick, onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue';

// 阅读页和原生面板分属两个文档。保留来源的组件与表单，外层弹窗接管时只隐藏阅读遮罩。
export function useReaderLayers(stage: Ref<HTMLElement | undefined>, stack: Ref<string[]>, section = ref(false)) {
  // 分区位于主文档，但它在导航中仍然只是阅读抽屉的下一页。
  const turn = ref('');
  watch([() => stack.value.length, section], ([depth, open], [from, wasOpen]) => {
    if (open || !depth || !from) turn.value = '';
    else if (depth < from || (wasOpen && depth === from)) {
      turn.value = stack.value.at(-1) === 'side' ? 'return-side' : 'step-prev';
    } else turn.value = stack.value[from - 1] === 'side' ? 'from-side' : 'step-next';
  });
  const covered = ref(false);
  const obscured = ref(false);
  const restoredSessions = ref(0);
  let origin: HTMLElement | null = null;
  let trigger: HTMLElement | null = null;
  const marks: { index: number; scroll: number; side: number; query: string; sessions: number }[] = [];
  const active = () => stage.value?.ownerDocument.activeElement as HTMLElement | null;
  const contents = () => stage.value?.querySelector<HTMLElement>('.drawerBody:not(.readerDecision)');
  const controls = () => [...(stage.value?.querySelectorAll<HTMLElement>('.drawer :is(button,input,textarea,select,summary)') ?? [])];

  function push(id: string) {
    const body = contents();
    if (!stack.value.length) origin = active();
    marks[stack.value.length] = {
      index: controls().findIndex(el => el === active()),
      scroll: body?.scrollTop ?? 0,
      side: body?.querySelector('.sideScroll')?.scrollTop ?? 0,
      sessions: body?.querySelectorAll('.sess').length ?? 0,
      query: body?.querySelector<HTMLInputElement>('.search')?.value ?? '',
    };
    stack.value.push(id);
  }
  const previousQuery = () => marks[stack.value.length]?.query ?? '';
  watch(() => stack.value.length, async (depth, from) => {
    const mark = depth < from ? marks[depth] : null;
    restoredSessions.value = mark?.sessions ?? 0;
    if (mark) marks.length = depth + 1;
    await nextTick();
    if (covered.value) return;
    if (!depth) {
      if (origin?.isConnected) origin.focus({ preventScroll: true });
      return;
    }
    const body = contents();
    const side = body?.querySelector('.sideScroll');
    if (mark && body) body.scrollTop = mark.scroll;
    if (mark && side) side.scrollTop = mark.side;
    const target = mark && controls()[mark.index];
    (target || stage.value?.querySelector<HTMLElement>('.panelHead button'))?.focus({ preventScroll: true });
  });

  // 也覆盖非注册表弹窗，例如作者注、请求预览和快捷栏编辑器。
  const sync = () => {
    const dialogs = document.querySelectorAll<HTMLElement>('.sv-modal-mask,[data-dialog-sheet],[aria-modal="true"]');
    // 上层退场时让原页同步淡入，直到遮罩真正移除才交还焦点和点击。
    const visible = [...dialogs].filter(dialog => !dialog.matches('.reader-trace') && !stage.value?.contains(dialog) &&
      dialog.getClientRects().length);
    // 二次确认保留当前表单。独立窗口只替换面板，沿用阅读遮罩。
    obscured.value = visible.some(dialog => !dialog.closest('[inert],.readerSectionMask,.kd-dialog-mask'));
    const open = visible.length > 0;
    if (open === covered.value) return;
    covered.value = open;
    if (open) trigger = active();
    else void nextTick(() => {
      if (covered.value) return;
      // 整层关闭时，来源按钮可能仍在退场的抽屉里，不能再把焦点交给它。
      const fallback = stack.value.length ? stage.value?.querySelector<HTMLElement>('.panelHead button') : origin;
      const canReturn = trigger?.isConnected && trigger.tagName !== 'BODY' &&
        !trigger.closest('[inert]') && (stack.value.length || !trigger.closest('.drawer'));
      const target = canReturn ? trigger : fallback;
      target?.focus({ preventScroll: true });
      trigger = null;
    });
  };
  const observer = new MutationObserver(sync);
  onMounted(() => {
    observer.observe(document.body, { childList: true, subtree: true, attributeFilter: ['inert'] });
    sync();
  });
  onBeforeUnmount(() => observer.disconnect());
  return { covered, obscured, turn, push, previousQuery, restoredSessions };
}
