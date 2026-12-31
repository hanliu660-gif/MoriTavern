// 自动增量同步看守（严格 Opt-in：默认关闭，仅在用户显式启用 auto_sync_enabled 且已配置云账号/WebDAV 时运行）。
// 规则：
// 1. 启动 10 秒后静默拉取一次，若合并到新数据则无感刷新角色列表；
// 2. 每次 AI 回复正常结束后防抖 45 秒静默推送一次；
// 3. 失败不弹窗打断阅读，仅在云端配额满时给出轻提示。
import { onBeforeUnmount, onMounted, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { receiveSyncResult } from './refreshSyncedData';
import { useLanReceipts } from './useLanReceipts';
import { useAppStore } from '../store';
import {
  getSyncConfig,
  runCloudSync,
  runWebdavSync,
  type SyncConfigView,
} from '../api/sync';
import { showToast } from './useFeedback';

const STARTUP_PULL_DELAY_MS = 10_000;
const POST_REPLY_DEBOUNCE_MS = 45_000;

export function useAutoSync(): void {
  const store = useAppStore();
  const observeLan = useLanReceipts(store);
  const { generating, lastError } = storeToRefs(store);

  let cachedCfg: SyncConfigView | null = null;
  let startupTimer: ReturnType<typeof setTimeout> | null = null;
  let pushTimer: ReturnType<typeof setTimeout> | null = null;
  let inFlight = false;

  let paused = false;
  let generation = 0;

  function pauseUntilConfirmed(): void {
    paused = true;
    generation++;
    if (pushTimer) clearTimeout(pushTimer);
    pushTimer = null;
  }

  function onConfirmed(ev: Event): void {
    generation++;
    paused = false;
    onConfigUpdated(ev);
  }

  function hasTarget(cfg: SyncConfigView | null): 'cloud' | 'webdav' | null {
    if (!cfg || cfg.auto_sync_enabled !== true) return null;
    if (cfg.cloud_logged_in === true) return typeof cfg.cloud_url === 'string' && cfg.cloud_url.trim() ? 'cloud' : null;
    if (cfg.cloud_logged_in === false && typeof cfg.webdav_url === 'string' && cfg.webdav_url.trim()) return 'webdav';
    return null;
  }

  async function executeSilent(direction: 'pull' | 'push'): Promise<void> {
    if (inFlight || paused) return;
    inFlight = true;
    const started = generation;
    try {
      // 以执行当下的服务端偏好为准，读取失败时绝不沿用旧范围。
      const { config, lan } = await getSyncConfig();
      if (lan) observeLan(lan);
      if (paused || started !== generation) return;
      cachedCfg = config;
      const target = hasTarget(config);
      if (!target) return;
      const report = await receiveSyncResult(store, direction, async () =>
        target === 'cloud'
          ? (await runCloudSync(direction, 'merge')).report
          : runWebdavSync(direction, 'merge'));
      if (report.remote_copies) {
        showToast('远端不同版本已备份至本机 backups/sync-conflicts。', 'info');
      }
      if (report.conflicts || report.forks || report.skipped_sessions) {
        showToast('同步时有冲突、分支或跳过的会话，请到「数据与备份」核对。', 'info');
      }
    } catch (e) {
      const msg = (e as Error)?.message || '';
      if (msg.includes('配额')) {
        showToast(`自动同步提醒：${msg}`, 'error');
      } else {
        console.debug('[mori-auto-sync] 静默同步跳过:', msg);
      }
    } finally {
      inFlight = false;
    }
  }

  function onConfigUpdated(ev: Event): void {
    const detail = (ev as CustomEvent<SyncConfigView>).detail;
    if (detail) {
      generation++;
      cachedCfg = detail;
    }
  }

  onMounted(() => {
    if (typeof window !== 'undefined') {
      window.addEventListener('mori:sync-config-updated', onConfigUpdated);
      window.addEventListener('mori:sync-preferences-pending', pauseUntilConfirmed);
      window.addEventListener('mori:sync-preferences-confirmed', onConfirmed);
    }
    startupTimer = setTimeout(() => {
      void executeSilent('pull');
    }, STARTUP_PULL_DELAY_MS);
  });

  onBeforeUnmount(() => {
    if (typeof window !== 'undefined') {
      window.removeEventListener('mori:sync-config-updated', onConfigUpdated);
      window.removeEventListener('mori:sync-preferences-pending', pauseUntilConfirmed);
      window.removeEventListener('mori:sync-preferences-confirmed', onConfirmed);
    }
    pauseUntilConfirmed();
    if (startupTimer) clearTimeout(startupTimer);
    if (pushTimer) clearTimeout(pushTimer);
  });

  watch(generating, (isGen, wasGen) => {
    if (!wasGen || isGen || lastError.value) return;
    if (paused || !hasTarget(cachedCfg)) return;
    if (pushTimer) clearTimeout(pushTimer);
    pushTimer = setTimeout(() => {
      void executeSilent('push');
    }, POST_REPLY_DEBOUNCE_MS);
  });
}
