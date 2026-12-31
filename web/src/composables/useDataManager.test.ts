import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../store';
import { useDataManager, useGenerationParams } from './useDataManager';

// useDataManager / useGenerationParams 装配测试(批次 6.1b undo_enabled):
// 装载(getSettings → store.undoEnabled)与保存(保存 patch 含 undo_enabled)两条链路。
// mock 范式参照 stores/task.test.ts(../api 整体 mock + hoisted 句柄)。

// node 环境无 localStorage(子 store 初始化即访问),补内存桩
const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

/** mock 控制句柄 */
const h = vi.hoisted(() => ({
  /** getSettings 返回的设置体(装载链路) */
  settingsBody: {} as Record<string, unknown>,
  /** saveSettings 收到的 patch 序列(保存链路断言用) */
  savedPatches: [] as Array<Record<string, unknown>>,
  /** true 时 saveSettings 抛错(保存失败回滚场景) */
  confirmed: true,
  saveFail: false,
}));

vi.mock('../api', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../api')>();
  return {
    ...orig,
    getSettings: vi.fn(async () => h.settingsBody),
    saveSettings: vi.fn(async (patch: Record<string, unknown>) => {
      h.savedPatches.push(patch);
      if (h.saveFail) throw new Error('服务端错误,请查看日志');
      return { ok: h.confirmed, settings: h.settingsBody };
    }),
  };
});

beforeEach(() => {
  memStorage.clear();
  setActivePinia(createPinia());
  h.settingsBody = {};
  h.savedPatches = [];
  h.saveFail = false;
  h.confirmed = true;
});

/** 取最后一次保存的 patch(不存在即断言失败并回退空对象——避免非空断言,ratchet 只降不升) */
function lastSavedPatch(): Record<string, unknown> {
  const patch = h.savedPatches.at(-1);
  expect(patch).toBeDefined();
  return patch ?? {};
}

describe('生成参数与酒馆工具', () => {
  it('生成参数只编辑本地草稿，服务端确认前不启用世界书写入，失败保留重试', async () => {
    const store = useAppStore();
    const { draft, saveParamsNow } = useGenerationParams();
    draft.worldbookSyncGlobalEnabled = true;
    expect(store.worldbookSyncGlobalEnabled).toBe(false);
    h.confirmed = false;
    await saveParamsNow();
    expect(lastSavedPatch().worldbook_sync_global_enabled).toBe(true);
    expect(store.worldbookSyncGlobalEnabled).toBe(false);
    expect(draft.worldbookSyncGlobalEnabled).toBe(true);
    h.confirmed = true;
    h.settingsBody = { worldbook_sync_global_enabled: true };
    await saveParamsNow();
    expect(store.worldbookSyncGlobalEnabled).toBe(true);
  });

  it('别处加载的新配置会刷新未改动的参数，保留尚未提交的输入', async () => {
    const store = useAppStore();
    const { draft } = useGenerationParams();
    draft.temperature = 0.27;
    h.settingsBody = { default_temperature: 0.36, default_top_p: 0.75 };
    await store.loadSettings();
    expect(draft.temperature).toBe(0.27);
    expect(store.temperature).toBe(0.36);
    expect(draft.topP).toBe(0.75);
  });

  it('角色扮演模式:patch 含聊天专属项(最大上下文窗口/压缩/记忆)与全局项', async () => {
    const { saveParamsNow } = useGenerationParams();
    await saveParamsNow();
    const patch = lastSavedPatch();
    expect(patch.max_context_tokens, '角色扮演保留最大上下文窗口').toBeDefined();
    expect(patch.compaction_mode, '角色扮演保留压缩模式').toBeDefined();
    expect(patch.memory_inject_limit, '角色扮演保留记忆注入条数').toBeDefined();
    // 剧情推演词条同步两档(RPFLOW-2):deep/agent 流程专属,同随记忆组保留
    expect(patch.worldbook_sync_character_enabled, '角色扮演保留角色词条同步开关').toBeDefined();
    expect(patch.worldbook_sync_global_enabled, '角色扮演保留全局词条同步开关').toBeDefined();
    expect(patch.subagent_max_depth).toBeUndefined();
    expect(patch.undo_enabled).toBeDefined();
    // P1-2:角色扮演侧不再写入任务专属流程/墙钟预算字段
    expect(patch.max_tool_rounds).toBeDefined();
    expect(patch.tool_history_keep_rounds).toBeDefined();
    expect(patch.max_flow_call_depth).toBeUndefined();
    expect(patch.task_step_budget_secs).toBeUndefined();
    expect(patch.task_team_budget_secs).toBeUndefined();
  });
});

describe('undo_enabled 装配(批次 6.1b)', () => {
  it('装载:loadSettings 回填 undo_enabled;保存参数 patch 携带 undo_enabled', async () => {
    const store = useAppStore();
    // 缺省字段回退默认 true(后端默认开)
    await store.loadSettings();
    expect(store.undoEnabled).toBe(true);

    // 服务端返回 false 时回填 false
    h.settingsBody = { undo_enabled: false };
    await store.loadSettings();
    expect(store.undoEnabled).toBe(false);

    // 生成参数保存:patch 携带当前 undo_enabled
    const { saveParamsNow } = useGenerationParams();
    await saveParamsNow();
    const last = h.savedPatches.at(-1);
    expect(last).toBeDefined();
    expect(last?.undo_enabled, '保存 patch 应携带当前 undo_enabled').toBe(false);
  });

  it('数据管理开关:saveUndoEnabled 立即保存;失败回滚本地开关', async () => {
    const store = useAppStore();
    const { undoEnabled, undoMsg, saveUndoEnabled } = useDataManager();

    // 关闭开关 → 保存 patch 只含 undo_enabled: false
    // (mock 响应体同步携带 undo_enabled: false:saveSettings 会用响应回填 store)
    h.settingsBody = { undo_enabled: false };
    undoEnabled.value = false;
    await saveUndoEnabled();
    expect(h.savedPatches.at(-1)).toEqual({ undo_enabled: false });
    expect(undoMsg.value).toContain('已关闭');
    expect(store.undoEnabled, '保存成功不回滚').toBe(false);

    // 保存失败 → 本地开关回滚,提示失败
    h.saveFail = true;
    undoEnabled.value = true;
    await saveUndoEnabled();
    expect(undoEnabled.value, '保存失败应回滚本地开关').toBe(false);
    expect(undoMsg.value).toContain('保存失败');
  });
  it('未获成功回执也回滚，不能显示保存成功', async () => {
    const { undoEnabled, undoMsg, saveUndoEnabled } = useDataManager();
    h.confirmed = false;
    h.settingsBody = { undo_enabled: false };
    undoEnabled.value = false;
    await saveUndoEnabled();
    expect(undoEnabled.value).toBe(true);
    expect(undoMsg.value).toContain('保存失败');
  });
});
