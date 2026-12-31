import type { useAppStore } from '../store';
import type { SyncDirection, SyncReport } from '../api/sync';
import { useCharacterPresets } from '../stores/characterPresets';
import { useUserPersona } from './useUserPersona';

type SyncStore = Pick<ReturnType<typeof useAppStore>,
  'resetImportedScriptAuthorizations' |
  'loadSettings' | 'loadPromptInject' | 'loadRegexScripts' | 'loadPresetRegexScripts' |
  'loadTokenTotals' | 'currentSessionId' | 'currentCharacterId' | 'loadCharacters' | 'selectCharacter' | 'generating'>;

// 双向同步可能在本地入库后才收到另一端的失败回执，此时也要复核本地脚本。
export async function receiveSyncResult<T extends SyncReport | { report: SyncReport }>(
  store: SyncStore,
  direction: SyncDirection,
  run: () => Promise<T>,
): Promise<T> {
  let result: T;
  let report: SyncReport;
  try {
    result = await run();
    if (!result || typeof result !== 'object') throw new Error('未收到完整的同步回执，请核对资料。');
    report = 'report' in result ? result.report : result;
    if (!report || typeof report !== 'object') throw new Error('缺少同步回执，请核对资料。');
  } catch (error) {
    if (direction !== 'push') {
      await store.resetImportedScriptAuthorizations().catch(() => undefined);
    }
    throw error;
  }
  if (direction !== 'push') await refreshSyncedData(store, report);
  return result;
}

// 两个入口共用刷新逻辑。配置变更不能依赖角色数，正在生成时不重选角色。
export async function refreshSyncedData(store: SyncStore, report: SyncReport) {
  const { currentCharacterId, currentSessionId } = store;
  await store.resetImportedScriptAuthorizations(report.script_authorization_reset_ids);
  const jobs: Promise<unknown>[] = [];
  const reload = report.configs_applied ?? (report.configs_updated > 0 || report.mode === 'mirror');
  if (reload) {
    jobs.push(useCharacterPresets().refresh());
    jobs.push(useUserPersona().load(), store.loadSettings(), store.loadPromptInject(),
      store.loadRegexScripts(), store.loadPresetRegexScripts(store.currentCharacterId));
  }
  if (report.usage_synced) jobs.push(store.loadTokenTotals(store.currentSessionId ?? undefined));
  const changed = report.characters_merged || report.sessions_merged || report.messages_merged ||
    report.world_books_merged || report.characters_deleted || report.sessions_deleted || report.world_books_deleted;
  if (changed) jobs.push(store.loadCharacters());
  const results = await Promise.allSettled(jobs);
  if (reload) window.dispatchEvent(new Event('mori:presets-synced'));
  if (changed && currentCharacterId && !store.generating &&
      currentCharacterId === store.currentCharacterId && currentSessionId === store.currentSessionId) {
    await store.selectCharacter(currentCharacterId);
  }
  if (results.some(result => result.status === 'rejected')) throw new Error('资料已同步，部分页面未能刷新，请重新打开。');
}
