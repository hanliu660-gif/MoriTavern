// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ref } from 'vue';
import type { RegexScript, WorldBookEntry } from '../api/types';
import { renderScriptedHtml } from '../render';
import { setHighPrivilegeScriptsEnabled } from '../utils/scriptPrivilege';
import {
  clearAllInjectedPrompts,
  clearOwnerInjectedPrompts,
  getActiveInjectedPromptsPayload,
  injectHostPrompts,
  listInjectedPrompts,
  pruneOnceInjectedPrompts,
  uninjectHostPrompts,
} from '../utils/tavernInjectedPrompts';
import {
  applyHostMacroLikes,
  clearAllHostMacroLikes,
  clearOwnerMacroLikes,
  formatWithTavernRegexes,
  fromTavernRegex,
  registerHostMacroLike,
  toTavernRegex,
  unregisterHostMacroLike,
} from '../utils/tavernMacroLike';
import { IFRAME_EVENTS, TAVERN_EVENTS, type TavernRegex } from '../utils/tavernRuntimeTypes';
import { useTavernRuntimeHub } from './useTavernRuntimeHub';

const mocks = vi.hoisted(() => ({
  authorizedFetch: vi.fn(),
  askConfirm: vi.fn(async () => true),
  listPresets: vi.fn(),
  getPreset: vi.fn(),
  updatePreset: vi.fn(),
  activatePreset: vi.fn(),
  saveRegexScripts: vi.fn(),
  getCharacterWorldEntries: vi.fn(),
  saveCharacterWorldEntries: vi.fn(),
}));

vi.mock('./useFeedback', () => ({ askConfirm: mocks.askConfirm }));
vi.mock('../api/client', () => ({
  BASE: '/api',
  authorizedFetch: mocks.authorizedFetch,
}));
vi.mock('../api/presets', () => ({
  listPresets: mocks.listPresets,
  getPreset: mocks.getPreset,
  updatePreset: mocks.updatePreset,
  activatePreset: mocks.activatePreset,
}));
vi.mock('../api/settings', () => ({
  saveRegexScripts: mocks.saveRegexScripts,
}));
vi.mock('../api/worldbooks', () => ({
  getCharacterWorldEntries: mocks.getCharacterWorldEntries,
  saveCharacterWorldEntries: mocks.saveCharacterWorldEntries,
}));

import {
  assertSafeCustomApi,
  buildGenerateRawPayload,
  dispatchWorldbookRpc,
  getActiveGenerationCount,
  getOrCreateChatWorldbookHost,
  loadPresetHost,
  replacePresetHost,
  replaceTavernRegexesHost,
  runTavernGenerate,
  stopAllGeneration,
  stopGenerationById,
} from './useTavernPhase5Host';

function makeSseResponse(chunks: string[]): Response {
  const enc = new TextEncoder();
  const stream = new ReadableStream<Uint8Array>({
    start(ctrl) {
      for (const c of chunks) ctrl.enqueue(enc.encode(c));
      ctrl.close();
    },
  });
  return new Response(stream, {
    status: 200,
    headers: { 'Content-Type': 'text/event-stream; charset=utf-8' },
  });
}

describe('Phase 5: tavernInjectedPrompts / tavernMacroLike / useTavernPhase5Host / runtimeHub', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    clearAllInjectedPrompts();
    clearAllHostMacroLikes();
    localStorage.clear();
    setHighPrivilegeScriptsEnabled(false);
  });

  afterEach(() => {
    stopAllGeneration();
    clearAllInjectedPrompts();
    clearAllHostMacroLikes();
    setHighPrivilegeScriptsEnabled(false);
  });

  it('injectHostPrompts 支持 { uninject }、once:true 回合后自动清理、position:none 过滤与 owner 清理', () => {
    const h1 = injectHostPrompts(
      [
        { id: 'p-sys', content: '系统设定', role: 'system', position: 'in_chat', depth: 2, order: 50, should_scan: true },
        { id: 'p-hidden', content: '不注入', position: 'none' },
      ],
      { ownerKey: 'frame-A' },
    );
    injectHostPrompts([{ id: 'p-once', content: '一次性提示', role: 'user', depth: 0 }], { once: true, ownerKey: 'frame-B' });

    expect(getActiveInjectedPromptsPayload().map((p) => p.id)).toEqual(['p-sys', 'p-once']);
    pruneOnceInjectedPrompts();
    expect(getActiveInjectedPromptsPayload().map((p) => p.id)).toEqual(['p-sys']);

    h1.uninject();
    expect(listInjectedPrompts()).toEqual([]);

    injectHostPrompts([{ id: 'p-own', content: 'own' }], { ownerKey: 'frame-C' });
    clearOwnerInjectedPrompts('frame-C');
    expect(listInjectedPrompts()).toEqual([]);

    injectHostPrompts([{ id: 'p-del', content: 'del' }]);
    uninjectHostPrompts(['p-del']);
    expect(listInjectedPrompts()).toEqual([]);
  });

  it('registerHostMacroLike / TavernRegex 转换与 renderScopedScripts 显示渲染集成', () => {
    const reg = registerHostMacroLike(/\[\[HP\]\]/g, '100', 'frame-1');
    registerHostMacroLike(/\[\[ROLE\]\]/g, (ctx) => ctx.role ?? 'none', 'frame-1');
    expect(applyHostMacroLikes('血量=[[HP]], 身份=[[ROLE]]', { role: 'assistant' })).toBe('血量=100, 身份=assistant');

    const rendered = renderScriptedHtml('状态 [[HP]]', [], 2);
    expect(rendered).toContain('状态 100');

    const rawScript: RegexScript = {
      id: 'rx-1',
      script_name: '测试',
      find_regex: '/foo/g',
      replace_string: 'bar',
      trim_strings: [],
      placement: [1, 2],
      enabled: true,
      markdown_only: true,
      prompt_only: false,
      min_depth: 0,
      max_depth: 5,
    };
    const tr = toTavernRegex(rawScript, 'character');
    expect(tr.source.ai_output).toBe(true);
    expect(tr.destination.display).toBe(true);
    expect(fromTavernRegex(tr).placement).toEqual([1, 2]);
    expect(formatWithTavernRegexes('foo [[HP]]', [tr], 'ai_output', 'display', { depth: 1 })).toBe('bar 100');

    reg.unregister();
    expect(applyHostMacroLikes('[[HP]]')).toBe('[[HP]]');
    clearOwnerMacroLikes('frame-1');
    unregisterHostMacroLike(/\[\[ROLE\]\]/g);
    expect(applyHostMacroLikes('[[ROLE]]')).toBe('[[ROLE]]');
  });

  it('assertSafeCustomApi 严格阻断任意 custom_api URL/密钥/头，放行纯采样参数', () => {
    expect(() => assertSafeCustomApi({ temperature: 0.7, max_tokens: 512 })).not.toThrow();
    for (const bad of [
      { apiurl: 'https://evil.test/v1' },
      { api_url: 'http://127.0.0.1:9999' },
      { url: 'https://x.test' },
      { key: 'sk-secret' },
      { api_key: 'sk-secret' },
      { proxy_preset: 'p' },
      { custom_include_headers: { Authorization: 'Bearer x' } },
    ]) {
      expect(() => assertSafeCustomApi(bad)).toThrow(/安全策略禁止/);
    }
  });

  it('buildGenerateRawPayload 支持 ordered_prompts、全角色 injects (depth/order)、max_chat_history 与 active injectPrompts', () => {
    injectHostPrompts([{ id: 'sess-inj', content: '动态注入', role: 'assistant', depth: 0, order: 10 }]);
    const { body, shouldStream } = buildGenerateRawPayload(
      {
        generation_id: 'g-1',
        should_stream: true,
        max_chat_history: 2,
        user_input: '你好',
        overrides: { world_info_before: '世界观' },
        ordered_prompts: [
          'world_info_before',
          { role: 'system', content: '指令' },
          'chat_history',
          'user_input',
        ],
        injects: [
          { role: 'user', content: '插队消息', depth: 1, order: 5, position: 'in_chat' },
        ],
      },
      {
        characterId: 'c1',
        mode: 'generate',
        readMessages: () => [
          { role: 'user', content: '旧1' },
          { role: 'assistant', content: '旧2' },
          { role: 'user', content: '近3' },
        ],
      },
    );
    expect(shouldStream).toBe(true);
    expect(body.max_chat_history).toBe(2);
    expect(body.should_stream).toBe(true);
    expect(body.messages).toEqual([
      { role: 'system', content: '世界观' },
      { role: 'system', content: '指令' },
      { role: 'assistant', content: '旧2' },
      { role: 'user', content: '近3' },
      { role: 'user', content: '插队消息' },
      { role: 'user', content: '你好' },
      { role: 'assistant', content: '动态注入' },
    ]);
  });

  it('runTavernGenerate 流式 SSE 派发精确 js_generation_* / js_stream_token_received_* 事件并清理 once 提示词，支持 JSON 回退', async () => {
    const events: Array<{ name: string; args: unknown[] }> = [];
    const hub = useTavernRuntimeHub();
    hub.registerFrame({
      win: {
        postMessage: (msg) => {
          const m = msg as { type?: string; name?: string; args?: unknown[] };
          if (m.type === 'cross-event' && m.name) events.push({ name: m.name, args: m.args ?? [] });
        },
      },
      channel: 'kedai-resource-frame-v1',
      nonce: 'n1',
      kind: 'resource-frame',
    });
    injectHostPrompts([{ id: 'once-1', content: '仅一次' }], { once: true });

    mocks.authorizedFetch.mockResolvedValueOnce(
      makeSseResponse([
        'data: {"delta":"你"}\n\n',
        'data: {"delta":"好！"}\n\n',
        'data: {"done":true,"text":"你好！","injected":["wb1"]}\n\n',
      ]),
    );
    const res = await runTavernGenerate(
      { generation_id: 'gen-sse', should_stream: true, user_input: '测试' },
      { runtimeHub: hub, mode: 'generateRaw' },
    );
    expect(res).toEqual({ text: '你好！', injected: ['wb1'], generationId: 'gen-sse' });
    expect(listInjectedPrompts()).toEqual([]);
    expect(events.map((e) => e.name)).toEqual([
      IFRAME_EVENTS.GENERATION_REQUESTED,
      IFRAME_EVENTS.GENERATION_STARTED,
      IFRAME_EVENTS.STREAM_TOKEN_RECEIVED_FULLY,
      IFRAME_EVENTS.STREAM_TOKEN_RECEIVED_INCREMENTALLY,
      IFRAME_EVENTS.STREAM_TOKEN_RECEIVED_FULLY,
      IFRAME_EVENTS.STREAM_TOKEN_RECEIVED_INCREMENTALLY,
      IFRAME_EVENTS.GENERATION_ENDED,
    ]);
    expect(events[4].args).toEqual(['你好！', 'gen-sse']);
    expect(events[5].args).toEqual(['好！', 'gen-sse']);

    // JSON 回退路径
    mocks.authorizedFetch.mockResolvedValueOnce(
      new Response(JSON.stringify({ ok: true, text: '非流回退', injected: [] }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    );
    const fallback = await runTavernGenerate(
      { generation_id: 'gen-json', should_stream: true, user_input: '测试2' },
      { runtimeHub: hub, mode: 'generateRaw' },
    );
    expect(fallback.text).toBe('非流回退');
    hub.dispose();
  });

  it('stopGenerationById 与 stopAllGeneration 中止对应 AbortController 并广播 GENERATION_STOPPED', async () => {
    const events: string[] = [];
    const hub = useTavernRuntimeHub();
    hub.registerFrame({
      win: {
        postMessage: (msg) => {
          const m = msg as { type?: string; name?: string };
          if (m.type === 'cross-event' && m.name) events.push(m.name);
        },
      },
      channel: 'kedai-resource-frame-v1',
      nonce: 'n2',
      kind: 'resource-frame',
    });

    mocks.authorizedFetch.mockImplementation(
      (_url: string, init?: RequestInit) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () => reject(new Error('aborted')));
        }),
    );

    const p1 = runTavernGenerate({ generation_id: 'g-a', user_input: '1' }, { runtimeHub: hub });
    const p2 = runTavernGenerate({ generation_id: 'g-b', user_input: '2' }, { runtimeHub: hub });
    expect(getActiveGenerationCount()).toBe(2);
    expect(stopGenerationById('g-a', hub)).toBe(true);
    await expect(p1).rejects.toThrow('aborted');
    expect(getActiveGenerationCount()).toBe(1);
    expect(stopAllGeneration(hub)).toBe(true);
    await expect(p2).rejects.toThrow('aborted');
    expect(getActiveGenerationCount()).toBe(0);
    expect(events.filter((e) => e === TAVERN_EVENTS.GENERATION_STOPPED)).toHaveLength(2);
    hub.dispose();
  });

  it('replaceTavernRegexesHost / replacePresetHost / loadPresetHost 与世界书 CRUD RPC 全链路', async () => {
    const hub = useTavernRuntimeHub({
      presetName: ref('Default'),
      presetNames: ref(['Default', 'Story']),
    });
    const sampleRx: TavernRegex = {
      id: 'r1',
      script_name: 's1',
      enabled: true,
      find_regex: '/a/g',
      trim_strings: [],
      replace_string: 'b',
      source: { user_input: false, ai_output: true, slash_command: false, world_info: false, reasoning: false },
      destination: { display: true, prompt: false },
      run_on_edit: false,
      min_depth: null,
      max_depth: null,
      scope: 'character',
    };
    const denied = await replaceTavernRegexesHost([sampleRx], { scope: 'character' }, { runtimeHub: hub });
    expect(denied.ok).toBe(false);

    setHighPrivilegeScriptsEnabled(true);
    const savedChar = vi.fn();
    const okRes = await replaceTavernRegexesHost([sampleRx], { scope: 'character' }, {
      runtimeHub: hub,
      onSaveCharacterRegex: savedChar,
    });
    expect(okRes.ok).toBe(true);
    expect(savedChar).toHaveBeenCalledTimes(1);
    expect(hub.buildSnapshot().regexes?.length).toBe(1);

    mocks.listPresets.mockResolvedValue({ active_id: 'pid-1', presets: [{ id: 'pid-1', name: 'Default' }, { id: 'pid-2', name: 'Story' }] });
    mocks.updatePreset.mockResolvedValue({});
    mocks.activatePreset.mockResolvedValue({});
    await replacePresetHost('in_use', { name: 'Default', settings: { temperature: 0.8 }, prompts: [{ id: 'main', name: 'Main', role: 'system', content: 'hi', enabled: true }] }, hub);
    expect(mocks.updatePreset).toHaveBeenCalledTimes(1);
    const loaded = await loadPresetHost('Story', hub);
    expect(loaded.loaded).toBe(true);
    expect(mocks.activatePreset).toHaveBeenCalledWith('pid-2');

    // 聊天绑定世界书 CRUD
    const chatWb = getOrCreateChatWorldbookHost('chat_custom', 'sess-9', hub);
    expect(chatWb).toBe('chat_custom');
    const created = (await dispatchWorldbookRpc('lorebook-create', chatWb, [{ comment: 'E1', content: 'C1' }], { runtimeHub: hub })) as { created: number; entries: Array<{ uid: number }> };
    expect(created.created).toBe(1);
    const read = (await dispatchWorldbookRpc('lorebook-entries', chatWb, undefined, { runtimeHub: hub })) as Array<{ uid: number }>;
    expect(read).toHaveLength(1);
    const del = (await dispatchWorldbookRpc('lorebook-delete', chatWb, [read[0].uid], { runtimeHub: hub })) as { deleted: number };
    expect(del.deleted).toBe(1);

    // 角色主世界书 delete
    const mockEntries: WorldBookEntry[] = [{ id: 10, comment: 'A', content: 'CA', keys: ['k'], enabled: true, constant: false }];
    mocks.getCharacterWorldEntries.mockResolvedValue(mockEntries);
    mocks.saveCharacterWorldEntries.mockResolvedValue([]);
    const delChar = (await dispatchWorldbookRpc('lorebook-delete', '主书', [10], {
      characterId: 'c1',
      primaryName: '主书',
      runtimeHub: hub,
    })) as { ok: boolean; deleted: number };
    expect(delChar.ok).toBe(true);
    expect(delChar.deleted).toBe(1);
    hub.dispose();
  });

  it('角色书新增只发新增行及 added，由后端重分配 UID，拒绝和部分保存不多报', async () => {
    const ctx = { characterId: 'c1', primaryName: '甲' };
    const list = [{ comment: '乙', content: '乙' }, { comment: '丙', content: '丙' }];
    const before = [{ id: 2, comment: '甲' }];
    mocks.getCharacterWorldEntries.mockResolvedValue(before);
    await expect(dispatchWorldbookRpc('lorebook-create', '甲', list, ctx)).resolves.toMatchObject({ ok: false, created: 0 });
    await expect(dispatchWorldbookRpc('lorebook-delete', '甲', [2], ctx)).resolves.toMatchObject({ ok: false, deleted: 0 });
    expect(mocks.saveCharacterWorldEntries).not.toHaveBeenCalled();
    setHighPrivilegeScriptsEnabled(true);
    mocks.saveCharacterWorldEntries.mockResolvedValue([{ id: 11, comment: '丙', content: '丙' }, ...before, { id: 10, comment: '其他写入' }]);
    const created = await dispatchWorldbookRpc('lorebook-create', '甲', list, ctx);
    expect(mocks.saveCharacterWorldEntries).toHaveBeenCalledWith('c1', [
      expect.objectContaining({ id: 3 }), expect.objectContaining({ id: 4 }),
    ], [], [3, 4]);
    expect(created).toMatchObject({ created: 1, created_ids: [11] });
    mocks.saveCharacterWorldEntries.mockResolvedValue(before);
    expect(await dispatchWorldbookRpc('lorebook-delete', '甲', [2, 8], ctx)).toMatchObject({ deleted: 0 });
    expect(mocks.saveCharacterWorldEntries).toHaveBeenLastCalledWith('c1', [], [2]);
  });

  it('两个桥同时提交相同新增或删除时只写入一次，撤销权限不得共用在途回执', async () => {
    const ctx = { characterId: 'c1', primaryName: '甲' };
    const before = [{ id: 2, comment: '乙' }];
    mocks.getCharacterWorldEntries.mockResolvedValue(before);
    mocks.saveCharacterWorldEntries.mockResolvedValue([...before, { id: 3, comment: '新条目', content: '新' }]);
    setHighPrivilegeScriptsEnabled(true);
    const result = await Promise.all([
      dispatchWorldbookRpc('lorebook-create', '甲', [{ name: '新条目', content: '新' }], ctx),
      dispatchWorldbookRpc('lorebook-create', '甲', [{ comment: '新条目', content: '新' }], ctx),
    ]);
    expect(result).toMatchObject([{ created: 1 }, { created: 1 }]);
    expect(mocks.saveCharacterWorldEntries).toHaveBeenCalledTimes(1);
    let finish!: (value: WorldBookEntry[]) => void;
    mocks.saveCharacterWorldEntries.mockReturnValueOnce(new Promise<WorldBookEntry[]>(resolve => { finish = resolve; }));
    const del = () => dispatchWorldbookRpc('lorebook-delete', '甲', [2], ctx);
    const allowed = Promise.all([del(), del()]);
    await vi.waitFor(() => expect(mocks.saveCharacterWorldEntries).toHaveBeenCalledTimes(2));
    setHighPrivilegeScriptsEnabled(false);
    const denied = del();
    finish([]);
    expect(await denied).toMatchObject({ ok: false, deleted: 0 });
    expect(await allowed).toMatchObject([{ deleted: 1 }, { deleted: 1 }]);
    expect(mocks.saveCharacterWorldEntries).toHaveBeenCalledTimes(2);
  });

  it('只含标题的无效新增不留隐藏行，含装饰器的有效正文原样写入', async () => {
    const ctx = { characterId: 'c1', primaryName: '甲' };
    setHighPrivilegeScriptsEnabled(true);
    mocks.getCharacterWorldEntries.mockResolvedValue([]);
    mocks.saveCharacterWorldEntries.mockResolvedValue([{ id: 1, comment: '有效', content: '内容' }]);
    const list = [{ name: '空行' }, { name: '有效', content: '@@depth 1\n内容' }];
    const result = await dispatchWorldbookRpc('lorebook-create', '甲', list, ctx);
    expect(mocks.saveCharacterWorldEntries.mock.calls[0][1]).toMatchObject([{ comment: '有效', content: list[1].content }]);
    expect(result).toMatchObject({ created: 1, created_ids: [1] });
  });

  it('会话书存储失败时新增和删除均不能返回成功，重读仍是原条目', async () => {
    const hub = useTavernRuntimeHub({ sessionId: ref('s1') });
    const ctx = { runtimeHub: hub };
    const name = getOrCreateChatWorldbookHost('本地书', 's1', hub);
    await dispatchWorldbookRpc('lorebook-create', name, [{ comment: '甲' }], ctx);
    const before = await dispatchWorldbookRpc('lorebook-entries', name, null, ctx);
    vi.stubGlobal('localStorage', {
      getItem: localStorage.getItem.bind(localStorage),
      setItem: () => { throw new Error('配额耗尽'); },
    });
    try {
      await expect(dispatchWorldbookRpc('lorebook-create', name, [{ comment: '乙' }], ctx)).rejects.toThrow();
      await expect(dispatchWorldbookRpc('lorebook-delete', name, [0], ctx)).rejects.toThrow();
      expect(await dispatchWorldbookRpc('lorebook-entries', name, null, ctx)).toEqual(before);
    } finally {
      vi.unstubAllGlobals();
      hub.dispose();
    }
  });

  it('useTavernRuntimeHub 自动清理帧级 injectPrompts/macroLike 并中继 refresh-message', () => {
    const onRefresh = vi.fn();
    const relayed: Array<{ type: string; name?: string; args?: unknown[] }> = [];
    const hub = useTavernRuntimeHub({
      messages: ref([{ id: 1, role: 'assistant', content: 'hi' }]),
      onRefreshMessage: onRefresh,
    });
    hub.registerFrame({
      win: { postMessage: (m) => relayed.push(m as { type: string; name?: string; args?: unknown[] }) },
      channel: 'kedai-resource-frame-v1',
      nonce: 'frame-n',
      kind: 'resource-frame',
    });

    expect(
      hub.handleFrameMessage(
        { type: 'inject-prompts', prompts: [{ id: 'f-inj', content: 'hello' }], once: false },
        { channel: 'kedai-resource-frame-v1', nonce: 'frame-n' },
      ),
    ).toBe(true);
    expect(
      hub.handleFrameMessage(
        { type: 'macro-like-register', source: 'FOO', flags: 'g', replacement: 'BAR' },
        { channel: 'kedai-resource-frame-v1', nonce: 'frame-n' },
      ),
    ).toBe(true);
    expect(getActiveInjectedPromptsPayload().map((p) => p.id)).toEqual(['f-inj']);
    expect(applyHostMacroLikes('FOO')).toBe('BAR');

    expect(
      hub.handleFrameMessage(
        { type: 'refresh-message', message_id: 0 },
        { channel: 'kedai-resource-frame-v1', nonce: 'frame-n' },
      ),
    ).toBe(true);
    expect(onRefresh).toHaveBeenCalledWith(0);
    expect(relayed.some((m) => m.type === 'cross-event' && m.name === 'character_message_rendered')).toBe(true);

    hub.unregisterFrame('kedai-resource-frame-v1', 'frame-n');
    expect(getActiveInjectedPromptsPayload()).toEqual([]);
    expect(applyHostMacroLikes('FOO')).toBe('FOO');
    hub.dispose();
  });
});

it('运行时写回按角色绑定取完整预设，保留精简快照省略的脚本、头像、图标和正则', async () => {
  mocks.listPresets.mockResolvedValue({ active_id: 'global', character_bindings: { c: 'local' }, presets: [] });
  const scripts = [{ id: 'a', name: '甲', content: '/* 脚本 */', icon: '🌱', enabled: true }];
  const original = { avatar: 'a.png', extensions: { regex_scripts: [{ id: 'r' }], tavern_helper: { scripts, variables: { n: 1 } } } };
  mocks.getPreset.mockResolvedValue({ id: 'local', document: { raw_extra: original } });
  mocks.updatePreset.mockResolvedValue({});
  const result = await replacePresetHost('in_use', { name: '甲', settings: {}, prompts: [], extensions: {
    tavern_helper: { scripts: [{ id: 'a', name: '甲', enabled: true }], variables: { n: 2 } },
  } }, undefined, undefined, 'c');
  expect(result.ok).toBe(true);
  expect(mocks.getPreset).toHaveBeenCalledWith('local');
  expect(mocks.updatePreset).toHaveBeenLastCalledWith('local', expect.objectContaining({
    document: expect.objectContaining({ raw_extra: {
      ...original, extensions: { ...original.extensions, tavern_helper: { scripts, variables: { n: 2 } } },
    } }),
  }));
});


it('即使脚本已有运行许可，取消写入或切换后也不能修改预设和运行态', async () => {
  vi.clearAllMocks();
  mocks.listPresets.mockResolvedValue({ active_id: 'a', presets: [{ id: 'a', name: '这是原文' }, { id: 'b', name: '从未启用' }] });
  mocks.askConfirm.mockResolvedValueOnce(false).mockResolvedValueOnce(false);
  const changed = vi.fn();
  const hub = useTavernRuntimeHub();
  const select = vi.spyOn(hub, 'selectPreset');
  const upsert = vi.spyOn(hub, 'upsertPreset');
  const replaced = await replacePresetHost('in_use', {
    name: '假名称', settings: {}, prompts: [{ id: 'main', role: 'system', content: '不保存' }],
  }, hub, changed);
  const loaded = await loadPresetHost('从未启用', hub, changed);
  expect(mocks.askConfirm).toHaveBeenCalledTimes(2);
  expect(mocks.askConfirm).toHaveBeenNthCalledWith(1, expect.objectContaining({ message: expect.stringContaining('这是原文') }));
  expect(replaced.ok).toBe(false);
  expect(loaded.loaded).toBe(false);
  expect(mocks.updatePreset).not.toHaveBeenCalled();
  expect(mocks.activatePreset).not.toHaveBeenCalled();
  expect(changed).not.toHaveBeenCalled();
  expect(select).not.toHaveBeenCalled();
  expect(upsert).not.toHaveBeenCalled();
});
