// 聊天窗口与全栈生图系统的轻量桥接（从 ChatWindow 抽离，守住单文件行数门禁）：
//   1. 监听主回复结束自动触发双轨配图（A 轨内联标签 / B 轨副 API 析图）；
//   2. 监听艺术画廊「跳楼层」定位事件并平滑滚动到原消息。
import { nextTick, onBeforeUnmount, watch, type Ref } from 'vue';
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

  function onJumpMessageFloor(ev: Event): void {
    const detail = (ev as CustomEvent<{ messageId?: number }>).detail;
    const targetId = detail?.messageId;
    if (!targetId) return;
    void nextTick(() => {
      setTimeout(() => {
        const el = document.querySelector<HTMLElement>(
          `.sv-msg[data-kd-msg-id="${targetId}"], .sv-msg[data-kd-vm-id="n:${targetId}"], .sv-msg[data-kd-vm-id="${targetId}"]`,
        );
        el?.scrollIntoView({ behavior: 'smooth', block: 'center' });
      }, 180);
    });
  }

  if (typeof window !== 'undefined') {
    window.addEventListener('kedai:jump-message-floor', onJumpMessageFloor);
  }
  onBeforeUnmount(() => {
    if (typeof window !== 'undefined') {
      window.removeEventListener('kedai:jump-message-floor', onJumpMessageFloor);
    }
  });
}
