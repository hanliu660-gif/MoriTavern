// 两种消息视图共用一次生图触发，画廊目标由 Volume 校验并交给当前画布。
import { watch, type Ref } from 'vue';
import type { UiMessage } from '../sseReducer';
import { useImageGenStore } from '../stores/imageGen';

export function useChatImageGen(
  generating: Ref<boolean>,
  currentSessionId: Ref<string | null>,
  messages: Ref<UiMessage[]>,
): void {
  const imgStore = useImageGenStore();

  watch(generating, (now, prev) => {
    if (prev && !now && currentSessionId.value) {
      const last = [...messages.value]
        .reverse()
        .find((m) => m.role === 'assistant' && m.id > 0 && !m.streaming);
      if (last) {
        const swipeIdx = typeof last.extra?.swipe_id === 'number' ? last.extra.swipe_id : 0;
        void imgStore.handleAssistantReplyCompleted(
          currentSessionId.value,
          last.id,
          last.content,
          swipeIdx,
        );
      }
    }
  });
}
