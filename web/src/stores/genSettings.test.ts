import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import {
  useGenSettingsStore,
} from './genSettings';
import { useUiPrefsStore } from './uiPrefs';
import { useModelConnStore } from './modelConn';
import * as api from '../api';
import type { RuntimeSettings } from '../api';

const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

vi.mock('../api', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../api')>();
  return {
    ...orig,
    getSettings: vi.fn(),
    getPromptInject: vi.fn(),
    activateDefaultPreset: vi.fn(),
    saveSettings: vi.fn(),
  };
});

const getSettingsMock = vi.mocked(api.getSettings);
const saveSettingsMock = vi.mocked(api.saveSettings);

/** 构造最小可用的 RuntimeSettings 响应(仅关心本测试断言字段,其余取默认) */
function makeSettings(overrides: Partial<RuntimeSettings> = {}): RuntimeSettings {
  return {
    openai_base_url: '',
    api_key_masked: '',
    has_api_key: false,
    model: 'test-model',
    default_temperature: 0.8,
    default_top_p: 0.9,
    default_max_tokens: 1024,
    max_context_tokens: 65536,
    agent_system_prompt: '',
    mvu_vars_position: 'system',
    reflect_prompt: '',
    preset_tail_prompt: '',
    preset_tail_role: 'user',
    reflect_advice_prompt: '',
    reflect_advice_role: 'user',
    // HB-1 成本护栏:单次生成 token 预算(0 = 关闭)与超限动作
    session_token_budget: 0,
    session_budget_action: 'warn',
    // HB-2 语义熔断:窗口/下限/去重上限
    loop_guard_semantic_window: 16,
    loop_guard_semantic_min_calls: 12,
    loop_guard_semantic_max_distinct: 2,
    mvu_model: null,
    mvu_temperature: null,
    max_tool_rounds: 32,
    tool_history_keep_rounds: 16,
    tool_history_budget_tokens: 131072,
    render_html: false,
    compaction_mode: 'off',
    compaction_threshold: 0.8,
    compaction_keep_recent: 4,
    compaction_snip_bytes: 8192,
    llm_request_log: false,
    memory_distill_enabled: false,
    memory_inject_limit: 8,
    memory_inject_char_budget: 2000,
    memory_max_entries: 200,
    // 剧情推演词条同步两档(RPFLOW-2):角色档默认开、全局档默认关
    worldbook_sync_character_enabled: false,
    worldbook_sync_global_enabled: false,
    embedding_enabled: false,
    embedding_base_url: '',
    embedding_api_key_masked: '',
    has_embedding_api_key: false,
    embedding_model: '',
    embedding_dim: 0,
    undo_enabled: true,
    emit_reasoning: true,
    literary_bundle_enabled: false,
    literary_style_preset: '',
    literary_recommend_preset: '',
    // 多套连接(批次 4):默认空列表,具体连接由用例覆盖
    connections: [],
    active_connection_id: null,
    ...overrides,
  };
}

/**
 * 抹掉若干字段(模拟旧服务端/异常响应缺字段)。
 * 用 delete 而不是 `undefined as unknown as T`:后者属类型逃逸,会推高
 * `tools/check-frontend-lint.mjs` 的 ratchet 计数(该门禁只降不升)。
 */
function withoutFields(base: RuntimeSettings, keys: Array<keyof RuntimeSettings>): RuntimeSettings {
  const out: Partial<RuntimeSettings> = { ...base };
  for (const k of keys) delete out[k];
  return out as RuntimeSettings;
}

describe('提示词配置的读取顺序', () => {
  it.each(['load', 'builtin', 'activate'] as const)('先发的加载不会覆盖随后 %s 成功的配置', async action => {
    setActivePinia(createPinia());
    const store = useGenSettingsStore();
    const base: api.PromptInjectConfig = {
      mode: 'st_preset', active_preset_id: 'base', floors: [],
      simple: {
        word_count_enabled: false, word_count: 200, paraphrase_enabled: false,
        dialogue_enabled: false, perspective_enabled: false, perspective: '第三人称',
      },
    };
    const active = { ...base, active_preset_id: 'next' };
    let finish = (_: api.PromptInjectConfig) => {};
    vi.mocked(api.getPromptInject).mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    const oldRead = store.loadPromptInject();
    if (action === 'load') {
      vi.mocked(api.getPromptInject).mockResolvedValueOnce(active);
      await store.loadPromptInject();
    } else if (action === 'builtin') {
      vi.mocked(api.activateDefaultPreset).mockResolvedValueOnce({
        ok: true, config: { ...active, active_preset_id: null, st_preset: null }, active_id: null, presets: [],
      });
      await store.activateDefaultPreset();
    } else {
      store.applyPromptInjectConfig(active);
    }
    finish(base);
    await oldRead;
    expect(store.promptInject?.active_preset_id).toBe(action === 'builtin' ? null : 'next');
  });
});

describe('酒馆设置保存、读取与回执', () => {
  beforeEach(() => {
    memStorage.clear();
    setActivePinia(createPinia());
    getSettingsMock.mockReset().mockResolvedValue(makeSettings());
    saveSettingsMock.mockReset();
  });

  it('局部保存回执未包含 HTML 时保留当前默认值，完整回执的关闭选择仍生效', async () => {
    const prefs = useUiPrefsStore();
    const store = useGenSettingsStore();
    getSettingsMock.mockResolvedValueOnce(makeSettings({ render_html: true }));
    await store.loadSettings();
    expect(prefs.renderHtml).toBe(true);
    saveSettingsMock.mockResolvedValueOnce({ ok: true, settings: withoutFields(makeSettings(), ['render_html']) });
    await store.saveSettings({ undo_enabled: true });
    expect(prefs.renderHtml).toBe(true);
    await store.loadSettings();
    expect(prefs.renderHtml).toBe(false);
  });

  it('提示词尾部与建议的字段缺失或与提交不一致，禁止确认、套用和覆盖现有设置', async () => {
    const store = useGenSettingsStore();
    store.presetTailPrompt = '旧尾部';
    const patch = {
      preset_tail_prompt: '新尾部', preset_tail_role: 'assistant',
      reflect_advice_prompt: '补充', reflect_advice_role: 'assistant',
    };
    for (const key of Object.keys(patch) as (keyof typeof patch)[]) {
      saveSettingsMock.mockResolvedValueOnce({ ok: true, settings: withoutFields(makeSettings(patch), [key]) });
      await expect(store.saveSettings(patch)).rejects.toThrow('未确认');
      expect(store.presetTailPrompt).toBe('旧尾部');
    }
    saveSettingsMock.mockResolvedValueOnce({ ok: true, settings: makeSettings({ ...patch, reflect_advice_role: 'user' }) });
    await expect(store.saveSettings(patch)).rejects.toThrow('未确认');
    expect(store.presetTailPrompt).toBe('旧尾部');
    saveSettingsMock.mockResolvedValueOnce({ ok: true, settings: makeSettings(patch) });
    await store.saveSettings(patch);
    expect(store.presetTailPrompt).toBe('新尾部');
    expect(store.reflectAdviceRole).toBe('assistant');
  });

  it('读取与保存只向服务端提交酒馆参数，响应同步模型', async () => {
    const store = useGenSettingsStore();
    await store.loadSettings();
    expect(getSettingsMock).toHaveBeenCalledWith();
    saveSettingsMock.mockResolvedValueOnce({
      ok: true, settings: makeSettings({ agent_system_prompt: '人物', model: 'next-model' }),
    });
    await store.saveSettings({ agent_system_prompt: '人物' });
    expect(saveSettingsMock).toHaveBeenCalledWith({ agent_system_prompt: '人物' });
    expect(store.agentSystemPrompt).toBe('人物');
    expect(useModelConnStore().model).toBe('next-model');
  });

  it('旧读取晚于新读取或保存返回，不能覆盖新内容与当前模型', async () => {
    const store = useGenSettingsStore();
    let release!: (value: RuntimeSettings) => void;
    getSettingsMock.mockReturnValueOnce(new Promise(resolve => { release = resolve; }));
    const first = store.loadSettings();
    await store.loadSettings();
    saveSettingsMock.mockResolvedValueOnce({
      ok: true, settings: makeSettings({ agent_system_prompt: '新内容', model: 'latest' }),
    });
    await store.saveSettings({ agent_system_prompt: '新内容' });
    release(makeSettings({ agent_system_prompt: '旧内容', model: 'old' }));
    await first;
    expect(store.agentSystemPrompt).toBe('新内容');
    expect(useModelConnStore().model).toBe('latest');
  });

  it('直接保存与队列保存串行，异常回执中止当前操作且不阻塞下一次', async () => {
    const store = useGenSettingsStore();
    let release!: (value: Awaited<ReturnType<typeof api.saveSettings>>) => void;
    saveSettingsMock.mockReturnValueOnce(new Promise(resolve => { release = resolve; }));
    saveSettingsMock.mockResolvedValueOnce({
      ok: true, settings: makeSettings({ literary_bundle_enabled: true }),
    });
    const first = store.queueSettingsSave({ undo_enabled: false });
    const next = store.saveSettings({ literary_bundle_enabled: true });
    await Promise.resolve();
    expect(saveSettingsMock).toHaveBeenCalledTimes(1);
    release({ ok: false, settings: makeSettings({ undo_enabled: false }) });
    await expect(first).rejects.toThrow('未确认');
    await next;
    expect(store.undoEnabled).toBe(true);
    expect(store.literaryBundleEnabled).toBe(true);
    expect(saveSettingsMock.mock.calls).toEqual([
      [{ undo_enabled: false }], [{ literary_bundle_enabled: true }],
    ]);
    getSettingsMock.mockResolvedValueOnce(withoutFields(makeSettings(), ['literary_bundle_enabled']));
    await store.loadSettings();
    expect(store.literaryBundleEnabled).toBe(false);
  });

  it('loadSettings 失败不再静默:置 settingsError,且不清空已有值', async () => {
    const store = useGenSettingsStore();
    store.agentSystemPrompt = '保留值';
    getSettingsMock.mockRejectedValueOnce(new Error('网络断开'));

    await store.loadSettings();

    expect(store.settingsError).toContain('网络断开');
    expect(store.agentSystemPrompt).toBe('保留值');
  });

  it('loadSettings 成功会清掉上一次的错误', async () => {
    const store = useGenSettingsStore();
    store.settingsError = '上一条错误';

    await store.loadSettings();

    expect(store.settingsError).toBe('');
  });

});

describe('genSettings 记忆槽预算与容量上限(B2/B3)', () => {  beforeEach(() => {
    memStorage.clear();
    setActivePinia(createPinia());
  });

  it('loadSettings 回填服务端值;缺字段兜底 2000 / 200', async () => {
    const store = useGenSettingsStore();
    getSettingsMock.mockReset().mockResolvedValue(
      makeSettings({ memory_inject_char_budget: 4000, memory_max_entries: 500 }),
    );
    await store.loadSettings();
    expect(store.memoryInjectCharBudget).toBe(4000);
    expect(store.memoryMaxEntries).toBe(500);

    // 旧服务端/异常响应缺字段:回退默认值
    getSettingsMock.mockReset().mockResolvedValue(
      withoutFields(makeSettings(), ['memory_inject_char_budget', 'memory_max_entries']),
    );
    await store.loadSettings();
    expect(store.memoryInjectCharBudget).toBe(2000);
    expect(store.memoryMaxEntries).toBe(200);
  });

  it('saveSettings 响应回填两个字段(与 loadSettings 同口径)', async () => {
    const store = useGenSettingsStore();
    saveSettingsMock.mockReset().mockResolvedValue({
      ok: true,
      settings: makeSettings({ memory_inject_char_budget: 0, memory_max_entries: 0 }),
    });
    await store.saveSettings({ memory_inject_char_budget: 0, memory_max_entries: 0 });
    expect(store.memoryInjectCharBudget).toBe(0);
    expect(store.memoryMaxEntries).toBe(0);
  });
});

describe('genSettings 剧情推演词条同步两档(RPFLOW-2)', () => {
  beforeEach(() => {
    memStorage.clear();
    setActivePinia(createPinia());
  });

  it('store 默认值与后端缺省一致(角色档关 / 全局档关)', () => {
    const store = useGenSettingsStore();
    expect(store.worldbookSyncCharacterEnabled).toBe(false);
    expect(store.worldbookSyncGlobalEnabled).toBe(false);
  });

  it('loadSettings 回填服务端值;缺字段兜底 false / false', async () => {
    const store = useGenSettingsStore();
    getSettingsMock.mockReset().mockResolvedValue(
      makeSettings({ worldbook_sync_character_enabled: true, worldbook_sync_global_enabled: true }),
    );
    await store.loadSettings();
    expect(store.worldbookSyncCharacterEnabled).toBe(true);
    expect(store.worldbookSyncGlobalEnabled).toBe(true);

    // 旧服务端/异常响应缺字段:回退默认(两档均关,与后端缺省一致)
    getSettingsMock.mockReset().mockResolvedValue(
      withoutFields(makeSettings(), ['worldbook_sync_character_enabled', 'worldbook_sync_global_enabled']),
    );
    await store.loadSettings();
    expect(store.worldbookSyncCharacterEnabled).toBe(false);
    expect(store.worldbookSyncGlobalEnabled).toBe(false);
  });

  it('saveSettings 响应回填两个字段(与 loadSettings 同口径)', async () => {
    const store = useGenSettingsStore();
    saveSettingsMock.mockReset().mockResolvedValue({
      ok: true,
      settings: makeSettings({ worldbook_sync_character_enabled: false, worldbook_sync_global_enabled: true }),
    });
    await store.saveSettings({ worldbook_sync_character_enabled: false, worldbook_sync_global_enabled: true });
    expect(saveSettingsMock).toHaveBeenCalledWith(
      { worldbook_sync_character_enabled: false, worldbook_sync_global_enabled: true },
    );
    expect(store.worldbookSyncCharacterEnabled).toBe(false);
    expect(store.worldbookSyncGlobalEnabled).toBe(true);
  });
});

describe('genSettings 文学包选择型字段(LIT-6/LIT-7)', () => {
  beforeEach(() => {
    memStorage.clear();
    setActivePinia(createPinia());
  });

  it('loadSettings 回填两个选择型字段;缺字段兜底空串(不注入 / 不改变)', async () => {
    const store = useGenSettingsStore();
    getSettingsMock.mockReset().mockResolvedValue(
      makeSettings({ literary_style_preset: 'hardboiled', literary_recommend_preset: 'long' }),
    );
    await store.loadSettings();
    expect(store.literaryStylePreset).toBe('hardboiled');
    expect(store.literaryRecommendPreset).toBe('long');

    // 旧服务端/异常响应缺字段:不得污染 store,回退空串(= 不注入 / 不改变)
    getSettingsMock.mockReset().mockResolvedValue(
      withoutFields(makeSettings(), ['literary_style_preset', 'literary_recommend_preset']),
    );
    await store.loadSettings();
    expect(store.literaryStylePreset).toBe('');
    expect(store.literaryRecommendPreset).toBe('');
  });

  it('saveSettings 响应回填两个选择型字段(与 loadSettings 同口径)', async () => {
    const store = useGenSettingsStore();
    saveSettingsMock.mockReset().mockResolvedValue({
      ok: true,
      settings: makeSettings({
        literary_style_preset: 'classical',
        literary_recommend_preset: 'medium',
      }),
    });
    await store.saveSettings({ literary_style_preset: 'classical' });
    expect(store.literaryStylePreset).toBe('classical');
    // 推荐档写入会顺带改压缩三项,故保存响应必须整份回填(否则 UI 与已落库值分叉)
    expect(store.literaryRecommendPreset).toBe('medium');
  });
});
