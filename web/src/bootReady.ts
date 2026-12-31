// 首屏就绪协调器（双端统一启动规范）：
// App.vue 在核心数据落地并更新 DOM 后标记就绪。电脑端还要等主题和阅读框架，
// 由 SplashScreen.vue 通知桌面窗口显示。安卓端按阅读页动效进度释放系统启动窗。

let resolved = false;
let resolveFn: (() => void) | null = null;
let readyPromise: Promise<void> = new Promise<void>((resolve) => {
  resolveFn = resolve;
});

/** 标记首屏主区与 P0 核心数据已就绪，允许启动屏丝滑揭幕。 */
export function markFirstScreenReady(): void {
  if (resolved) return;
  resolved = true;
  resolveFn?.();
  resolveFn = null;
}

/** 等待首屏主区就绪（幂等；已就绪时立即 resolve）。 */
export function whenFirstScreenReady(): Promise<void> {
  return readyPromise;
}

/** 仅供单测重置模块态。 */
export function __resetFirstScreenReadyForTest(): void {
  resolved = false;
  readyPromise = new Promise<void>((resolve) => {
    resolveFn = resolve;
  });
}

let nativeNotified = false;

/** 通知原生壳（Android SplashScreen / 桌面隐藏窗口）首屏已经可以展示。 */
export function notifyNativeFirstFrame(): void {
  if (nativeNotified || typeof window === 'undefined') return;
  nativeNotified = true;

  // Android 原生桥：同步释放 androidx.core.splashscreen
  try {
    const bars = (
      window as { KedaiSystemBars?: { notifyFirstFrameReady?: () => void } }
    ).KedaiSystemBars;
    bars?.notifyFirstFrameReady?.();
  } catch {
    // 非 Android 或旧版原生壳静默跳过
  }

  // Tauri 桌面壳：通知窗口可以无白屏展示
  if ('__TAURI_INTERNALS__' in window) {
    void import('@tauri-apps/api/event')
      .then(({ emit }) => emit('kedai://first-frame-ready'))
      .catch(() => undefined);
  }
}
