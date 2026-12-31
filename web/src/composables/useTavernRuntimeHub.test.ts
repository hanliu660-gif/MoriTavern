// @vitest-environment jsdom
import { nextTick, ref } from 'vue';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useTavernRuntimeHub } from './useTavernRuntimeHub';
import { broadcastCardEvent } from '../utils/sandboxBroadcast';
import type { CharacterRecord } from '../api/types';

function makeMockWin() {
  const received: Array<Record<string, unknown>> = [];
  return {
    win: {
      postMessage: vi.fn((msg: unknown) => {
        received.push(msg as Record<string, unknown>);
      }),
    },
    received,
  };
}

describe('useTavernRuntimeHub 统一三运行时宿主中枢', () => {
  const hubs: Array<ReturnType<typeof useTavernRuntimeHub>> = [];
  afterEach(() => {
    while (hubs.length > 0) hubs.pop()?.dispose();
    document.body.innerHTML = '';
    localStorage.clear();
  });


  it('首次只读快照仅补回缺失变量，不覆盖脚本和插件已在本机维护的值', () => {
    const hub = useTavernRuntimeHub({ sessionId: ref('s'), currentCharacterId: ref('c') });
    hubs.push(hub);
    const frame = { win: makeMockWin().win, nonce: 'initial', channel: 'kedai-render-panel-v1' };
    hub.registerFrame({ ...frame, kind: 'render-frame' });
    hub.handleFrameMessage({ type: 'vars-sync', scope: 'chat', variables: { note: '本机' } }, frame);
    const onlyLocal = { variables_changed: false, session_vars: { note: '旧值' } };
    hub.beginSlashVarUpdate()(onlyLocal);
    hub.handleFrameMessage({ type: 'vars-sync', scope: 'chat', variables: {} }, frame);
    hub.beginSlashVarUpdate()(onlyLocal);
    expect(hub.buildSnapshot().variables.chat).toEqual({});
    hub.handleFrameMessage({ type: 'vars-sync', scope: 'chat', variables: { note: '本机' } }, frame);
    const receipt = { variables_changed: false, session_vars: { note: '旧值', day: '潮汐' } };
    hub.beginSlashVarUpdate()(receipt);
    expect(hub.buildSnapshot().variables.chat).toEqual({ note:'本机', day:'潮汐' });
    hub.handleFrameMessage({ type:'vars-sync', scope: 'chat', variables: {note:'本机'} }, frame);
    hub.beginSlashVarUpdate()(receipt);
    expect(hub.buildSnapshot().variables.chat).toEqual({note:'本机'});
  });

  it('变量完整回执删除已清除的字段，保留卡片和扩展独立写入的变量', () => {
    const hub = useTavernRuntimeHub({ sessionId: ref('s'), currentCharacterId: ref('c') });
    hubs.push(hub);
    const frame = { win: makeMockWin().win, nonce: 'manual', channel: 'kedai-render-panel-v1' };
    hub.registerFrame({ ...frame, kind: 'render-frame' });
    for (const scope of ['chat', 'global', 'script', 'extension']) {
      hub.handleFrameMessage({ type: 'vars-sync', scope, variables: { local: '卡片' } }, frame);
    }
    hub.applySlashVarUpdates({ session_vars: { a: 1 }, global_vars: { b: 2 } });
    expect(hub.buildSnapshot().variables.chat).toEqual({ local: '卡片', a: 1 });
    hub.applySlashVarUpdates({ session_vars: {}, global_vars: {} });
    expect(hub.buildSnapshot().variables).toMatchObject({
      chat: { local: '卡片' }, global: { local: '卡片' },
      script: { 'kedai-script': { local: '卡片' } }, extension: { default: { local: '卡片' } },
    });
    expect(hub.buildSnapshot().variables.chat).not.toHaveProperty('a');
    expect(hub.buildSnapshot().variables.global).not.toHaveProperty('b');
  });

  it('分支读取等待中卡片的新修改和其他窗口的全局更新不会被迟到回执覆盖', () => {
    const hub = useTavernRuntimeHub({ sessionId: ref('s'), currentCharacterId: ref('c') });
    hubs.push(hub);
    hub.applySlashVarUpdates({ session_vars: { n: 1, old: 1 }, global_vars: { n: 1 } });
    const receive = hub.beginSlashVarUpdate();
    const frame = { win: makeMockWin().win, nonce: 'concurrent', channel: 'kedai-render-panel-v1' };
    hub.registerFrame({ ...frame, kind: 'render-frame' });
    hub.handleFrameMessage({ type: 'vars-sync', scope: 'chat', variables: { n: 7, old: 1, extra: '新' } }, frame);
    localStorage.setItem('kedai.card-globals.c', JSON.stringify({ n: 9, own: 3 }));
    receive({ session_vars: { n: 2, added: true }, global_vars: { n: 2, added: true } });
    expect(hub.buildSnapshot().variables.chat).toEqual({ n: 7, extra: '新', added: true });
    expect(hub.buildSnapshot().variables.global).toEqual({ n: 9, own: 3, added: true });
    expect(JSON.parse(localStorage.getItem('kedai.card-globals.c') || '{}')).toEqual({ n: 9, own: 3, added: true });
  });

  it('后发先回、同角色切会话又切回、切卡再返回及卸载均丢弃旧回执', () => {
    const sessionId = ref('s');
    const currentCharacterId = ref('a');
    const hub = useTavernRuntimeHub({ sessionId, currentCharacterId });
    hubs.push(hub);
    const old = hub.beginSlashVarUpdate();
    const recent = hub.beginSlashVarUpdate();
    recent({ session_vars: { name: '新' } });
    old({ session_vars: { name: '旧' } });
    expect(hub.buildSnapshot().variables.chat).toEqual({ name: '新' });
    const stale = hub.beginSlashVarUpdate();
    sessionId.value = 's2';
    sessionId.value = 's';
    stale({ session_vars: { stale: 1 } });
    expect(hub.buildSnapshot().variables.chat).toEqual({});
    const prior = hub.beginSlashVarUpdate();
    currentCharacterId.value = 'b';
    currentCharacterId.value = 'a';
    prior({ global_vars: { stale: 2 } });
    expect(hub.buildSnapshot().variables.global).toEqual({});
    const ended = hub.beginSlashVarUpdate();
    hub.dispose();
    ended({ global_vars: { stale: 3 } });
    expect(localStorage.getItem('kedai.card-globals.a')).toBeNull();
  });
  it('跨 iframe 广播 cross-event（不回声给发送方），并支持 global-init 广播与新帧继承', () => {
    const hub = useTavernRuntimeHub();
    hubs.push(hub);

    const fSandbox = makeMockWin();
    const fRes = makeMockWin();
    const fRender = makeMockWin();

    hub.registerFrame({ win: fSandbox.win, nonce: 'n1', channel: 'kedai-character-script-v1', kind: 'sandbox' });
    hub.registerFrame({ win: fRes.win, nonce: 'n2', channel: 'kedai-resource-frame-v1', kind: 'resource-frame' });
    hub.registerFrame({ win: fRender.win, nonce: 'n3', channel: 'kedai-render-panel-v1', kind: 'render-frame' });
    expect(hub.getRegisteredCount()).toBe(3);

    // resource-frame 发出 cross-event：sandbox 与 render-frame 收到，resource-frame 自身不收到（防回声）
    const handled = hub.handleFrameMessage(
      { type: 'cross-event', name: 'custom_sync', args: ['alpha', 42] },
      { channel: 'kedai-resource-frame-v1', nonce: 'n2', win: fRes.win },
    );
    expect(handled).toBe(true);
    expect(fRes.received).toHaveLength(0);
    expect(fSandbox.received).toEqual([
      { channel: 'kedai-character-script-v1', nonce: 'n1', type: 'cross-event', name: 'custom_sync', args: ['alpha', 42] },
    ]);
    expect(fRender.received).toEqual([
      { channel: 'kedai-render-panel-v1', nonce: 'n3', type: 'cross-event', name: 'custom_sync', args: ['alpha', 42] },
    ]);

    // global-init 广播给其余框架，且写入 buildSnapshot().sharedGlobals
    hub.handleFrameMessage(
      { type: 'global-init', name: 'StoryAPI', value: { v: 2 } },
      { channel: 'kedai-character-script-v1', nonce: 'n1', win: fSandbox.win },
    );
    expect(fRes.received.some((m) => m.type === 'global-init' && m.name === 'StoryAPI')).toBe(true);
    expect(fRender.received.some((m) => m.type === 'global-init' && m.name === 'StoryAPI')).toBe(true);
    expect(hub.buildSnapshot().sharedGlobals).toEqual({ StoryAPI: { v: 2 } });
  });

  it('响应消息/生成态变更推送 sync-delta，并将宿主生命周期事件广播到非 sandbox 框架', async () => {
    const messages = ref([{ id: 1, role: 'assistant', content: '开场白', extra: {} }]);
    const generating = ref(false);
    const currentCharacter = ref<CharacterRecord | null>({
      id: 'c1',
      name: '铃',
      chara_name: '铃',
      first_mes: '开场白',
      alternate_greetings: ['开场白2'],
    } as Partial<CharacterRecord> as CharacterRecord);
    const hub = useTavernRuntimeHub({
      messages,
      generating,
      currentCharacter,
      currentCharacterId: ref('c1'),
      userName: ref('旅人'),
    });
    hubs.push(hub);

    const fSandbox = makeMockWin();
    const fRes = makeMockWin();
    hub.registerFrame({ win: fSandbox.win, nonce: 'ns', channel: 'kedai-character-script-v1', kind: 'sandbox' });
    hub.registerFrame({ win: fRes.win, nonce: 'nr', channel: 'kedai-resource-frame-v1', kind: 'resource-frame' });

    // 生成态变更推送 sync-delta
    generating.value = true;
    await Promise.resolve();
    expect(fRes.received.some((m) => m.type === 'sync-delta' && (m.delta as { generating?: boolean }).generating === true)).toBe(true);

    // 宿主 broadcastCardEvent 广播到 resource-frame，不重复经 Hub 推给 sandbox
    fSandbox.received.length = 0;
    fRes.received.length = 0;
    broadcastCardEvent('message_received', 1, 'normal');
    expect(fRes.received).toEqual([
      { channel: 'kedai-resource-frame-v1', nonce: 'nr', type: 'cross-event', name: 'message_received', args: [1, 'normal'] },
    ]);
    expect(fSandbox.received).toHaveLength(0);
  });

  it('处理 host-style 清洗作用域注入、host-chat-attr 安全属性桥、tavern-slash 回复与 dispose 清理', async () => {
    const container = document.createElement('div');
    container.setAttribute('data-kd-scope', 'card-c1');
    const chat = document.createElement('div');
    chat.id = 'chat';
    container.appendChild(chat);
    document.body.appendChild(container);

    const executeSlash = vi.fn(async () => ({
      ok: true,
      pipe: '99',
      outputs: ['99'],
      variables_changed: true,
      session_vars: { hp: 99 },
    }));

    const hub = useTavernRuntimeHub({
      scrollArea: ref(container),
      executeSlash,
    });
    hubs.push(hub);

    const fRes = makeMockWin();
    hub.registerFrame({ win: fRes.win, nonce: 'n1', channel: 'kedai-resource-frame-v1', kind: 'resource-frame' });

    // host-style 清洗并按 data-kd-scope 作用域化注入
    hub.handleFrameMessage(
      { type: 'host-style', id: 'theme-1', css: '.box { color: red; behavior: url(evil.htc); }' },
      { channel: 'kedai-resource-frame-v1', nonce: 'n1', win: fRes.win },
    );
    const styleEl = container.querySelector('style[data-kd-host-style-id="theme-1"]');
    expect(styleEl).not.toBeNull();
    expect(styleEl?.textContent).toContain('[data-kd-scope="card-c1"]');
    expect(styleEl?.textContent).not.toContain('behavior');

    // host-chat-attr 只放行安全 data-*，拒绝 data-kd-*
    hub.handleFrameMessage(
      { type: 'host-chat-attr', op: 'set', name: 'data-theme', value: 'noir' },
      { channel: 'kedai-resource-frame-v1', nonce: 'n1', win: fRes.win },
    );
    hub.handleFrameMessage(
      { type: 'host-chat-attr', op: 'set', name: 'data-kd-scope', value: 'hijack' },
      { channel: 'kedai-resource-frame-v1', nonce: 'n1', win: fRes.win },
    );
    expect(chat.getAttribute('data-theme')).toBe('noir');
    expect(chat.getAttribute('data-kd-scope')).toBeNull();

    // tavern-slash 回传 tavern-slash-result 并推送变量 sync-delta
    hub.handleFrameMessage(
      { type: 'tavern-slash', id: 'sl-1', command: '/getvar hp' },
      { channel: 'kedai-resource-frame-v1', nonce: 'n1', win: fRes.win },
    );
    await new Promise((r) => setTimeout(r, 10));
    expect(fRes.received).toContainEqual({
      channel: 'kedai-resource-frame-v1',
      nonce: 'n1',
      type: 'tavern-slash-result',
      id: 'sl-1',
      ok: true,
      pipe: '99',
      error: undefined,
    });
    expect(fRes.received.some((m) => m.type === 'sync-delta' && ((m.delta as { variables?: { chat?: { hp?: number } } }).variables?.chat?.hp === 99))).toBe(true);

    // dispose 彻底清理样式与 data-* 属性
    hub.dispose();
    expect(container.querySelector('style[data-kd-host-style-id="theme-1"]')).toBeNull();
    expect(chat.getAttribute('data-theme')).toBeNull();
  });

  it('沙箱卸载或切角色时同步清理其登记的 sharedGlobals，防止重建竞态提前放行 waitGlobalInitialized', async () => {
    const cid = ref<string | null>('c1');
    const hub = useTavernRuntimeHub({ currentCharacterId: cid });
    hubs.push(hub);

    const fSb1 = makeMockWin();
    hub.registerFrame({ win: fSb1.win, nonce: 'sb1', channel: 'kedai-sandbox-v1', kind: 'sandbox' });
    hub.handleFrameMessage(
      { type: 'global-init', name: 'CardBridge', value: { ok: true } },
      { channel: 'kedai-sandbox-v1', nonce: 'sb1', win: fSb1.win },
    );
    expect(hub.buildSnapshot().sharedGlobals).toEqual({ CardBridge: { ok: true } });

    // 沙箱 #1 卸载后，其登记的全局一并清除
    hub.unregisterFrame('kedai-sandbox-v1', 'sb1');
    expect(hub.buildSnapshot().sharedGlobals).toEqual({});

    // 切角色时同样清空全局表
    const fSb2 = makeMockWin();
    hub.registerFrame({ win: fSb2.win, nonce: 'sb2', channel: 'kedai-sandbox-v1', kind: 'sandbox' });
    hub.handleFrameMessage(
      { type: 'global-init', name: 'CharALib', value: 1 },
      { channel: 'kedai-sandbox-v1', nonce: 'sb2', win: fSb2.win },
    );
    expect(hub.buildSnapshot().sharedGlobals).toEqual({ CharALib: 1 });
    cid.value = 'c2';
    await nextTick();
    expect(hub.buildSnapshot().sharedGlobals).toEqual({});
  });
});

it('换预设后运行时清除旧脚本覆盖和旧图标', () => {
  const doc = (name: string) => ({ name, prompts: [], prompt_order: [], sampling: {}, raw_extra: { extensions: { icon: name } } });
  const activePreset = ref(doc('甲'));
  const hub = useTavernRuntimeHub({ activePreset });
  hub.upsertPreset('in_use', { name: '甲', settings: {}, prompts: [], extensions: { icon: '覆盖' } });
  activePreset.value = doc('乙');
  expect(hub.buildSnapshot().presets?.in_use.extensions?.icon).toBe('乙');
  hub.dispose();
});
