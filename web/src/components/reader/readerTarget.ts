import type { useAppStore } from '../../store';

/** 侧栏、搜索、会话列表和分支树共用。失败页再次点选同一目标也应能恢复。 */
export async function openReaderTarget(store: ReturnType<typeof useAppStore>, id: string, character = false) {
  if (!id || store.generating) return false;
  const selected = () => (character ? store.currentCharacterId : store.currentSessionId) === id;
  if (!selected()) {
    if (character) await store.selectCharacter(id);
    else await store.switchSession(id);
  } else if (store.chatLoadFailure && !store.loadingHistory) {
    await store.retryDataLoad();
  }
  return selected() && !store.chatUnavailable;
}
