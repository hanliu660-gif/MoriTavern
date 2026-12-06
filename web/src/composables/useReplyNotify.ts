// 后台生成完成系统通知（Android 原生通知 / Windows 任务栏闪烁 / 浏览器 Notification）：
// 玩家切后台或锁屏等长回复时，生成结束立刻推系统通知提醒，点开直达聊天页，无需死盯屏幕。
import { onBeforeUnmount, onMounted, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { inTauri } from '../platform';

const NOTIFY_EVENT = 'kedai://notify-reply';
const DEFAULT_TITLE = 'MoriTavern';

/** 清洗思考标签与 HTML，提取通知预览摘要 */
export function buildReplyPreview(raw: string, maxChars = 60): string {
  const stripped = raw
    .replace(/<(?:think|thinking|reasoning|analysis|UpdateVariable)[\s\S]*?<\/(?:think|thinking|reasoning|analysis|UpdateVariable)>/gi, '')
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
  if (!stripped) return '点击返回查看最新回复';
  return stripped.length <= maxChars ? stripped : `${stripped.slice(0, maxChars)}…`;
}

export async function dispatchBackgroundReplyNotification(title: string, body: string): Promise<void> {
  if (typeof document !== 'undefined') {
    document.title = `【新回复】${DEFAULT_TITLE}`;
  }
  if (inTauri) {
    try {
      const { emit } = await import('@tauri-apps/api/event');
      await emit(NOTIFY_EVENT, { title, body });
    } catch {
      // 忽略通知事件通道不可用
    }
  }
  if (typeof Notification !== 'undefined' && Notification.permission === 'granted') {
    try {
      const n = new Notification(title, { body, tag: 'moritavern-reply' });
      n.onclick = () => {
        window.focus();
        n.close();
      };
    } catch {
      // 某些 WebView 构造 Notification 会抛错，静默退化
    }
  }
}

export function useReplyNotify(): void {
  const store = useAppStore();
  const { generating, messages, currentCharacterName, notifyOnBackgroundReply, lastError } = storeToRefs(store);

  function restoreTitle(): void {
    if (typeof document !== 'undefined' && !document.hidden && document.title.startsWith('【新回复】')) {
      document.title = DEFAULT_TITLE;
    }
  }

  onMounted(() => {
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', restoreTitle);
    }
  });
  onBeforeUnmount(() => {
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', restoreTitle);
    }
  });

  watch(generating, (isGen, wasGen) => {
    if (!wasGen || isGen) return;
    if (!notifyOnBackgroundReply.value || lastError.value) return;
    if (typeof document === 'undefined' || !document.hidden) return;
    const last = messages.value[messages.value.length - 1];
    if (!last || last.role !== 'assistant' || !last.content.trim()) return;
    const speaker =
      (typeof last.extra?.speaker_name === 'string' && last.extra.speaker_name.trim()) ||
      currentCharacterName.value ||
      DEFAULT_TITLE;
    void dispatchBackgroundReplyNotification(`${speaker} 已回复`, buildReplyPreview(last.content));
  });
}
