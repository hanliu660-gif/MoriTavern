// 角色前台活跃游玩计时器（Character Hub 双轨时长心跳）：
// - 仅在前台可见、处于角色扮演模式，且最近 3 分钟内有真实交互或正在流式回复时累计
// - 每 60 秒批量上报一次，切角色 / 切后台 / 页面关闭时通过 keepalive 立即落盘
import { onMounted, onUnmounted, watch } from 'vue';
import { useAppStore } from '../store';
import { recordCharacterPlaytime } from '../api/characterHub';

const TICK_MS = 10_000;
const IDLE_CUTOFF_MS = 3 * 60 * 1000;
const FLUSH_THRESHOLD_SECS = 60;

export function usePlaytimeTracker(): void {
  const store = useAppStore();

  let lastActivityAt = Date.now();
  let lastTickAt = Date.now();
  let pendingSecs = 0;
  let pendingCharId: string | null = null;
  let pendingSessionId: string | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;

  function markActive(): void {
    lastActivityAt = Date.now();
  }

  function flush(keepalive = false): void {
    const cid = pendingCharId;
    const sid = pendingSessionId;
    const secs = Math.floor(pendingSecs);
    if (!cid || secs < 5) {
      pendingSecs = 0;
      return;
    }
    pendingSecs = 0;
    void recordCharacterPlaytime(
      cid,
      { session_id: sid, delta_seconds: Math.min(secs, 180) },
      { keepalive },
    ).catch(() => {
      /* 后端暂不可达时静默忽略，不打扰聊天 */
    });
  }

  function tick(): void {
    const now = Date.now();
    const elapsedSec = Math.min((now - lastTickAt) / 1000, 30);
    lastTickAt = now;

    if (typeof document !== 'undefined' && document.visibilityState !== 'visible') {
      return;
    }
    if (store.appMode !== 'roleplay' || !store.currentCharacterId) {
      return;
    }
    const isActivelyPlaying = store.generating || now - lastActivityAt <= IDLE_CUTOFF_MS;
    if (!isActivelyPlaying) {
      return;
    }

    if (pendingCharId && pendingCharId !== store.currentCharacterId) {
      flush(false);
    }
    pendingCharId = store.currentCharacterId;
    pendingSessionId = store.currentSessionId;
    pendingSecs += elapsedSec;

    if (pendingSecs >= FLUSH_THRESHOLD_SECS) {
      flush(false);
    }
  }

  function onVisibilityChange(): void {
    if (typeof document === 'undefined') return;
    if (document.visibilityState === 'hidden') {
      flush(true);
    } else {
      lastTickAt = Date.now();
      markActive();
    }
  }

  function onPageHide(): void {
    flush(true);
  }

  watch(
    () => store.currentCharacterId,
    (next, prev) => {
      if (prev && prev !== next) {
        flush(false);
      }
      pendingCharId = next ?? null;
      pendingSessionId = store.currentSessionId;
      lastTickAt = Date.now();
      markActive();
    },
  );

  onMounted(() => {
    if (typeof window === 'undefined') return;
    lastTickAt = Date.now();
    markActive();
    const events: Array<keyof WindowEventMap> = ['pointerdown', 'keydown', 'wheel', 'touchstart'];
    for (const ev of events) {
      window.addEventListener(ev, markActive, { passive: true });
    }
    document.addEventListener('visibilitychange', onVisibilityChange);
    window.addEventListener('pagehide', onPageHide);
    timer = setInterval(tick, TICK_MS);
  });

  onUnmounted(() => {
    flush(true);
    if (timer) {
      clearInterval(timer);
      timer = null;
    }
    if (typeof window === 'undefined') return;
    const events: Array<keyof WindowEventMap> = ['pointerdown', 'keydown', 'wheel', 'touchstart'];
    for (const ev of events) {
      window.removeEventListener(ev, markActive);
    }
    document.removeEventListener('visibilitychange', onVisibilityChange);
    window.removeEventListener('pagehide', onPageHide);
  });
}
