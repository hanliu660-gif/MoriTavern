<script setup lang="ts">
import { computed, nextTick, toRef, watch, type ObjectDirective, type Slot } from 'vue';
import type { UiMessage } from '../../sseReducer';
import { useVirtualMessages } from '../../composables/useVirtualMessages';
import { useReaderBlocks, groupSize } from './readerBlocks';
import { speakerFor } from './reading';

const props = defineProps<{
  messages: UiMessage[]; stream: HTMLElement; session: string | null;
  editing: number; name: string; avatar: string;
}>();
const emit = defineEmits<{ reflow: [] }>();
// 等阅读页的滚动容器挂载后再建立观察器，避免误用外层文档作为视口。
const rows = useVirtualMessages({
  messages: toRef(props, 'messages'),
  scrollArea: toRef(props, 'stream'),
  pinnedId: computed(() => props.editing || null),
  resetKey: toRef(props, 'session'),
  onRowsChanged() {
    if (rows.enabled.value) emit('reflow');
  },
});
// 键盘、输入框换行和旋转都会改变阅读区。只观察容器，首帧只记尺寸；
// 合并到下一帧，由父级按最新滚动状态决定是否贴底，避免干扰正在上滑的读者。
watch([() => props.stream, () => props.session], ([stream], _, onCleanup) => {
  const view = stream.ownerDocument.defaultView;
  if (!view || typeof ResizeObserver === 'undefined') return;
  let previous: DOMRectReadOnly | undefined;
  let pending: number | undefined;
  let disposed = false;
  const observer = new ResizeObserver(([entry]) => {
    if (disposed || !entry) return;
    const rect = entry.contentRect;
    if (!rect.width || !rect.height) return;
    const changed = previous && (previous.width !== rect.width || previous.height !== rect.height);
    previous = rect;
    if (!changed || pending !== undefined) return;
    pending = view.requestAnimationFrame(() => {
      pending = undefined;
      emit('reflow');
    });
  });
  observer.observe(stream);
  onCleanup(() => {
    disposed = true;
    observer.disconnect();
    if (pending !== undefined) view.cancelAnimationFrame(pending);
  });
}, { immediate: true });

// 外层只观察每段的位置。相邻段、编辑行和末尾继续使用原来的逐行观察器。
const { RowGroup } = useReaderBlocks(props, rows);

// 将插槽的响应式依赖留在单条消息内，流式增量无需遍历历史占位或重绘其他消息。
function RowContent({ message, render }: { message: UiMessage; render?: Slot }) {
  return render?.({
    message,
    mine: message.role === 'user',
    speaker: speakerFor(message.extra, props.name || '森屿', props.avatar),
  });
}

// 画廊可能指向尚未挂载的远端楼层。先同时展开分段和行，再让真实文章居中。
async function reveal(id: number, current: () => boolean) {
  if (!current()) return;
  const wasVisible = rows.state.visible.has(id);
  if (rows.enabled.value && !wasVisible) rows.state.markVisible(id);
  await nextTick();
  if (!current()) {
    if (!wasVisible) rows.state.markHidden(id, 0);
    return;
  }
  const article = props.stream.querySelector<HTMLElement>(`article[data-kd-vm-id="n:${id}"]`);
  article?.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
}
defineExpose({ reveal });

const canObserve = typeof IntersectionObserver !== 'undefined';
// 元素跨文档，传入明确的根节点。只在行实际替换时重新观察，避免每次打开抽屉都解绑整列。
const vRow: ObjectDirective<HTMLElement, number> = {
  mounted(el, { value }) { rows.bindRow(value, { rootEl: el }); },
  beforeUnmount(_, { value }) { rows.bindRow(value, null); },
};
</script>

<template>
  <RowGroup
    v-for="n in Math.ceil(messages.length / groupSize)" :key="n"
    v-slot="{ start, batch }" :start="(n - 1) * groupSize">
    <template v-for="(m, i) in batch" :key="m.id">
      <div
        v-if="canObserve && !rows.isActive(m.id, start + i)" v-row="m.id" aria-hidden="true"
        :style="{ height: rows.state.placeholderHeight(m.id, m.role) + 'px' }" />
      <article v-else v-row="m.id" :class="{ mine: m.role === 'user' }">
        <RowContent :message="m" :render="$slots.default" />
      </article>
    </template>
  </RowGroup>
</template>
