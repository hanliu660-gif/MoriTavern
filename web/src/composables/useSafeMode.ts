// 安全模式暂停角色卡 HTML、脚本和酒馆插件，原有渲染偏好保持不变。
import { ref } from 'vue';

const MANUAL = 'kedai.safeMode';
const ATTEMPT = 'kedai.bootAttempt.v2';
const MAX_AGE = 5 * 60 * 1000;
const THRESHOLD = 3;

export const safeModeActive = ref(false);
export const safeModeReason = ref<'manual' | 'interrupted' | 'link'>('manual');
let initialized = false;
let pending: string | null = null;
let cleanup: (() => void) | undefined;

function read(key: string): string | null {
  try { return localStorage.getItem(key); } catch { return null; }
}

function write(key: string, value: string | null) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key,value);
  } catch { /* 存储不可用时，仍允许手动进入与退出。 */ }
}

function interruptions(now: number) {
  try {
    const last = JSON.parse(read(ATTEMPT) || 'null');
    if (last && Number.isSafeInteger(last.at) && last.at <= now && now - last.at < MAX_AGE &&
      Number.isInteger(last.count) && last.count >= 0 && last.count < THRESHOLD) return last.count + 1;
  } catch { /* 不把残缺的标记算成崩溃。 */ }
  return 0;
}

// 首屏已绘制、用户正常离开或切后台均结束这次检查。旧窗口不能清掉新窗口的记录。
export function finishSafeBoot() {
  cleanup?.();
  cleanup = undefined;
  if (pending !== null && read(ATTEMPT) === pending) write(ATTEMPT,null);
  pending = null;
}

export function initSafeModeGuard(): boolean {
  if (initialized) return safeModeActive.value;
  initialized = true;
  const fromLink = typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('safe') === '1';
  const manual = read(MANUAL) === '1';
  const now = Date.now();
  const count = interruptions(now);
  // 旧版五秒计时把快速重开也算作异常，不继承它的计数。
  for (const old of ['kedai.bootPendingTs','kedai.bootCrashStreak']) if (read(old) !== null) write(old,null);
  if (manual || fromLink || count >= THRESHOLD) {
    safeModeReason.value = manual ? 'manual' : fromLink ? 'link' : 'interrupted';
    safeModeActive.value = true;
    write(ATTEMPT,null);
    return true;
  }
  if (typeof document === 'undefined' || document.hidden) return false;
  pending = JSON.stringify({ at:now,count });
  write(ATTEMPT,pending);
  const hidden = () => { if (document.hidden) finishSafeBoot(); };
  window.addEventListener('pagehide',finishSafeBoot);
  document.addEventListener('visibilitychange',hidden);
  // 慢请求不能无限挂着检查。主线程真的卡住时该定时器也无法执行。
  const timer = setTimeout(finishSafeBoot,15000);
  cleanup = () => {
    clearTimeout(timer);
    window.removeEventListener('pagehide',finishSafeBoot);
    document.removeEventListener('visibilitychange',hidden);
  };
  return false;
}

export function enterSafeMode(): void {
  finishSafeBoot();
  write(MANUAL,'1');
  safeModeReason.value = 'manual';
  safeModeActive.value = true;
}

export function exitSafeMode(): void {
  finishSafeBoot();
  write(MANUAL,null);
  write(ATTEMPT,null);
  if (typeof window !== 'undefined') {
    const url = new URL(window.location.href);
    if (url.searchParams.get('safe') === '1') {
      url.searchParams.delete('safe');
      try { window.history.replaceState(window.history.state,'',url); } catch { /* 只影响当前地址。 */ }
    }
  }
  safeModeActive.value = false;
}

export function resetSafeModeForTest(): void {
  cleanup?.();
  cleanup = undefined;
  pending = null;
  initialized = false;
  safeModeActive.value = false;
  safeModeReason.value = 'manual';
}
