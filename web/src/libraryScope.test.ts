// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { createPinia } from 'pinia';

const first = '00000000-0000-4000-8000-000000000001';
const second = '00000000-0000-4000-8000-000000000002';
const prefix = 'mori.chat-draft.v1:';
const grantKey = 'kedai.character-script-authorizations.v1';
const callKey = 'kedai.tavern-call-log';
const hash = 'a'.repeat(64);

function metadata(id?: string) {
  document.head.querySelectorAll('meta[name="mori-library-id"]').forEach(m => m.remove());
  if (id === undefined) return;
  const tag = document.createElement('meta');
  tag.name = 'mori-library-id';
  tag.content = id;
  document.head.prepend(tag);
}

async function boot(id?: string) {
  metadata(id);
  vi.resetModules();
  const { libraryScopedKey } = await import('./libraryScope');
  const { useComposerDraftsStore } = await import('./stores/composerDrafts');
  const { LocalScriptAuthorizationStore } = await import('./scriptAuthorization');
  const { logTavernCall } = await import('./composables/resourceFrameUtils');
  const position = await import('./lastPosition');
  return {
    key: libraryScopedKey,
    position,
    drafts: useComposerDraftsStore(createPinia()),
    permissions: new LocalScriptAuthorizationStore(localStorage),
    logTavernCall,
  };
}

afterEach(() => {
  vi.restoreAllMocks();
  metadata();
  localStorage.clear();
});

it('旧库和无标记的桌面端沿用原键，独立库在模块加载时绑定首个标记', async () => {
  const defaults = await boot();
  const empty = await boot('');
  const imported = await boot(first);
  metadata(second);
  for (const key of [prefix, grantKey, callKey]) {
    expect(defaults.key(key)).toBe(key);
    expect(empty.key(key)).toBe(key);
    expect(imported.key(key)).toBe('mori.library.v1:' + first + ':' + key);
  }
});

it('相同角色、会话与未绑定草稿分别恢复，跨库删除和迟到回执不清掉其他库的文字', async () => {
  const base = await boot();
  base.drafts.setChatText(base.drafts.chatDraft('c', 's'), '原库正文');
  base.drafts.setChatText(base.drafts.chatDraft('other', null), '原库未绑定');
  const a = await boot(first);
  const draft = a.drafts.chatDraft('c', 's');
  expect(draft.text).toBe('');
  expect(a.drafts.chatDraft('other', 's2').text).toBe('');
  a.drafts.setChatText(draft, '副本甲');
  const b = await boot(second);
  expect(b.drafts.chatDraft('c', 's').text).toBe('');
  b.drafts.setChatText(b.drafts.chatDraft('c', 's'), '副本乙');
  a.drafts.acceptChatSend(draft, '副本甲', []);
  expect((await boot(first)).drafts.chatDraft('c', 's').text).toBe('');
  expect((await boot(second)).drafts.chatDraft('c', 's').text).toBe('副本乙');
  (await boot(first)).drafts.removeChatDrafts({ characterId: 'c' });
  (await boot()).drafts.removeChatDrafts({ sessionId: 's' });
  expect((await boot(second)).drafts.chatDraft('c', 's').text).toBe('副本乙');
  expect((await boot()).drafts.chatDraft('other', 's2').text).toBe('原库未绑定');
});

it('独立库中同一角色及脚本初始未授权，授权、撤销和调用记录不读写其他资料库', async () => {
  const base = await boot();
  base.permissions.grant('c', hash);
  base.logTavernCall({ method: 'fixture-base' });
  const initial = localStorage.getItem(callKey);
  const a = await boot(first);
  const reads = vi.spyOn(Storage.prototype, 'getItem');
  expect(a.permissions.list()).toHaveLength(0);
  expect(a.permissions.isAuthorized('c', hash)).toBe(false);
  a.permissions.grant('c', hash);
  a.logTavernCall({ method: 'fixture-copy' });
  expect(reads).not.toHaveBeenCalledWith(grantKey);
  expect(reads).not.toHaveBeenCalledWith(callKey);
  reads.mockRestore();
  expect(localStorage.getItem(callKey)).toBe(initial);
  expect(JSON.parse(localStorage.getItem(a.key(callKey)) || '[]')).toHaveLength(1);
  expect((await boot(second)).permissions.isAuthorized('c', hash)).toBe(false);
  expect((await boot(first)).permissions.isAuthorized('c', hash)).toBe(true);
  a.permissions.revoke('c');
  expect((await boot()).permissions.isAuthorized('c', hash)).toBe(true);
  expect((await boot(first)).permissions.isAuthorized('c', hash)).toBe(false);
});

it('重启后只恢复本库的角色与卷，删除同编号的另一份角色不影响原库的上次位置', async () => {
  const original = (await boot()).position;
  original.writeLastCharacterId('c');
  original.writeLastSessionId('c', 's');
  const copy = (await boot(first)).position;
  expect(copy.readLastCharacterId()).toBeNull();
  expect(copy.readLastSessionId('c')).toBeNull();
  copy.writeLastCharacterId('c');
  copy.writeLastSessionId('c', 'new');
  expect((await boot(first)).position.readLastSessionId('c')).toBe('new');
  copy.removeCharacterPosition('c');
  expect(original.readLastCharacterId()).toBe('c');
  expect(original.readLastSessionId('c')).toBe('s');
});
