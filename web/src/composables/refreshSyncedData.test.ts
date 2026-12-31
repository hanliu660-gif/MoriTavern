// @vitest-environment happy-dom
import { beforeEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import type { SyncReport } from '../api/sync';
import { useCharacterPresets } from '../stores/characterPresets';
import { refreshSyncedData, receiveSyncResult } from './refreshSyncedData';

vi.mock('../api/presets', () => ({
  listPresets: vi.fn().mockResolvedValue({ presets: [{ id: 'p', name: '合成预设' }], character_bindings: { c: 'p' } }),
}));
vi.mock('./useUserPersona', () => ({ useUserPersona: () => ({ load: vi.fn() }) }));

beforeEach(() => setActivePinia(createPinia()));
function app() {
  return {
    resetImportedScriptAuthorizations: vi.fn().mockResolvedValue(undefined),
    loadSettings: vi.fn(), loadPromptInject: vi.fn(), loadRegexScripts: vi.fn(),
    loadPresetRegexScripts: vi.fn(), loadCharacters: vi.fn(),
    loadTokenTotals: vi.fn(), currentSessionId: null, selectCharacter: vi.fn(), currentCharacterId: 'c', generating: true,
  };
}
it('接收写入清单后先撤旧授权，再重载角色，不把跳过清单误作全库重查', async () => {
  const store = app();
  await refreshSyncedData(store, { characters_merged: 1, script_authorization_reset_ids: ['c'] } as SyncReport);
  expect(store.resetImportedScriptAuthorizations).toHaveBeenCalledWith(['c']);
  expect(store.resetImportedScriptAuthorizations.mock.invocationCallOrder[0]).toBeLessThan(store.loadCharacters.mock.invocationCallOrder[0]);
  await refreshSyncedData(store, { script_authorization_reset_ids: [] } as unknown as SyncReport);
  expect(store.resetImportedScriptAuthorizations).toHaveBeenLastCalledWith([]);
  await refreshSyncedData(store, { characters_merged: 1 } as SyncReport);
  expect(store.resetImportedScriptAuthorizations).toHaveBeenLastCalledWith(undefined);
});
it('远端推送回执不撤本地授权，双向拉取中断或缺失回执则重新核对', async () => {
  const store = app();
  const report = { characters_merged: 1, script_authorization_reset_ids: ['c'] } as SyncReport;
  await receiveSyncResult(store, 'push', async () => report);
  expect(store.resetImportedScriptAuthorizations).not.toHaveBeenCalled();
  await receiveSyncResult(store, 'pull', async () => ({ report, meta: {} }));
  expect(store.resetImportedScriptAuthorizations).toHaveBeenCalledWith(['c']);
  await expect(receiveSyncResult(store, 'both', async () => { throw new Error('连接中断'); })).rejects.toThrow('连接中断');
  expect(store.resetImportedScriptAuthorizations).toHaveBeenCalledTimes(2);
  await expect(receiveSyncResult(store, 'pull', async () => undefined as unknown as SyncReport)).rejects.toThrow('回执');
  expect(store.resetImportedScriptAuthorizations).toHaveBeenCalledTimes(3);
});
it('只同步预设也刷新角色绑定、顶栏与已经挂载的预设选择器', async () => {
  const store = app();
  const changed = vi.fn();
  window.addEventListener('mori:presets-synced', changed, { once: true });
  await refreshSyncedData(store, { configs_updated: 1, mode: 'merge' } as SyncReport);
  expect(useCharacterPresets().presetBindings.c).toBe('p');
  expect(changed).toHaveBeenCalledOnce();
  expect(store.selectCharacter).not.toHaveBeenCalled();
});
it('仅镜像会话和小手机时不刷新本机配置，生成过程中不切换角色', async () => {
  const store = app();
  await refreshSyncedData(store, { configs_updated: 1, configs_applied: false, sessions_merged: 1, mode: 'mirror' } as SyncReport);
  expect(store.loadSettings).not.toHaveBeenCalled();
  expect(store.loadCharacters).toHaveBeenCalledOnce();
  expect(store.selectCharacter).not.toHaveBeenCalled();
});

it.each(['角色', '会话'])('刷新同步资料期间更换%s后，不打断新目标的选择', async target => {
  const store = { ...app(), generating: false, currentSessionId: 's' };
  store.loadCharacters.mockImplementation(async () => {
    if (target === '角色') store.currentCharacterId = 'other';
    else store.currentSessionId = 'other';
  });
  await refreshSyncedData(store, { sessions_merged: 1 } as SyncReport);
  expect(store.selectCharacter).not.toHaveBeenCalled();
});

it('同步后保留原目标时正常重选，以读取新消息', async () => {
  const store = { ...app(), generating: false };
  await refreshSyncedData(store, { messages_merged: 2 } as SyncReport);
  expect(store.selectCharacter).toHaveBeenCalledExactlyOnceWith('c');
});
