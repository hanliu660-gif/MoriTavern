// 角色前台活跃游玩计时器（Character Hub 双轨时长心跳）：
// - 仅在前台可见、已选中角色，且最近 3 分钟内有真实交互或正在流式回复时累计
// - 每 60 秒批量上报一次，切角色 / 切后台 / 页面关闭时通过 keepalive 立即落盘
import { onMounted, onUnmounted, watch } from 'vue';
import { useAppStore } from '../store';
import { recordCharacterPlaytime } from '../api/characterHub';

const TICK_MS = 10_000;
const IDLE_CUTOFF_MS = 3 * 60 * 1000;
const FLUSH_THRESHOLD_SECS = 60;
const ACTIVITY_EVENTS = ['pointerdown', 'keydown', 'wheel', 'touchstart'] as const;
const READER_FRAME = '.sv-frame-col.reader-mode > .sv-body > .reader-surface > iframe.mori-volume[srcdoc]:not([src]):not([sandbox])';

export function usePlaytimeTracker(): () => void {
  const store = useAppStore();

  let lastActivityAt = Date.now();
  let lastTickAt = Date.now();
  let pendingSecs = 0;
  let pendingCharId: string | null = null;
  let pendingSessionId: string | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;
  let onPage = false;
  let tracking = false;
  let reader: { frame: HTMLIFrameElement; doc: Document } | null = null;

  function startTimer(): void {
    if (!tracking || timer !== null) return;
    lastTickAt = Date.now();
    timer = setInterval(tick, TICK_MS);
  }

  function stopTimer(): void {
    if (timer !== null) clearInterval(timer);
    timer = null;
  }

  function markActive(): void {
    lastActivityAt = Date.now();
    startTimer();
  }

  // 阅读页是独立文档，轻触、滚轮和按键不会冒泡到宿主。只监听交互，不读取正文。
  function onReaderActivity(): void {
    if (reader?.frame.isConnected) markActive();
    else detachReaderActivity();
  }

  function detachReaderActivity(): void {
    if (!reader) return;
    const { doc } = reader;
    reader = null;
    for (const ev of ACTIVITY_EVENTS) doc.removeEventListener(ev, onReaderActivity, true);
    doc.defaultView?.removeEventListener('pagehide', detachReaderActivity);
  }

  function bindReader(frame: HTMLIFrameElement): void {
    // 先验证宿主结构，其他资源帧、沙箱和卡片的文档一律不访问。
    if (!frame.isConnected || frame.ownerDocument !== document || !frame.matches(READER_FRAME)) {
      if (reader?.frame === frame) detachReaderActivity();
      return;
    }
    const doc = frame.contentDocument;
    if (doc === reader?.doc) return;
    detachReaderActivity();
    if (doc?.URL !== 'about:srcdoc') return;
    reader = { frame, doc };
    for (const ev of ACTIVITY_EVENTS) doc.addEventListener(ev, onReaderActivity, { capture: true, passive: true });
    doc.defaultView?.addEventListener('pagehide', detachReaderActivity);
  }

  function onFrameLoad(event: Event): void {
    if (event.target instanceof HTMLIFrameElement) bindReader(event.target);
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
    if (!store.currentCharacterId) {
      return;
    }
    const isActivelyPlaying = store.generating || now - lastActivityAt <= IDLE_CUTOFF_MS;
    if (!isActivelyPlaying) {
      // 空闲时仅保留交互监听，下次触摸或开始回复时从当下重新计时。
      stopTimer();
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

  function stopTracking(keepalive: boolean): void {
    if (!tracking) return;
    tracking = false;
    stopTimer();
    document.removeEventListener('load', onFrameLoad, true);
    detachReaderActivity();
    for (const ev of ACTIVITY_EVENTS) window.removeEventListener(ev, markActive);
    flush(keepalive);
  }

  function syncTracking(): void {
    if (!onPage || document.visibilityState !== 'visible' || !store.currentCharacterId) {
      stopTracking(true);
      return;
    }
    if (tracking) return;
    tracking = true;
    for (const ev of ACTIVITY_EVENTS) window.addEventListener(ev, markActive, { passive: true });
    // 安卓可能在启动遮罩结束后才挂载阅读页。既有帧查一次，后续仅在加载时接入。
    document.addEventListener('load', onFrameLoad, true);
    const frame = document.querySelector<HTMLIFrameElement>(READER_FRAME);
    if (frame) bindReader(frame);
    markActive();
  }

  function onPageShow(): void {
    onPage = true;
    syncTracking();
  }

  function onPageHide(): void {
    onPage = false;
    stopTracking(true);
  }

  watch(
    [() => store.currentCharacterId, () => store.currentSessionId],
    () => {
      // 同角色换会话时也要先结清，不能把上一段时间计到新会话。
      stopTracking(false);
      syncTracking();
    },
  );
  watch(() => store.generating, (active) => {
    if (active) startTimer();
  });

  onMounted(() => {
    if (typeof window === 'undefined') return;
    document.addEventListener('visibilitychange', syncTracking);
    window.addEventListener('pagehide', onPageHide);
    window.addEventListener('pageshow', onPageShow);
    onPageShow();
  });

  onUnmounted(() => {
    if (typeof window === 'undefined') return;
    onPageHide();
    document.removeEventListener('visibilitychange', syncTracking);
    window.removeEventListener('pagehide', onPageHide);
    window.removeEventListener('pageshow', onPageShow);
  });

  // 组件移除 iframe 时并不保证派发 pagehide，由宿主在阅读页卸载前同步解绑。
  return detachReaderActivity;
}
