// 仅在 Android 上生成酒馆回复期间保持前台服务，组件卸载后停止。
import { onUnmounted, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { isAndroidTauri } from '../platform';

const START_EVENT = 'kedai://keepalive-start';
const STOP_EVENT = 'kedai://keepalive-stop';

export function useKeepAlive(): void {
  if (!isAndroidTauri) return;

  const store = useAppStore();
  const { generating } = storeToRefs(store);
  let active = false;

  async function emit(name: string): Promise<void> {
    try {
      const { emit: tauriEmit } = await import('@tauri-apps/api/event');
      await tauriEmit(name);
    } catch (e) {
      console.warn('[kedai] 前台服务保活事件发送失败', e);
    }
  }

  // setup 期创建:自动绑定组件作用域,随组件卸载一并停止
  watch(
    generating,
    (shouldBeActive) => {
      if (shouldBeActive === active) return;
      active = shouldBeActive;
      void emit(active ? START_EVENT : STOP_EVENT);
    },
    { immediate: true },
  );

  onUnmounted(() => {
    // 应用关闭/整页刷新时确保服务停止,避免残留常驻通知
    if (active) void emit(STOP_EVENT);
  });
}
