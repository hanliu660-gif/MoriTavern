import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../store';
import { useGenerationParams } from './useDataManager';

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
  settingsBody: {} as Record<string, unknown>,
  confirmed: true,
  savedPatches: [] as Array<Record<string, unknown>>,
}));

vi.mock('../api', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../api')>();
  return {
    ...orig,
    getSettings: vi.fn(async () => h.settingsBody),
    saveSettings: vi.fn(async (patch: Record<string, unknown>) => {
      h.savedPatches.push(patch);
      return { ok: h.confirmed, settings: { ...patch, ...h.settingsBody } };
    }),
  };
});

beforeEach(() => {
  memStorage.clear();
  setActivePinia(createPinia());
  h.confirmed = true;
  h.settingsBody = {};
  h.savedPatches = [];
});

/** 取最后一次保存的 patch(不存在即断言失败并回退空对象——避免非空断言,ratchet 只降不升) */
function lastSavedPatch(): Record<string, unknown> {
  const patch = h.savedPatches.at(-1);
  expect(patch).toBeDefined();
  return patch ?? {};
}

describe('生成参数中的剧情变量', () => {
  it('只提交用户修改过的变量配置，绝不提交提示词、预设和文风', async () => {
    const { draft, saveParamsNow } = useGenerationParams();
    await saveParamsNow();
    expect(lastSavedPatch()).not.toHaveProperty('mvu_model');
    draft.mvuModel = 'test-variable';
    draft.mvuVarsPosition = 'system';
    Reflect.set(draft, 'mvuTemperatureInput', 0.45);
    await saveParamsNow();
    expect(lastSavedPatch()).toMatchObject({ mvu_vars_position: 'system', mvu_model: 'test-variable', mvu_temperature: 0.45 });
    for (const patch of h.savedPatches) {
      expect(Object.keys(patch).filter(k => /prompt|preset|literary|inject|reflect/.test(k))).toEqual(['memory_inject_limit', 'memory_inject_char_budget']);
    }
  });

  it('新建草稿不改生效值，失败和越界保留输入，保存成功后可清空恢复默认温度', async () => {
    const store = useAppStore();
    const { draft, saveParamsNow, paramsMsg } = useGenerationParams();
    draft.mvuModel = 'role-test';
    draft.mvuTemperatureInput = '2.5';
    await saveParamsNow();
    expect(paramsMsg.value).toContain('保存失败');
    expect(h.savedPatches).toHaveLength(0);
    draft.mvuTemperatureInput = '0.6';
    h.confirmed = false;
    await saveParamsNow();
    expect(store.mvuModel).toBe('');
    expect(draft.mvuModel).toBe('role-test');
    expect(paramsMsg.value).toContain('保存失败');
    h.confirmed = true;
    await saveParamsNow();
    expect(store.mvuModel).toBe('role-test');
    expect(store.mvuTemperatureInput).toBe('0.6');
    draft.mvuTemperatureInput = '';
    await saveParamsNow();
    expect(lastSavedPatch().mvu_temperature).toBe(-1);
  });
});
