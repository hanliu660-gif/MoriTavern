import { onUnmounted, ref } from 'vue';

const key = 'kedai.quick-reply-auto-send.v1';
const changed = 'mori:quick-reply-mode';

export function useQuickReplyMode() {
  const quickAutoSend = ref(false);
  function syncQuickAutoSend() {
    try { quickAutoSend.value = localStorage.getItem(key) === '1'; }
    catch { /* 本次会话仍保留用户的选择。 */ }
  }
  function receive(event: Event) {
    quickAutoSend.value = (event as CustomEvent<boolean>).detail;
  }
  function toggleQuickAutoSend() {
    const value = !quickAutoSend.value;
    try { localStorage.setItem(key, value ? '1' : '0'); }
    catch { /* 禁用本地存储时只切换本次会话。 */ }
    window.dispatchEvent(new CustomEvent(changed, { detail: value }));
  }
  syncQuickAutoSend();
  window.addEventListener(changed, receive);
  onUnmounted(() => window.removeEventListener(changed, receive));
  return { quickAutoSend, syncQuickAutoSend, toggleQuickAutoSend };
}
