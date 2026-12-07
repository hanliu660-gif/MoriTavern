// 自动增量同步看守（严格 Opt-in：默认关闭，仅在用户显式启用 auto_sync_enabled 且已配置云账号/WebDAV 时运行）。
// 规则：
// 1. 启动 10 秒后静默拉取一次，若合并到新数据则无感刷新角色列表；
// 2. 每次 AI 回复正常结束后防抖 45 秒静默推送一次；
// 3. 失败不弹窗打断阅读，仅在云端配额满时给出轻提示。
import { onBeforeUnmount, onMounted, watch } from 'vue';
import { storeToRefs } from 'pinia';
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
  const { generating, lastError } = storeToRefs(store);

  let cachedCfg: SyncConfigView | null = null;
  let startupTimer: ReturnType<typeof setTimeout> | null = null;
  let pushTimer: ReturnType<typeof setTimeout> | null = null;
  let inFlight = false;

  async function refreshCfg(): Promise<SyncConfigView | null> {
    try {
      const res = await getSyncConfig();
      cachedCfg = res.config;
      return cachedCfg;
    } catch {
      return cachedCfg;
    }
  }

  function hasTarget(cfg: SyncConfigView | null): 'cloud' | 'webdav' | null {
    if (!cfg || !cfg.auto_sync_enabled) return null;
    if (cfg.cloud_logged_in) return 'cloud';
    if (cfg.webdav_url.trim()) return 'webdav';
    return null;
  }

  async function executeSilent(direction: 'pull' | 'push'): Promise<void> {
    if (inFlight) return;
    const cfg = cachedCfg ?? (await refreshCfg());
    const target = hasTarget(cfg);
    if (!target) return;
    inFlight = true;
    try {
      const report =
        target === 'cloud'
          ? (await runCloudSync(direction, 'merge')).report
          : await runWebdavSync(direction, 'merge');
      if (
        direction === 'pull' &&
        (report.characters_merged > 0 || report.sessions_merged > 0 || report.messages_merged > 0)
      ) {
        await store.loadCharacters().catch(() => {});
        if (store.currentCharacterId) {
          await store.selectCharacter(store.currentCharacterId).catch(() => {});
        }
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
      cachedCfg = detail;
    }
  }

  onMounted(() => {
    if (typeof window !== 'undefined') {
      window.addEventListener('mori:sync-config-updated', onConfigUpdated);
    }
    startupTimer = setTimeout(() => {
      void refreshCfg().then((cfg) => {
        if (hasTarget(cfg)) {
          void executeSilent('pull');
        }
      });
    }, STARTUP_PULL_DELAY_MS);
  });

  onBeforeUnmount(() => {
    if (typeof window !== 'undefined') {
      window.removeEventListener('mori:sync-config-updated', onConfigUpdated);
    }
    if (startupTimer) clearTimeout(startupTimer);
    if (pushTimer) clearTimeout(pushTimer);
  });

  watch(generating, (isGen, wasGen) => {
    if (!wasGen || isGen || lastError.value) return;
    if (!hasTarget(cachedCfg)) return;
    if (pushTimer) clearTimeout(pushTimer);
    pushTimer = setTimeout(() => {
      void executeSilent('push');
    }, POST_REPLY_DEBOUNCE_MS);
  });
}
