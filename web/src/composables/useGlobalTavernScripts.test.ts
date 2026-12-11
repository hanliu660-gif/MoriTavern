import { beforeEach, describe, expect, it, vi } from 'vitest';
import * as scriptsApi from '../api/scripts';
import {
  activeScriptPanel,
  closeScriptPanel,
  enabledGlobalScripts,
  ensureGlobalScriptsLoaded,
  openScriptPanel,
  reloadGlobalScripts,
  resetGlobalTavernScriptsForTest,
  upsertGlobalScriptsFromImport,
} from './useGlobalTavernScripts';

vi.mock('../api/scripts', () => ({
  getScriptTree: vi.fn(),
  saveScriptTree: vi.fn(),
}));

describe('useGlobalTavernScripts', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetGlobalTavernScriptsForTest();
  });

  it('从后端 SQLite 加载全局酒馆脚本并过滤停用/空脚本', async () => {
    vi.mocked(scriptsApi.getScriptTree).mockResolvedValue([
      {
        type: 'script',
        id: 'g-1',
        name: '卢克之光',
        enabled: true,
        content: 'console.log("ok")',
        button: { enabled: false, buttons: [{ name: '🛡 防路由', visible: false }] },
      },
      {
        type: 'script',
        id: 'g-off',
        name: '停用脚本',
        enabled: false,
        content: 'console.log("off")',
      },
      {
        type: 'folder',
        id: 'f-1',
        name: '工具包',
        enabled: true,
        scripts: [
          { type: 'script', id: 'g-2', name: '子脚本', enabled: true, content: 'var x = 1;' },
        ],
      },
    ]);

    const list = await ensureGlobalScriptsLoaded();
    expect(scriptsApi.getScriptTree).toHaveBeenCalledWith('global');
    expect(list.map((s) => s.id)).toEqual(['g-1', 'g-2']);
    expect(list[0]?.buttons).toEqual([{ name: '🛡 防路由', visible: false }]);
    expect(enabledGlobalScripts.value).toHaveLength(2);

    // 二次 ensure 命中缓存不再发请求；reload 强制重拉
    await ensureGlobalScriptsLoaded();
    expect(scriptsApi.getScriptTree).toHaveBeenCalledTimes(1);
    await reloadGlobalScripts();
    expect(scriptsApi.getScriptTree).toHaveBeenCalledTimes(2);
  });

  it('upsertGlobalScriptsFromImport 按脚本名去重覆盖并保存回后端全局库', async () => {
    vi.mocked(scriptsApi.getScriptTree).mockResolvedValue([
      { type: 'script', id: 'old-1', name: '卢克之光 V11.1', enabled: true, content: 'old()' },
      { type: 'script', id: 'keep-1', name: '保留脚本', enabled: true, content: 'keep()' },
    ]);
    vi.mocked(scriptsApi.saveScriptTree).mockResolvedValue(undefined);

    const res = await upsertGlobalScriptsFromImport({
      type: 'script',
      enabled: true,
      name: '卢克之光 V11.1',
      content: 'newCode()',
      button: { enabled: true, buttons: [{ name: '打开面板', visible: true }] },
    });

    expect(res.imported).toHaveLength(1);
    expect(res.totalNodes).toBe(2);
    expect(scriptsApi.saveScriptTree).toHaveBeenCalledTimes(1);
    const [savedTree, scope] = vi.mocked(scriptsApi.saveScriptTree).mock.calls[0];
    expect(scope).toBe('global');
    expect(savedTree.map((n) => n.name)).toEqual(['保留脚本', '卢克之光 V11.1']);
    expect(enabledGlobalScripts.value.find((s) => s.name === '卢克之光 V11.1')?.content).toBe('newCode()');
  });

  it('openScriptPanel / closeScriptPanel 切换独立控制面板目标', () => {
    expect(activeScriptPanel.value).toBeNull();
    openScriptPanel({
      id: 'g-1',
      name: '测试面板',
      content: 'console.log(1)',
      scope: 'global',
    });
    expect(activeScriptPanel.value?.name).toBe('测试面板');
    closeScriptPanel();
    expect(activeScriptPanel.value).toBeNull();
  });
});
