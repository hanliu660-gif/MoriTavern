import { onBeforeUnmount, onMounted } from 'vue';
import { getLanReceiveState, type LanHostStatus, type LanReceiveState } from '../api/sync';
import type { useAppStore } from '../store';
import { showToast } from './useFeedback';

const LAN_EVENT = 'mori:sync-lan-status';
const CHECK_INTERVAL = 2_000;
const MAX_FAILURES = 3;

type HostState = Pick<LanHostStatus, 'active' | 'receiving' | 'receive_revision'>;

export function announceLanState(status: HostState): void {
  // 只传状态和本机接收序号，不能把整个主机对象发给其他视图。
  const { active, receiving, receive_revision } = status;
  window.dispatchEvent(new CustomEvent(LAN_EVENT, { detail: { active, receiving, receive_revision } }));
}

/** 主机允许被动收件时仅复核授权，避免打断当前草稿或切换会话。 */
export function useLanReceipts(store: Pick<ReturnType<typeof useAppStore>,
  'resetImportedScriptAuthorizations' | 'importedScriptCheckPending'>) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running = false;
  let disposed = false;
  let checking = false;
  let revision = 0;
  let epoch = 0;
  let failures = 0;
  let reviewing = 0;
  let pending = false;
  let reviewFailures = 0;

  function stopTimer(): void {
    if (timer != null) clearTimeout(timer);
    timer = undefined;
  }
  function schedule(): void {
    stopTimer();
    if (disposed || document.hidden || checking) return;
    if (running && failures < MAX_FAILURES) {
      timer = setTimeout(() => void poll(), CHECK_INTERVAL * (2 ** failures));
    } else if (!running && pending && reviewFailures < MAX_FAILURES) {
      timer = setTimeout(recheck, CHECK_INTERVAL * (2 ** reviewFailures));
    }
  }
  function recheck(): void {
    // 详情可能暂时读不到。授权门保持关闭，快速连收时只处理最后一轮核对的结果。
    const ticket = ++reviewing;
    pending = false;
    void store.resetImportedScriptAuthorizations()
      .then(() => store.importedScriptCheckPending, () => true)
      .then(retry => {
        if (disposed || ticket !== reviewing) return;
        pending = retry;
        reviewFailures = pending ? reviewFailures + 1 : 0;
        if (reviewFailures === MAX_FAILURES) {
          showToast('暂时无法核对角色授权，脚本已暂停。返回应用后会重试。', 'info');
        }
        if (!running) schedule();
      });
  }
  function observe(status: HostState): void {
    if (disposed || !status || typeof status.active !== 'boolean') return;
    ++epoch;
    const wasRunning = running;
    running = status.active || !!status.receiving;
    failures = 0;
    if (status.receive_revision != null && status.receive_revision > revision) {
      revision = status.receive_revision;
      reviewFailures = 0;
      recheck();
    } else if ((wasRunning && !running && status.receive_revision == null) ||
               (pending && reviewFailures < MAX_FAILURES)) {
      recheck();
    }
    schedule();
  }
  async function poll(): Promise<void> {
    if (disposed || checking || !running || document.hidden) return;
    checking = true;
    const stamp = epoch;
    try {
      const next: LanReceiveState = await getLanReceiveState();
      if (stamp === epoch) observe(next);
    } catch {
      if (stamp === epoch && !disposed) {
        if (++failures === 1) recheck();
        if (failures === MAX_FAILURES) {
          showToast('暂时读不到局域网收件状态，返回应用后会重新检查。', 'info');
        }
      }
    } finally {
      checking = false;
      schedule();
    }
  }
  function resume(): void {
    stopTimer();
    if (disposed || document.hidden) return;
    failures = 0;
    reviewFailures = 0;
    if (running) void poll();
    else if (pending) recheck();
  }
  function onState(event: Event): void {
    observe((event as CustomEvent<HostState>).detail);
  }
  onMounted(() => {
    window.addEventListener(LAN_EVENT, onState);
    window.addEventListener('focus', resume);
    document.addEventListener('visibilitychange', resume);
  });
  onBeforeUnmount(() => {
    disposed = true;
    ++epoch;
    stopTimer();
    window.removeEventListener(LAN_EVENT, onState);
    window.removeEventListener('focus', resume);
    document.removeEventListener('visibilitychange', resume);
  });
  return observe;
}
