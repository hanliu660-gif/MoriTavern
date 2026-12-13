// 安全模式（连续启动崩溃自动触发 / 手动触发）+ 一键整库抢救备份：
// 防止某张异常重前端角色卡的 HTML/JS 死循环导致启动即白屏卡死；安全模式下强制临时关闭全部 HTML/JS 渲染，
// 且不改写用户原有偏好，随时可一键导出整库备份（不含 API 密钥）或退出安全模式恢复正常。
import { ref } from 'vue';
import { request } from '../api/client';
import { saveExportFile } from '../exportFile';
import { showToast } from './useFeedback';
import { reportExportSuccess } from './useExportFeedback';

const SAFE_MODE_KEY = 'kedai.safeMode';
const BOOT_PENDING_KEY = 'kedai.bootPendingTs';
const BOOT_STREAK_KEY = 'kedai.bootCrashStreak';
const CRASH_STREAK_THRESHOLD = 3;
const STABLE_BOOT_MS = 5000;

export const safeModeActive = ref<boolean>(false);
export const rescueBusy = ref<boolean>(false);

let bootInitDone = false;
let stableTimer: ReturnType<typeof setTimeout> | null = null;

function readStorage(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorage(key: string, value: string | null): void {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    // 忽略存储不可用
  }
}

/** 启动期崩溃检测：若连续 3 次启动均未存活超过 5 秒，自动激活安全模式兜底 */
export function initSafeModeGuard(): boolean {
  if (bootInitDone) return safeModeActive.value;
  bootInitDone = true;

  const urlSafe =
    typeof window !== 'undefined' &&
    new URLSearchParams(window.location.search).get('safe') === '1';
  const manualSafe = readStorage(SAFE_MODE_KEY) === '1';

  let streak = Number(readStorage(BOOT_STREAK_KEY) || '0') || 0;
  const pendingTs = Number(readStorage(BOOT_PENDING_KEY) || '0') || 0;
  const now = Date.now();
  // 上一次启动未完成稳定计时（且距今在 5 分钟内），视为异常退出/卡死强杀
  if (pendingTs > 0 && now - pendingTs < 5 * 60 * 1000) {
    streak += 1;
  } else {
    streak = 0;
  }
  writeStorage(BOOT_STREAK_KEY, String(streak));
  writeStorage(BOOT_PENDING_KEY, String(now));

  if (urlSafe || manualSafe || streak >= CRASH_STREAK_THRESHOLD) {
    safeModeActive.value = true;
  }

  if (stableTimer) clearTimeout(stableTimer);
  stableTimer = setTimeout(() => {
    writeStorage(BOOT_PENDING_KEY, null);
    writeStorage(BOOT_STREAK_KEY, '0');
  }, STABLE_BOOT_MS);

  return safeModeActive.value;
}

export function enterSafeMode(): void {
  writeStorage(SAFE_MODE_KEY, '1');
  safeModeActive.value = true;
  showToast('已进入安全模式：临时关闭全部角色卡 HTML/JS 渲染', 'info');
}

export function exitSafeMode(): void {
  writeStorage(SAFE_MODE_KEY, null);
  writeStorage(BOOT_PENDING_KEY, null);
  writeStorage(BOOT_STREAK_KEY, '0');
  safeModeActive.value = false;
  showToast('已退出安全模式，恢复正常渲染', 'success');
}

export function resetSafeModeForTest(): void {
  bootInitDone = false;
  if (stableTimer) {
    clearTimeout(stableTimer);
    stableTimer = null;
  }
  safeModeActive.value = false;
  rescueBusy.value = false;
}

/** 一键整库抢救备份（不含 API 密钥） */
export async function exportRescueBackup(): Promise<boolean> {
  if (rescueBusy.value) return false;
  rescueBusy.value = true;
  try {
    const data = await request<Record<string, unknown>>('/export/rescue-bundle');
    const stamp = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19);
    const fileName = `moritavern-rescue-${stamp}.json`;
    const res = await saveExportFile(fileName, JSON.stringify(data, null, 2));
    if (res.saved) {
      reportExportSuccess(res, '已导出整库抢救备份');
    }
    return res.saved;
  } catch (e: unknown) {
    showToast(`抢救备份导出失败：${e instanceof Error ? e.message : String(e)}`, 'error');
    return false;
  } finally {
    rescueBusy.value = false;
  }
}
