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
  listPresets: vi.fn(),
  updatePreset: vi.fn(),
  activatePreset: vi.fn(),
  saveRegexScripts: vi.fn(),
  getCharacterWorldEntries: vi.fn(),
  saveCharacterWorldEntries: vi.fn(),
}));

vi.mock('../api/client', () => ({
  BASE: '/api',
  authorizedFetch: mocks.authorizedFetch,
}));
vi.mock('../api/presets', () => ({
  listPresets: mocks.listPresets,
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
