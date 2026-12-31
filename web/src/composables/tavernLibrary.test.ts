// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { ref } from 'vue';
const metaName = 'mori-library-id';
const id = '00000000-0000-4000-8000-000000000001';
const prefix = 'mori.library.v1:' + id + ':';
async function loadIndependent() {
  vi.resetModules();
  const meta = document.createElement('meta');
  meta.name = metaName;
  meta.content = id;
  document.head.prepend(meta);
  return {
    dom: await import('../sandbox/dom-rpc'),
    globals: await import('../sandbox/shared-globals'),
    runtime: await import('./useTavernRuntimeHub'),
    book: await import('./useTavernPhase5Host'),
  };
}
afterEach(() => {
  document.head.querySelectorAll('meta[name="mori-library-id"]').forEach(node => node.remove());
  localStorage.clear();
  vi.resetModules();
});

it('独立资料库不读原库角色变量，运行时和沙箱看到同一份新变量', async () => {
  const key = 'kedai.card-globals.same';
  localStorage.setItem(key, '{"place":"旧码头"}');
  const { dom, runtime } = await loadIndependent();
  const hub = runtime.useTavernRuntimeHub({ currentCharacterId: ref('same') });
  expect(dom.readCardGlobals('same')).toEqual({});
  expect(hub.buildSnapshot().variables.global).toEqual({});
  hub.applySlashVarUpdates({ global_vars: { place: '新码头' } });
  expect(dom.readCardGlobals('same')).toEqual({ place: '新码头' });
  expect(JSON.parse(localStorage.getItem(key)!)).toEqual({ place: '旧码头' });
  hub.dispose();
});

it('角色共享对象只在当前库恢复和更新', async () => {
  const key = 'kedai.card-shared.same';
  localStorage.setItem(key, '{"Story":{"x":1}}');
  const { globals } = await loadIndependent();
  expect(globals.getCardSharedGlobals('same')).toEqual({});
  globals.publishCardSharedGlobals('same', { Story: { x: 2 } });
  expect(JSON.parse(localStorage.getItem(prefix + key)!)).toEqual({ Story: { x: 2 } });
  expect(JSON.parse(localStorage.getItem(key)!)).toEqual({ Story: { x: 1 } });
});

it('卡内配置与面板底稿按库合并，清除只影响当前库', async () => {
  const key = 'kedai.sandbox-localstorage.v1';
  const res = 'kedai.resource-storage.v1';
  localStorage.setItem(key, '{"from":"old"}');
  localStorage.setItem(res, '{"script-panel:a":{"local":{"author":"old"}}}');
  localStorage.setItem(prefix + res, '{"script-panel:a":{"local":{"book":"new"}}}');
  const { dom } = await loadIndependent();
  expect(dom.readScriptLocalStorage()).toEqual({ book: 'new' });
  dom.applyScriptLocalStorageOp('set','lang','zh');
  expect(dom.readScriptLocalStorage()).toEqual({ book: 'new', lang: 'zh' });
  dom.applyScriptLocalStorageOp('clear', null, null);
  expect(localStorage.getItem(key)).toBe('{"from":"old"}');
});

it('同名会话世界书在两个资料库中互不覆盖', async () => {
  const key = 'kedai.chat-wb.v1.世界';
  const before = '[{"id":0,"comment":"旧"}]';
  localStorage.setItem(key, before);
  const { book } = await loadIndependent();
  const added = book.upsertChatWorldbookEntriesHost('世界', [{comment:'新', content:'新词条'}], 'create');
  expect(added.entries).toHaveLength(1);
  expect(localStorage.getItem(key)).toBe(before);
  expect(JSON.parse(localStorage.getItem(prefix + key)!)).toHaveLength(1);
});

it('同一角色切换会话后旧聊天的世界书关联和会话变量立即失效', async () => {
  const { runtime } = await loadIndependent();
  const sessionId = ref('s1');
  const hub = runtime.useTavernRuntimeHub({ sessionId, currentCharacterId: ref('same') });
  hub.setChatWorldbookName('城外');
  hub.applySlashVarUpdates({ session_vars: { old: 1 }, global_vars: { place: '码头' } });
  sessionId.value = 's2';
  expect(hub.getChatWorldbookName()).toBeNull();
  expect(hub.buildSnapshot().variables.chat).toEqual({});
  expect(hub.buildSnapshot().variables.global).toEqual({place:'码头'});
  hub.dispose();
});

it('同库切换角色不带出上个角色的全局脚本变量', async () => {
  const { runtime } = await loadIndependent();
  const currentCharacterId = ref('a');
  const hub = runtime.useTavernRuntimeHub({ currentCharacterId });
  hub.applySlashVarUpdates({ global_vars: { place: '码头' } });
  currentCharacterId.value = 'b';
  expect(hub.buildSnapshot().variables.global).toEqual({});
  currentCharacterId.value = 'a';
  expect(hub.buildSnapshot().variables.global).toEqual({place:'码头'});
  hub.dispose();
});

it('会话切回同一编号，旧卡片与尚未结束的变量更新都不可再写入', async () => {
  const { runtime } = await loadIndependent();
  const sessionId = ref('s1');
  let finish!: () => void;
  const wait = new Promise<void>(done => {finish = done;});
  const hub = runtime.useTavernRuntimeHub({ sessionId, executeSlash: async () => {
    await wait;
    return { ok:true, pipe:'1', outputs: ['1'], variables_changed:true, session_vars:{ old: 9 } };
  } });
  const frame = { win:{ postMessage: vi.fn() } as unknown as Window, nonce:'isolated', channel:'kedai-resource-frame-v1' };
  hub.registerFrame({ ...frame, kind:'resource-frame' });
  expect(hub.handleFrameMessage({type:'tavern-slash', id:'a', command:'/getvar x'}, frame)).toBe(true);
  sessionId.value = 's2';
  sessionId.value = 's1';
  finish();
  await new Promise(done => setTimeout(done, 0));
  expect(hub.buildSnapshot().variables.chat).toEqual({});
  expect(hub.getRegisteredCount()).toBe(0);
  expect(hub.handleFrameMessage({type:'global-init', name:'old', value:42}, frame)).toBe(false);
  expect(hub.buildSnapshot().sharedGlobals).toEqual({});
  hub.dispose();
});
