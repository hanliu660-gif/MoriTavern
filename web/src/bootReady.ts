// 首屏就绪协调器（双端统一启动规范）：
// 1) App.vue 在 P0 核心数据（角色列表 + 设置）落地并完成首帧绘制后调用 markFirstScreenReady()；
// 2) SplashScreen.vue 等待「主题 CSS + 最短柔和时长 + 首屏就绪（带上限兜底）」后平滑淡出；
// 3) 首帧绘制后通知原生壳（Windows 隐藏窗口展示 / Android SplashScreen 释放），彻底消除白屏闪切。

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

/** 通知原生壳（Android SplashScreen / 桌面隐藏窗口）前端首帧已绘制完成。 */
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
