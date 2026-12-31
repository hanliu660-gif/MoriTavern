import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import * as api from '../api';
import type { ConnectionProfile, RuntimeSettings, RuntimeSettingsPatch } from '../api/types';
import { useConnectionProfiles } from './useConnectionProfiles';
import { useModelConnStore } from '../stores/modelConn';

// 多套连接配置 composable 测试(批次 4)。
// 这里直接调用 composable(不经 SSR):保存/删除等交互在 SSR 下点不到,而契约的核心
// ——「patch 组装规则」与「删除二次确认」—— 正是必须锁住的部分。

// node 环境无 localStorage,而 store 初始化即访问(appMode / 渲染记忆),补内存桩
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
    saveSettings: vi.fn(),
    testConnect: vi.fn(),
    refreshModels: vi.fn(),
    listModels: vi.fn().mockResolvedValue([]),
  };
});

const getSettingsMock = vi.mocked(api.getSettings);
const saveSettingsMock = vi.mocked(api.saveSettings);
const testConnectMock = vi.mocked(api.testConnect);
const refreshModelsMock = vi.mocked(api.refreshModels);
const listModelsMock = vi.mocked(api.listModels);

function connection(overrides: Partial<ConnectionProfile> = {}): ConnectionProfile {
  return {
    id: 'c1',
    name: '主连接',
    connector_type: 'openai-compatible',
    base_url: 'https://api.example/v1',
    model: 'gpt-x',
    api_style: 'chat-completions',
    enabled: true,
    supports_vision: false,
    supports_structured_output: false,
    supports_prefix_completion: false,
    supports_mid_conversation_system: false,
    image_auto_split: false,
    api_key_masked: '****zzzz',
    has_api_key: true,
    ...overrides,
  };
}

/** 最小可用的设置体(只列本测试用到的字段,其余按空值) */
function makeSettings(connections: ConnectionProfile[], active: string | null): RuntimeSettings {
  return {
    openai_base_url: connections[0]?.base_url ?? '',
    api_key_masked: '****zzzz',
    has_api_key: true,
    model: 'gpt-x',
    connections,
    active_connection_id: active,
  } as RuntimeSettings;
}

/** 「服务端」状态:保存即回显,并按后端语义给新条目补 id、回退失效的默认连接 */
function makeServer(initial: RuntimeSettings): RuntimeSettings {
  return initial;
}

function installServer(initial: RuntimeSettings): { current: () => RuntimeSettings } {
  let server = makeServer(initial);
  getSettingsMock.mockImplementation(() => Promise.resolve(server));
  saveSettingsMock.mockImplementation((patch: RuntimeSettingsPatch) => {
    // patch 不带 connections = 不动连接数组(与后端 `if let Some(list)` 同语义)
    const conns: ConnectionProfile[] = patch.connections
      ? patch.connections.map((row, i) =>
          connection({
            id: row.id || `new-${i}`,
            name: row.name ?? '',
            base_url: row.base_url ?? '',
            model: row.model ?? '',
            enabled: row.enabled ?? true,
            has_api_key: Boolean(row.api_key),
            api_key_masked: row.api_key ? `****${row.api_key.slice(-4)}` : '',
          }),
        )
      : server.connections;
    const active = patch.active_connection_id ?? server.active_connection_id;
    const activeOk = conns.some((c) => c.id === active && c.enabled);
    server = makeSettings(conns, activeOk ? active : (conns.find((c) => c.enabled)?.id ?? null));
    return Promise.resolve({ ok: true, settings: server });
  });
  return { current: () => server };
}

beforeEach(() => {
  memStorage.clear();
  setActivePinia(createPinia());
  getSettingsMock.mockReset();
  saveSettingsMock.mockReset();
  testConnectMock.mockReset();
  refreshModelsMock.mockReset();
});

describe('useConnectionProfiles 载入与选择', () => {
  it('载入后回填草稿并把默认连接映射为行下标;密钥输入框必须为空', async () => {
    installServer(makeSettings([connection(), connection({ id: 'c2', name: '备用' })], 'c2'));
    const state = useConnectionProfiles();
    await state.load();
    expect(state.drafts.value.map((d) => d.name)).toEqual(['主连接', '备用']);
    expect(state.activeIndex.value).toBe(1);
    // 密钥是只写字段:载入后输入框为空,否则会把掩码当明文发回后端
    expect(state.drafts.value[0].api_key).toBe('');
    expect(state.drafts.value[0].api_key_masked).toBe('****zzzz');
  });

  it('设为默认 → patch 带 active_connection_id;未输入密钥的连接不下发 api_key', async () => {
    installServer(makeSettings([connection(), connection({ id: 'c2', name: '备用' })], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    state.setActive(1);
    const patch = state.buildPatch();
    expect(patch.active_connection_id).toBe('c2');
    expect(patch.connections?.map((c) => c.id)).toEqual(['c1', 'c2']);
    expect(patch.connections?.[0].api_key).toBeUndefined();
  });

  it('输入了密钥的连接才下发 api_key(去除首尾空白)', async () => {
    installServer(makeSettings([connection(), connection({ id: 'c2', name: '备用' })], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    state.drafts.value[1].api_key = ' sk-new-9999 ';
    const patch = state.buildPatch();
    expect(patch.connections?.[0].api_key).toBeUndefined();
    expect(patch.connections?.[1].api_key).toBe('sk-new-9999');
  });
});

describe('useConnectionProfiles 删除二次确认', () => {
  it('确认框被拒绝时连接原样保留', async () => {
    installServer(makeSettings([connection(), connection({ id: 'c2', name: '备用' })], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    const confirmMock = vi.fn(() => false);
    vi.stubGlobal('confirm', confirmMock);
    await state.requestRemove(0);
    expect(confirmMock).toHaveBeenCalledTimes(1);
    expect(state.drafts.value.map((d) => d.name)).toEqual(['主连接', '备用']);
  });

  it('确认后删除该行,且默认连接的行下标重新对齐', async () => {
    installServer(makeSettings([connection(), connection({ id: 'c2', name: '备用' })], 'c2'));
    const state = useConnectionProfiles();
    await state.load();
    vi.stubGlobal('confirm', vi.fn(() => true));
    expect(state.activeIndex.value).toBe(1);
    await state.requestRemove(0);
    expect(state.drafts.value.map((d) => d.name)).toEqual(['备用']);
    expect(state.activeIndex.value).toBe(0);
  });
});

describe('useConnectionProfiles 保存', () => {
  it.each(['拒绝', '回执未切换'])('新连接已保存但默认切换%s时说明部分成功，原编号可直接重试', async failure => {
    const server = installServer(makeSettings([connection()], 'c1'));
    const write = saveSettingsMock.getMockImplementation();
    if (!write) throw new Error('缺少模拟服务');
    saveSettingsMock.mockImplementationOnce(write).mockImplementationOnce(async () => {
      if (failure === '拒绝') throw new Error('服务拒绝');
      return { ok: true, settings: server.current() };
    });
    const onSaved = vi.fn();
    const state = useConnectionProfiles({ onSaved });
    await state.load();
    state.addDraft();
    state.drafts.value[1].name = '新连接';
    state.setActive(1);
    await state.save();
    expect(state.feedback.value?.kind).toBe('err');
    expect(state.feedback.value?.text).toContain('新连接已保存，设置默认连接失败');
    expect(state.savedConnection.value?.id).toBe('c1');
    expect(state.drafts.value[1].id).toBe('new-1');
    expect(state.dirty.value).toBe(true);
    expect(onSaved).not.toHaveBeenCalled();
    await state.save();
    expect(state.dirty.value).toBe(false);
    expect(state.savedConnection.value?.id).toBe('new-1');
    expect(server.current().connections).toHaveLength(2);
    expect(onSaved).toHaveBeenCalledOnce();
  });

  it('现有连接改默认时回执仍指向旧连接，保留选中项供重试', async () => {
    const original = makeSettings([connection(), connection({ id: 'c2' })], 'c1');
    installServer(original);
    saveSettingsMock.mockResolvedValueOnce({ ok: true, settings: original });
    const state = useConnectionProfiles();
    await state.load();
    state.setActive(1);
    await state.save();
    expect(state.feedback.value?.kind).toBe('err');
    expect(state.activeIndex.value).toBe(1);
    expect(state.savedConnection.value?.id).toBe('c1');
    expect(state.dirty.value).toBe(true);
  });

  it('新增行被设为默认:保存拿到 id 后补一次「设为默认」,并回填服务端结果', async () => {
    installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    state.addDraft();
    state.drafts.value[1].name = '新连接';
    state.drafts.value[1].api_key = 'sk-new-0001';
    state.setActive(1);
    await state.save();
    // 后端不接收客户端自带的 id(未命中一律视作新建),故必须补第二次 PUT
    expect(saveSettingsMock).toHaveBeenCalledTimes(2);
    expect(saveSettingsMock.mock.calls[1][0]).toEqual({ active_connection_id: 'new-1' });
    expect(state.drafts.value).toHaveLength(2);
    expect(state.drafts.value[1].id).toBe('new-1');
    expect(state.activeIndex.value).toBe(1);
    expect(state.feedback.value?.kind).toBe('ok');
  });

  it('保存失败时给出中文错误提示,不误报成功', async () => {
    installServer(makeSettings([connection()], 'c1'));
    saveSettingsMock.mockRejectedValue(new Error('服务端拒绝'));
    const state = useConnectionProfiles();
    await state.load();
    await state.save();
    expect(state.feedback.value?.kind).toBe('err');
    expect(state.feedback.value?.text).toContain('服务端拒绝');
  });

  it('失败回执即使携带旧模型配置也不能更新界面或请求模型列表', async () => {
    const settings = makeSettings([connection()], 'c1');
    installServer(settings);
    const onSaved = vi.fn();
    const state = useConnectionProfiles({ onSaved });
    await state.load();
    listModelsMock.mockClear();
    state.drafts.value[0].model = 'new-model';
    saveSettingsMock.mockResolvedValueOnce({ ok: false, settings });
    await state.save();
    expect(onSaved).not.toHaveBeenCalled();
    expect(listModelsMock).not.toHaveBeenCalled();
    expect(state.feedback.value?.kind).toBe('err');
    expect(state.drafts.value[0].model).toBe('new-model');
    expect(state.dirty.value).toBe(true);
  });
});

// ---------- 逐连接探测与清空密钥(2026-10-03 API 设置补全) ----------

describe('useConnectionProfiles 逐连接探测与 clear_api_key(2026-10-03)', () => {
  it('probePayload:草稿字段全量下发,输入了新 Key 才带 api_key,已保存行带 connection_id', async () => {
    installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    state.drafts.value[0].api_key = ' sk-new ';
    expect(state.probePayload(0)).toEqual({
      connection_id: 'c1',
      connection: {
        connector_type: 'openai-compatible',
        base_url: 'https://api.example/v1',
        api_style: 'chat-completions',
        model: 'gpt-x',
        api_key: 'sk-new',
      },
    });
    // 未保存新行:无 connection_id,api_key 留空不下发(留空 = 用已存密钥测,新行无已存值)
    state.addDraft();
    expect(state.probePayload(1)).toEqual({
      connection: {
        connector_type: 'openai-compatible',
        base_url: '',
        api_style: 'chat-completions',
        model: '',
      },
    });
  });

  it('testConnection:成功/失败都写入该行反馈与逐行 busy 态,不碰全局 feedback', async () => {
    installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    testConnectMock.mockResolvedValue({ ok: true, message: '连接成功', models: ['m1'] });
    await state.testConnection(0);
    expect(state.testFeedback.value[state.rowKey(0)]?.kind).toBe('ok');
    expect(state.testing.value[state.rowKey(0)]).toBe(false);
    expect(state.feedback.value).toBeNull();

    testConnectMock.mockResolvedValue({ ok: false, message: '上游 401', models: [] });
    await state.testConnection(0);
    expect(state.testFeedback.value[state.rowKey(0)]?.kind).toBe('err');
    expect(state.testFeedback.value[state.rowKey(0)]?.text).toContain('上游 401');

    testConnectMock.mockRejectedValue(new Error('网络不可达'));
    await state.testConnection(0);
    expect(state.testFeedback.value[state.rowKey(0)]?.text).toContain('网络不可达');
  });

  it.each([
    { ok: true, fallback_used: false, http_status: 200, kind: 'ok', cue: '未验证实际对话', models: ['m1'] },
    { ok: true, fallback_used: true, http_status: 200, kind: 'info', cue: '手动填写', models: ['m1'] },
    { ok: true, fallback_used: false, http_status: 200, kind: 'info', cue: '手动填写', models: [] },
    { ok: false, fallback_used: false, http_status: 401, kind: 'err', cue: '密钥', models: [] },
    { ok: false, fallback_used: false, http_status: 403, kind: 'err', cue: '权限', models: [] },
    { ok: false, fallback_used: false, http_status: 404, kind: 'err', cue: '接口地址', models: [] },
    { ok: false, fallback_used: false, http_status: 429, kind: 'err', cue: '额度', models: [] },
  ])('测试连接报告实际能力和下一步 $http_status，回退 $fallback_used，结果 $kind', async row => {
    installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    const reply = { ...row, message: '服务响应，不应当作真实对话完成' };
    testConnectMock.mockResolvedValue(reply);
    await state.testConnection(0);
    const result = state.testFeedback.value.c1;
    expect(result?.kind).toBe(row.kind);
    expect(result?.text).toContain(row.cue);
    expect(result?.text).not.toContain(reply.message);
    expect(state.dirty.value).toBe(false);
  });

  it('拉取后换接口不会沿用前一次连接的模型和提示', async () => {
    installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    refreshModelsMock.mockResolvedValue({ models: ['m1', 'm2'], message: null });
    await state.refreshModelsFor(0);
    expect(state.modelsByConn.value.c1).toEqual(['m1', 'm2']);
    expect(state.testFeedback.value.c1?.kind).toBe('ok');
    state.drafts.value[0].base_url = 'https://different.invalid';
    expect(state.modelsByConn.value.c1 ?? []).toEqual([]);
    expect(state.testFeedback.value.c1).toBeFalsy();
  });

  it('拉取返回服务摘要时不回显外部正文，明确有效性限制', async () => {
    installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    refreshModelsMock.mockResolvedValue({ models: ['m1'], message: '模型列表无效 / 上游示例响应' });
    await state.refreshModelsFor(0);
    expect(state.testFeedback.value.c1?.text).toContain('手动填写');
    expect(state.testFeedback.value.c1?.text).not.toContain('上游示例响应');
  });

  it('测试和模型列表尚未返回时改写地址，不显示旧结果或写入其他地址的模型', async () => {
    installServer(makeSettings([connection({ model: '' })], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    refreshModelsMock.mockResolvedValue({ models: ['older-model'], message: null });
    testConnectMock.mockResolvedValue({ ok: true, message: '旧地址连接成功', models: [] });
    const fetch = state.refreshModelsFor(0);
    const probe = state.testConnection(0);
    state.drafts.value[0].base_url = 'https://new.invalid/';
    await Promise.all([fetch, probe]);
    expect(state.drafts.value[0].model).toBe('');
    expect(state.modelsByConn.value.c1 ?? []).toEqual([]);
    expect(state.testFeedback.value.c1).toBeFalsy();
    expect(state.testing.value.c1).toBe(false);
    expect(state.loadingModels.value.c1).toBe(false);
  });

  it('refreshModelsFor:列表写入该行建议;上游 info 提示按 info 呈现;保存后立刻刷新全局模型列表', async () => {
    installServer(makeSettings([connection()], 'c1'));
    const onSaved = vi.fn();
    const state = useConnectionProfiles({ onSaved });
    await state.load();
    refreshModelsMock.mockResolvedValue({ models: ['m1', 'm2'], message: null });
    await state.refreshModelsFor(0);
    expect(state.modelsByConn.value[state.rowKey(0)]).toEqual(['m1', 'm2']);
    expect(state.testFeedback.value[state.rowKey(0)]?.kind).toBe('ok');

    // 保存后自动刷新全局 modelConn.models（聊天底栏无需重启即可见新模型）并回调 onSaved
    listModelsMock.mockResolvedValueOnce(['fresh-model-a', 'fresh-model-b']);
    await state.save();
    expect(useModelConnStore().models).toEqual(['fresh-model-a', 'fresh-model-b']);
    expect(onSaved).toHaveBeenCalledTimes(1);

    refreshModelsMock.mockResolvedValue({
      models: ['gpt-x'],
      message: 'API 未返回完整模型列表',
    });
    await state.refreshModelsFor(0);
    expect(state.testFeedback.value[state.rowKey(0)]?.kind).toBe('info');

    refreshModelsMock.mockRejectedValue(new Error('超时'));
    await state.refreshModelsFor(0);
    expect(state.testFeedback.value[state.rowKey(0)]?.kind).toBe('err');
    expect(state.testFeedback.value[state.rowKey(0)]?.text).toContain('超时');
  });

  it('buildPatch:clearApiKey 置位且留空密钥 → 下发 clear_api_key;新输入优先;新行忽略', async () => {
    installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();

    // 1) 置位 + 留空 → clear_api_key: true,api_key 不下发
    state.drafts.value[0].clearApiKey = true;
    let row = state.buildPatch().connections?.[0];
    expect(row?.clear_api_key).toBe(true);
    expect(row?.api_key).toBeUndefined();

    // 2) 同时输入了新 Key → 新输入优先(不下发 clear_api_key)
    state.drafts.value[0].api_key = 'sk-new';
    row = state.buildPatch().connections?.[0];
    expect(row?.api_key).toBe('sk-new');
    expect(row?.clear_api_key).toBeUndefined();

    // 3) 新行(无 id):置位被忽略(无密钥可清)
    state.addDraft();
    state.drafts.value[1].clearApiKey = true;
    row = state.buildPatch().connections?.[1];
    expect(row?.clear_api_key).toBeUndefined();
  });

  it('removeDraft 清掉该行的探测状态,不残留脏键', async () => {
    installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    testConnectMock.mockResolvedValue({ ok: true, message: '', models: [] });
    await state.testConnection(0);
    expect(state.testFeedback.value['c1']).not.toBeNull();
    vi.stubGlobal('confirm', vi.fn(() => true));
    await state.requestRemove(0);
    expect(state.testFeedback.value['c1']).toBeUndefined();
  });
});

describe('保存与并发编辑', () => {
  it('等待保存时再改字段，保留晚到的输入并只确认已提交部分', async () => {
    const server = installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    state.drafts.value[0].model = 'first';
    const pending = state.save();
    state.drafts.value[0].model = 'later';
    await pending;
    expect(server.current().connections[0].model).toBe('first');
    expect(state.drafts.value[0].model).toBe('later');
    expect(state.dirty.value).toBe(true);
    await state.save();
    expect(server.current().connections[0].model).toBe('later');
    expect(state.dirty.value).toBe(false);
  });
  it('两个窗口依次保存不同连接，互不回滚', async () => {
    const server = installServer(makeSettings([connection(), connection({ id: 'c2' })], 'c1'));
    const a = useConnectionProfiles();
    const b = useConnectionProfiles();
    await Promise.all([a.load(), b.load()]);
    a.drafts.value[0].model = 'first';
    b.drafts.value[1].model = 'second';
    await a.save();
    await b.save();
    expect(server.current().connections.map(c => c.model)).toEqual(['first', 'second']);
    expect(b.drafts.value[0].model).toBe('first');
  });
  it('同一个字段冲突时拒绝覆盖，保留编辑并提示', async () => {
    const server = installServer(makeSettings([connection()], 'c1'));
    const a = useConnectionProfiles();
    const b = useConnectionProfiles();
    await Promise.all([a.load(), b.load()]);
    a.drafts.value[0].model = 'first';
    b.drafts.value[0].model = 'second';
    await a.save();
    await b.save();
    expect(server.current().connections[0].model).toBe('first');
    expect(b.feedback.value?.text).toContain('冲突');
    expect(b.drafts.value[0].model).toBe('second');
    expect(b.dirty.value).toBe(true);
  });
  it('新增连接等待保存时继续编辑，能回填新编号且不重复新增', async () => {
    const server = installServer(makeSettings([connection()], 'c1'));
    const state = useConnectionProfiles();
    await state.load();
    state.addDraft();
    state.drafts.value[1].model = 'first';
    const pending = state.save();
    state.drafts.value[1].model = 'later';
    await pending;
    expect(state.drafts.value[1].model).toBe('later');
    expect(state.drafts.value[1].id).toBe('new-1');
    await state.save();
    expect(server.current().connections).toHaveLength(2);
  });
});
