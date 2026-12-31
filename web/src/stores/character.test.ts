import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

// node 环境无 localStorage,补内存桩(与 storeFacade.test.ts 同款)
const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

// mock 整个 api 层:本测试只关心「重进时恢复上次角色/会话」的选择逻辑
const mocked = vi.hoisted(() => ({
  listCharacters: vi.fn(),
  fetchInitVars: vi.fn(),
  listSessions: vi.fn(),
  fetchHistory: vi.fn(),
  createSession: vi.fn(),
  getSessionTotalTokens: vi.fn(),
  getGlobalTotalTokens: vi.fn(),
  countTokens: vi.fn(),
  deleteCharacter: vi.fn(),
  uploadCharacter: vi.fn(),
  updateCharacter: vi.fn(),
  getScriptAuthorization: vi.fn().mockResolvedValue({ current_hash: '', authorized: false, script_authorization_generation: '' }),
  grantScriptAuthorization: vi.fn().mockResolvedValue(undefined),
  revokeScriptAuthorization: vi.fn().mockResolvedValue(undefined),
  streamChat: vi.fn(),
  stopChat: vi.fn(),
  // 卡级脚本收集/授权哈希/initvar 兜底经 fetchCharacterDetail 拉详情;拒绝=无详情(不缓存,下
  // 次重试),selectCharacter 后台预拉静默退化为纯 regex 哈希
  getCharacter: vi.fn().mockRejectedValue(new Error('测试环境无详情')),
  // 全局正则库(IMPHUB ⑥):选角链路的授权哈希闸门会幂等拉取;缺省空库
  getRegexScripts: vi.fn().mockResolvedValue([]),
}));
vi.mock('../api', () => mocked);

import { useCharacterStore } from './character';
import { useComposerDraftsStore } from './composerDrafts';
import { useChatStore } from './chat';
import { useRegexScriptsStore } from './regexScripts';
import { useUiPrefsStore } from './uiPrefs';
import { writeLastCharacterId, writeLastSessionId, readLastSessionId, readLastCharacterId } from '../lastPosition';


const CHAR_1 = { id: 'c1', script_authorization_generation: '', chara_name: '最新角色', name: 'new', description: '', first_mes: '', alternate_greetings: [], regex_scripts: [] };
const CHAR_2 = { id: 'c2', script_authorization_generation: '', chara_name: '上次角色', name: 'old', description: '', first_mes: '', alternate_greetings: [], regex_scripts: [] };

/** 手工控制时序的 Promise(FE-1 迟到响应测试用) */
function deferred<T>(): { promise: Promise<T>; resolve: (v: T) => void } {
  let resolveFn: ((v: T) => void) | null = null;
  const promise = new Promise<T>((res) => {
    resolveFn = res;
  });
  return {
    promise,
    resolve: (v: T) => {
      if (resolveFn) resolveFn(v);
    },
  };
}

/** 让微任务跑完(FE-1 时序控制用) */
async function flush(): Promise<void> {
  await new Promise((r) => setTimeout(r, 0));
}

beforeEach(() => {
  memStorage.clear();
  vi.clearAllMocks();
  setActivePinia(createPinia());
  mocked.listCharacters.mockResolvedValue([CHAR_1, CHAR_2]); // 列表按 created_at DESC:c1 最新
  mocked.fetchInitVars.mockResolvedValue({});
  mocked.listSessions.mockImplementation(async (cid: string) =>
    cid === 'c2'
      ? [{ id: 's8', title: '较近会话' }, { id: 's9', title: '上次会话' }]
      : [{ id: 's1', title: 'c1 会话' }],
  );
  mocked.fetchHistory.mockResolvedValue([]);
  mocked.getSessionTotalTokens.mockResolvedValue(0);
  mocked.getGlobalTotalTokens.mockResolvedValue(0);
  mocked.countTokens.mockResolvedValue(0);
});

describe('重进恢复上次浏览位置(修复「重进后聊天记录丢失」UX 主因)', () => {
  it('loadCharacters 恢复上次选中的角色与该角色的上次会话,而非落在最新角色', async () => {
    writeLastCharacterId('c2');
    writeLastSessionId('c2', 's9');

    const character = useCharacterStore();
    await character.loadCharacters();

    expect(character.currentCharacterId).toBe('c2');
    expect(useChatStore().currentSessionId).toBe('s9');
    expect(mocked.fetchHistory).toHaveBeenCalledWith('s9');
  });

  it('上次角色已删除:回退到列表首位并刷新记忆', async () => {
    writeLastCharacterId('deleted-char');

    const character = useCharacterStore();
    await character.loadCharacters();

    expect(character.currentCharacterId).toBe('c1');
    expect(readLastCharacterId()).toBe('c1');
  });

  it('该角色上次会话已删除:回退到最近会话并刷新记忆', async () => {
    writeLastCharacterId('c2');
    writeLastSessionId('c2', 'deleted-session');

    const character = useCharacterStore();
    await character.loadCharacters();

    expect(useChatStore().currentSessionId).toBe('s8'); // sessions[0](最近)
    expect(readLastSessionId('c2')).toBe('s8');
  });

  it('切换会话时写入记忆,供下次重进恢复', async () => {
    const character = useCharacterStore();
    await character.loadCharacters(); // 无记忆 → 落在 c1
    await character.selectCharacter('c2');
    const chat = useChatStore();
    expect(chat.currentSessionId).toBe('s8');

    await chat.switchSession('s9');
    expect(readLastSessionId('c2')).toBe('s9');
    expect(readLastCharacterId()).toBe('c2');
  });
});

describe('选角并行读取与恢复顺序', () => {
  it('正则加载期间并行读初始变量和会话，每项只取一次，详情兜底完成后才加载历史', async () => {
    const regex = deferred<unknown[]>();
    const detail = deferred<unknown>();
    mocked.getRegexScripts.mockReturnValueOnce(regex.promise);
    mocked.getCharacter.mockReturnValueOnce(detail.promise);
    const chat = useChatStore();
    const opening = useCharacterStore().selectCharacter('c1');
    await flush();
    const beforeRegex = [mocked.fetchInitVars.mock.calls.length, mocked.listSessions.mock.calls.length];
    expect(mocked.fetchHistory).not.toHaveBeenCalled();
    expect(chat.sessions).toEqual([]);
    regex.resolve([]);
    await vi.waitFor(() => expect(mocked.getCharacter).toHaveBeenCalledOnce());
    expect(mocked.fetchHistory).not.toHaveBeenCalled();
    const entry = { comment: '[initvar]起点', content: '{"进度":1}' };
    detail.resolve({ ...CHAR_1, data_raw: { character_book: { entries: [entry] } } });
    await opening;
    expect(beforeRegex).toEqual([1, 1]);
    expect(mocked.fetchInitVars).toHaveBeenCalledExactlyOnceWith('c1');
    expect(mocked.listSessions).toHaveBeenCalledExactlyOnceWith('c1');
    expect(mocked.getCharacter).toHaveBeenCalledExactlyOnceWith('c1');
    expect(chat.initVarEntries).toEqual({ [entry.comment]: entry.content });
    expect(mocked.fetchHistory).toHaveBeenCalledExactlyOnceWith('s1');
  });

  it('详情失败时本次选择不重复请求，变量回退为空并保留首句自动建会话', async () => {
    const init = deferred<Record<string, string>>();
    mocked.fetchInitVars.mockReturnValueOnce(init.promise);
    mocked.listCharacters.mockResolvedValueOnce([{ ...CHAR_1, first_mes: '开场白' }]);
    mocked.listSessions.mockResolvedValueOnce([]);
    mocked.createSession.mockResolvedValueOnce({ id: 'created', character_id: 'c1' });
    const opening = useCharacterStore().loadCharacters();
    await vi.waitFor(() => expect(mocked.getCharacter).toHaveBeenCalledOnce());
    await flush();
    init.resolve({});
    await opening;
    expect(mocked.getCharacter).toHaveBeenCalledOnce();
    expect(useChatStore().initVarEntries).toEqual({});
    expect(mocked.createSession).toHaveBeenCalledExactlyOnceWith('c1', undefined, 0);
    expect(mocked.fetchHistory).toHaveBeenCalledExactlyOnceWith('created');
  });

  it('手动切会话优先于尚未完成的角色恢复，不回填过时列表或覆盖位置', async () => {
    const list = deferred<Array<{ id: string }>>();
    mocked.listSessions.mockReturnValueOnce(list.promise);
    const chat = useChatStore();
    const opening = useCharacterStore().selectCharacter('c1');
    await vi.waitFor(() => expect(mocked.getCharacter).toHaveBeenCalled());
    // 手动目标不在尚未恢复的本地列表中，另一次读取确认它确实属于 c1。
    mocked.listSessions.mockResolvedValueOnce([{ id: 'manual', character_id: 'c1' }]);
    await chat.switchSession('manual');
    list.resolve([{ id: 's1' }]);
    await opening;
    expect(chat.currentSessionId).toBe('manual');
    expect(chat.sessions).toEqual([]);
    expect(readLastSessionId('c1')).toBe('manual');
    expect(mocked.fetchHistory).toHaveBeenCalledExactlyOnceWith('manual');
  });

  it('等待正则时切换会话，旧的恢复不能清除新会话和消息', async () => {
    const regex = deferred<unknown[]>();
    mocked.getRegexScripts.mockReturnValueOnce(regex.promise);
    mocked.fetchHistory.mockResolvedValueOnce([{ id: 7, role: 'user', content: '保留', extra: {} }]);
    const chat = useChatStore();
    const opening = useCharacterStore().selectCharacter('c1');
    // 手动目标不在尚未恢复的本地列表中，另一次读取确认它确实属于 c1。
    mocked.listSessions.mockResolvedValueOnce([{ id: 'manual', character_id: 'c1' }]);
    await chat.switchSession('manual');
    regex.resolve([]);
    await opening;
    expect(chat.currentSessionId).toBe('manual');
    expect(chat.messages.map((m) => m.id)).toEqual([7]);
    expect(mocked.fetchHistory).toHaveBeenCalledOnce();
  });

  it('切走后又切回同一角色，第一次的会话响应不能替换新列表', async () => {
    const first = deferred<Array<{ id: string }>>();
    mocked.listSessions.mockReturnValueOnce(first.promise);
    const character = useCharacterStore();
    const opening = character.selectCharacter('c1');
    await vi.waitFor(() => expect(mocked.listSessions).toHaveBeenCalledOnce());
    await character.selectCharacter('c2');
    await character.selectCharacter('c1');
    first.resolve([{ id: 'stale' }]);
    await opening;
    expect(useChatStore().sessions.map((s) => s.id)).toEqual(['s1']);
    expect(readLastSessionId('c1')).toBe('s1');
  });

  it('提前失败的读取立即接住拒绝，只有仍在等待恢复的角色才提示会话加载失败', async () => {
    const regex = deferred<unknown[]>();
    mocked.getRegexScripts.mockReturnValueOnce(regex.promise);
    mocked.fetchInitVars.mockRejectedValueOnce(new Error('变量测试失败'));
    mocked.listSessions.mockRejectedValueOnce(new Error('会话测试失败'));
    const character = useCharacterStore();
    const opening = character.selectCharacter('c1');
    await flush();
    const started = mocked.listSessions.mock.calls.length;
    expect(useUiPrefsStore().dataLoadError).toBeFalsy();
    regex.resolve([]);
    await opening;
    expect(started).toBe(1);
    expect(useUiPrefsStore().dataLoadError).toContain('会话测试失败');
    expect(mocked.fetchHistory).not.toHaveBeenCalled();
  });

  it('旧角色在正则返回前就切走，预读失败不会留下未处理拒绝或写入全局提示', async () => {
    const regex = deferred<unknown[]>();
    mocked.getRegexScripts.mockReturnValueOnce(regex.promise);
    mocked.fetchInitVars.mockRejectedValueOnce(new Error('旧变量读取失败'));
    mocked.listSessions.mockRejectedValueOnce(new Error('旧会话读取失败'));
    const character = useCharacterStore();
    const old = character.selectCharacter('c1');
    useRegexScriptsStore().regexScriptsLoaded = true;
    await character.selectCharacter('c2');
    await flush();
    regex.resolve([]);
    await old;
    expect(useUiPrefsStore().dataLoadError).toBeFalsy();
    expect(useChatStore().currentSessionId).toBe('s8');
    expect(mocked.fetchHistory).toHaveBeenCalledExactlyOnceWith('s8');
  });

  it('初始变量非空时不等待慢详情，迟到详情不改变已恢复的初始变量', async () => {
    const detail = deferred<unknown>();
    mocked.getCharacter.mockReturnValueOnce(detail.promise);
    const entries = { '[initvar]起点': '{"进度":2}' };
    mocked.fetchInitVars.mockResolvedValueOnce(entries);
    const opening = useCharacterStore().selectCharacter('c1');
    await vi.waitFor(() => expect(mocked.fetchHistory).toHaveBeenCalledExactlyOnceWith('s1'));
    expect(useChatStore().initVarEntries).toEqual(entries);
    detail.resolve({ ...CHAR_1, data_raw: { character_book: { entries: [{ comment: '[InitVar]旧值', content: '{}' }] } } });
    await opening;
    await flush();
    expect(useChatStore().initVarEntries).toEqual(entries);
  });

  it('空库、关闭自动选择或已有角色时不额外读取会话或变量', async () => {
    const character = useCharacterStore();
    mocked.listCharacters.mockResolvedValueOnce([]);
    await character.loadCharacters();
    await character.loadCharacters(false);
    character.currentCharacterId = 'c1';
    await character.loadCharacters();
    expect(mocked.fetchInitVars).not.toHaveBeenCalled();
    expect(mocked.listSessions).not.toHaveBeenCalled();
    expect(mocked.getCharacter).not.toHaveBeenCalled();
  });
});

describe('FE-1 迟到响应守卫(切角色不丢新选择)', () => {
  it('切角色 c1→c2:c1 的会话列表迟到到达不覆盖 c2', async () => {
    const late = deferred<Array<{ id: string; title: string }>>();
    mocked.listSessions.mockImplementation((cid: string) =>
      cid === 'c1' ? late.promise : Promise.resolve([{ id: 's2', title: 'c2 会话' }]),
    );
    const character = useCharacterStore();

    const p1 = character.selectCharacter('c1');
    await flush(); // 让 c1 的加载推进到 listSessions('c1') 挂起
    await character.selectCharacter('c2'); // 切走并完成 c2 的加载
    const chat = useChatStore();
    expect(chat.currentSessionId).toBe('s2');
    expect(chat.sessions.map((s) => s.id)).toEqual(['s2']);

    late.resolve([{ id: 's1', title: 'c1 会话' }]); // c1 的旧响应迟到
    await p1;

    expect(character.currentCharacterId).toBe('c2');
    expect(chat.sessions.map((s) => s.id), '迟到会话列表不得覆盖新角色').toEqual(['s2']);
    expect(chat.currentSessionId, '迟到加载不得改写当前会话').toBe('s2');
    expect(readLastSessionId('c2'), '记忆不得被旧角色改写').toBe('s2');
  });

  it('切角色 c1→c2:c1 的初始变量迟到到达不污染 c2', async () => {
    const late = deferred<Record<string, string>>();
    mocked.fetchInitVars.mockImplementation((cid: string) => (cid === 'c1' ? late.promise : Promise.resolve({})));
    const character = useCharacterStore();

    const p1 = character.selectCharacter('c1');
    await character.selectCharacter('c2');
    late.resolve({ '[InitVar]旧角色变量': 'x' }); // c1 的旧响应迟到
    await p1;

    expect(useChatStore().initVarEntries, '迟到初始变量不得覆盖新角色').toEqual({});
  });

  it('正常路径:selectCharacter 仍恢复该角色上次会话(守卫不误伤)', async () => {
    writeLastSessionId('c2', 's9');
    const character = useCharacterStore();
    await character.loadCharacters(); // 无角色记忆 → 落在 c1
    expect(character.currentCharacterId).toBe('c1');

    await character.selectCharacter('c2');
    expect(useChatStore().currentSessionId).toBe('s9');
    expect(mocked.fetchHistory).toHaveBeenCalledWith('s9');
    expect(readLastSessionId('c2')).toBe('s9');
  });
});

describe('全局正则库纳入授权哈希(IMPHUB ⑥ 缓存键闸门)', () => {
  const globalScript = {
    id: 'g1',
    script_name: '全局替换',
    find_regex: 'A',
    replace_string: 'B',
    markdown_only: false,
    enabled: true,
  };

  it('全局库变化 → currentScriptHash 变化(缓存键必须覆盖全局库)', async () => {
    const character = useCharacterStore();
    const regexStore = useRegexScriptsStore();
    await character.selectCharacter('c1');
    const without = character.currentScriptHash;
    expect(without).toMatch(/^[a-f0-9]{64}$/);

    // 全局库出现一条脚本(预置为已加载,免网络)→ 同一角色哈希必须不同
    regexStore.regexScripts = [globalScript];
    await character.selectCharacter('c1');
    expect(character.currentScriptHash, '全局库变化必须使缓存键失效').not.toBe(without);

    // 全局库清空 → 回到无全局的哈希(顺序与可逆性同时锁定)
    regexStore.regexScripts = [];
    await character.selectCharacter('c1');
    expect(character.currentScriptHash).toBe(without);
  });

  it('ensure 幂等:已加载后选角不再拉取;首次失败不置 loaded,下次可重试', async () => {
    const character = useCharacterStore();
    await character.selectCharacter('c1');
    const calls = mocked.getRegexScripts.mock.calls.length;
    await character.selectCharacter('c2');
    expect(mocked.getRegexScripts.mock.calls.length, '已加载后不应重复拉取').toBe(calls);

    // 失败路径:重新开局,首次拒绝 → 不置 loaded;第二次成功 → 置位且只成功那次合并生效
    setActivePinia(createPinia());
    const c2 = useCharacterStore();
    mocked.getRegexScripts.mockRejectedValueOnce(new Error('网络失败'));
    await c2.selectCharacter('c1');
    expect(useRegexScriptsStore().regexScriptsLoaded).toBe(false);
    await c2.selectCharacter('c2');
    expect(useRegexScriptsStore().regexScriptsLoaded).toBe(true);
  });

  it('P0-3:快切角色 c1→c2 时 c1 迟到的正则加载不会清空 c2 已就位的会话与消息', async () => {
    const lateRegex = deferred<unknown[]>();
    mocked.getRegexScripts.mockReturnValueOnce(lateRegex.promise);
    mocked.fetchHistory.mockResolvedValue([{ id: 101, role: 'assistant', content: 'c2 开场白', extra: {} }]);

    const character = useCharacterStore();
    const regexStore = useRegexScriptsStore();
    const chat = useChatStore();

    // 发起 c1 选角（挂起在 ensureRegexScriptsLoaded）
    const p1 = character.selectCharacter('c1');
    // 立刻切到 c2（标记全局正则已就位让 c2 率先完成全部加载）
    regexStore.regexScriptsLoaded = true;
    await character.selectCharacter('c2');
    expect(character.currentCharacterId).toBe('c2');
    expect(chat.currentSessionId).toBe('s8');
    expect(chat.messages.map((m) => m.content)).toEqual(['c2 开场白']);

    // c1 挂起的正则加载迟到完成：不得把 c2 的会话与消息抹白
    lateRegex.resolve([]);
    await p1;
    await flush();

    expect(character.currentCharacterId).toBe('c2');
    expect(chat.currentSessionId).toBe('s8');
    expect(chat.sessions.length).toBeGreaterThan(0);
    expect(chat.messages.map((m) => m.content)).toEqual(['c2 开场白']);
  });

  it('P1-3:authorizeCharacterScripts 后端授权同步失败时不写本地授权并弹错误 toast', async () => {
    mocked.getCharacter.mockResolvedValueOnce(CHAR_1);
    const { resetFeedbackState, useFeedbackState } = await import('../composables/useFeedback');
    resetFeedbackState();
    mocked.getScriptAuthorization.mockRejectedValueOnce(new Error('后端拒绝'));
    const character = useCharacterStore();
    character.characters = [
      { id: 'c1', name: 'c1.png', chara_name: '小春', description: '', file_path: 'c1.png', avatar_path: null, created_at: '' },
    ];
    character.currentCharacterId = 'c1';

    await character.authorizeCurrentCharacterScripts();
    expect(character.scriptAuthorizations.some((g) => g.characterId === 'c1')).toBe(false);
    expect(useFeedbackState().toasts.value.some((t) => t.variant === 'error' && t.message.includes('后端拒绝'))).toBe(true);
    resetFeedbackState();
  });
});

it('删卡时一并清理未打开过的会话草稿，保留其他角色的草稿', async () => {
  const drafts = useComposerDraftsStore();
  drafts.setChatText(drafts.chatDraft('c1', 's1'), '保留');
  drafts.setChatText(drafts.chatDraft('c2', 's9'), '删除');
  setActivePinia(createPinia());
  mocked.listCharacters.mockResolvedValue([CHAR_1]);
  await useCharacterStore().deleteCharacter('c2');
  const restored = useComposerDraftsStore();
  expect(restored.chatDraft('c2', 's9').text).toBe('');
  expect(restored.chatDraft('c1', 's1').text).toBe('保留');
});

describe('角色脚本授权只在确认版本与回执均有效时开放', () => {
  function setup() {
    const character = useCharacterStore();
    character.currentCharacterId = 'c1';
    mocked.getCharacter.mockResolvedValueOnce(CHAR_1);
    return character;
  }

  it('服务端确认前脚本始终不可执行，确认后才写本地授权', async () => {
    const character = setup();
    const pending = deferred<void>();
    mocked.getScriptAuthorization.mockResolvedValueOnce({ current_hash: 'server', authorized: false, script_authorization_generation: '' });
    mocked.grantScriptAuthorization.mockReturnValueOnce(pending.promise);
    const request = character.authorizeCurrentCharacterScripts();
    await vi.waitFor(() => expect(mocked.grantScriptAuthorization).toHaveBeenCalledOnce());
    expect(character.currentScriptAuthorized).toBe(false);
    expect(character.scriptAuthorizations).toHaveLength(0);
    pending.resolve();
    await request;
    expect(character.currentScriptAuthorized).toBe(true);
    expect(character.scriptAuthorizations).toHaveLength(1);
  });

  it('后端不执行卡片脚本时，空指纹仍允许用户明确开启纯前端脚本', async () => {
    const character = setup();
    mocked.getScriptAuthorization.mockResolvedValueOnce({ current_hash: '', authorized: false, script_authorization_generation: '' });
    await character.authorizeCurrentCharacterScripts();
    expect(mocked.grantScriptAuthorization).not.toHaveBeenCalled();
    expect(character.currentScriptAuthorized).toBe(true);
  });

  it('详情加载失败不以空脚本代签，获取完整详情后可以重试', async () => {
    const character = useCharacterStore();
    character.currentCharacterId = 'c1';
    await character.authorizeCurrentCharacterScripts();
    expect(character.currentScriptAuthorized).toBe(false);
    expect(mocked.getScriptAuthorization).not.toHaveBeenCalled();
    mocked.getCharacter.mockResolvedValueOnce(CHAR_1);
    await character.authorizeCurrentCharacterScripts();
    expect(character.currentScriptAuthorized).toBe(true);
  });

  it.each(['切角色再返回', '切会话再返回', '脚本变化', '主动撤销'])('%s 时丢弃迟到的授权状态，不提交旧版本', async action => {
    const character = setup();
    const pending = deferred<{ current_hash: string }>();
    mocked.getScriptAuthorization.mockReturnValueOnce(pending.promise);
    const request = character.authorizeCurrentCharacterScripts();
    await vi.waitFor(() => expect(mocked.getScriptAuthorization).toHaveBeenCalledOnce());
    if (action === '切角色再返回') {
      await character.selectCharacter('c2');
      await character.selectCharacter('c1');
    } else if (action === '切会话再返回') {
      useChatStore().chatRevision += 2;
    } else if (action === '脚本变化') character.currentScriptHash = 'other';
    else character.revokeCharacterScripts('c1');
    pending.resolve({ current_hash: 'server' });
    await request;
    expect(mocked.grantScriptAuthorization).not.toHaveBeenCalled();
    expect(character.scriptAuthorizations).toHaveLength(0);
  });

  it('授权提交后、回执前切换角色，不在原角色留下刚写入的后台授权', async () => {
    const character = setup();
    const pending = deferred<void>();
    mocked.getScriptAuthorization.mockResolvedValueOnce({ current_hash: 'server', authorized: false, script_authorization_generation: '' });
    mocked.grantScriptAuthorization.mockReturnValueOnce(pending.promise);
    const request = character.authorizeCurrentCharacterScripts();
    await vi.waitFor(() => expect(mocked.grantScriptAuthorization).toHaveBeenCalledOnce());
    character.currentCharacterId = 'c2';
    pending.resolve();
    await request;
    expect(mocked.revokeScriptAuthorization).toHaveBeenCalledWith('c1', '');
    expect(character.scriptAuthorizations).toHaveLength(0);
  });
});

it('重新选卡的详情尚未核对时，历史正则授权不能提前开放脚本', async () => {
  const character = useCharacterStore();
  character.currentCharacterId = 'c1';
  mocked.getCharacter.mockResolvedValueOnce(CHAR_1);
  await character.authorizeCurrentCharacterScripts();
  expect(character.currentScriptAuthorized).toBe(true);
  setActivePinia(createPinia());
  const reloaded = useCharacterStore();
  const pending = deferred<typeof CHAR_1>();
  mocked.getCharacter.mockReturnValueOnce(pending.promise);
  const selecting = reloaded.selectCharacter('c1');
  await vi.waitFor(() => expect(mocked.getCharacter).toHaveBeenCalledTimes(2));
  expect(reloaded.currentScriptAuthorized).toBe(false);
  pending.resolve(CHAR_1);
  await selecting;
  await vi.waitFor(() => expect(reloaded.currentScriptAuthorized).toBe(true));
});

describe('相同库和脚本下的重建角色授权', () => {
  const first = { ...CHAR_1, script_authorization_generation: '00000000-1111-4000-8000-000000000001' };
  const second = { ...CHAR_1, script_authorization_generation: '00000000-1111-4000-8000-000000000002' };

  async function grant(detail: typeof CHAR_1) {
    const character = useCharacterStore();
    mocked.getCharacter.mockResolvedValueOnce(detail);
    await character.selectCharacter(detail.id);
    await character.authorizeCurrentCharacterScripts();
    expect(character.currentScriptAuthorized).toBe(true);
    return character;
  }

  it('全库还原后同编号同内容需重新确认，新的纯前端授权仅在同代次重启后有效', async () => {
    const original = await grant(CHAR_1);
    const hash = original.currentScriptHash;
    for (const [detail, active] of [[first, false], [first, true], [second, false]] as const) {
      setActivePinia(createPinia());
      const character = useCharacterStore();
      mocked.getCharacter.mockResolvedValueOnce(detail);
      await character.selectCharacter('c1');
      expect(character.currentScriptHash).toBe(hash);
      expect(character.currentScriptAuthorized).toBe(active);
      expect(character.isCharacterScriptAuthorized('c1', hash)).toBe(active);
      if (!active) {
        expect(character.scriptAuthorizations).toHaveLength(0);
        mocked.getScriptAuthorization.mockResolvedValueOnce({
          current_hash: '', authorized: false, script_authorization_generation: detail.script_authorization_generation,
        });
        await character.authorizeCurrentCharacterScripts();
        expect(character.currentScriptAuthorized).toBe(true);
      }
    }
    expect(mocked.grantScriptAuthorization).not.toHaveBeenCalled();
  });

  it.each(['', 'server'])('读取状态时已换代，不将旧确认用于新卡，服务端版本为 %s', async current_hash => {
    const character = useCharacterStore();
    character.currentCharacterId = 'c1';
    mocked.getCharacter.mockResolvedValueOnce(CHAR_1).mockResolvedValueOnce(first);
    mocked.getScriptAuthorization.mockResolvedValueOnce({
      current_hash, authorized: false, script_authorization_generation: first.script_authorization_generation,
    });
    await character.authorizeCurrentCharacterScripts();
    expect(mocked.grantScriptAuthorization).not.toHaveBeenCalled();
    expect(character.currentScriptAuthorized).toBe(false);
    expect(character.scriptAuthorizations).toHaveLength(0);
    expect(mocked.getCharacter).toHaveBeenCalledTimes(2);
  });

  it('授权提交后对象被更换，补偿性撤销只作用于旧代次', async () => {
    const character = useCharacterStore();
    character.currentCharacterId = 'c1';
    mocked.getCharacter.mockResolvedValueOnce(first).mockResolvedValueOnce(second);
    mocked.getScriptAuthorization.mockResolvedValueOnce({
      current_hash: 'server', authorized: false, script_authorization_generation: first.script_authorization_generation,
    });
    const pending = deferred<void>();
    mocked.grantScriptAuthorization.mockReturnValueOnce(pending.promise);
    const granting = character.authorizeCurrentCharacterScripts();
    await vi.waitFor(() => expect(mocked.grantScriptAuthorization).toHaveBeenCalledOnce());
    await character.resetImportedScriptAuthorizations(['c1']);
    pending.resolve();
    await granting;
    expect(mocked.grantScriptAuthorization).toHaveBeenCalledWith('c1', 'server', first.script_authorization_generation);
    expect(mocked.revokeScriptAuthorization).toHaveBeenCalledWith('c1', first.script_authorization_generation);
    expect(character.currentScriptAuthorized).toBe(false);
  });

  it('提交时服务拒绝旧代次，重读新详情后须重新确认授权', async () => {
    const character = useCharacterStore();
    character.currentCharacterId = 'c1';
    mocked.getCharacter.mockResolvedValueOnce(first).mockResolvedValueOnce(second);
    mocked.getScriptAuthorization.mockResolvedValueOnce({
      current_hash: 'server', authorized: false, script_authorization_generation: first.script_authorization_generation,
    });
    mocked.grantScriptAuthorization.mockRejectedValueOnce(Object.assign(new Error('版本已变化'), { status: 409 }));
    await character.authorizeCurrentCharacterScripts();
    expect(mocked.getCharacter).toHaveBeenCalledTimes(2);
    expect(character.currentScriptAuthorized).toBe(false);
    expect(character.scriptAuthorizations).toHaveLength(0);
    expect(mocked.revokeScriptAuthorization).not.toHaveBeenCalled();
  });

  it('报告仅撤销被更换的角色，空回执不更改未替换的授权', async () => {
    await grant(CHAR_2);
    const character = await grant(CHAR_1);
    await character.resetImportedScriptAuthorizations([]);
    expect(character.scriptAuthorizations).toHaveLength(2);
    expect(character.currentScriptAuthorized).toBe(true);
    const pending = deferred<typeof first>();
    mocked.getCharacter.mockReturnValueOnce(pending.promise);
    const reset = character.resetImportedScriptAuthorizations(['c1', 'c1']);
    expect(character.currentScriptAuthorized).toBe(false);
    expect(character.isCharacterScriptAuthorized('c1', character.currentScriptHash)).toBe(false);
    expect(character.scriptAuthorizations.map(row => row.characterId)).toEqual(['c2']);
    expect(character.importedScriptCheckPending).toBe(false);
    pending.resolve(first);
    await reset;
    expect(character.currentScriptAuthorized).toBe(false);
    await character.selectCharacter('c2');
    expect(character.currentScriptAuthorized).toBe(true);
    expect(mocked.revokeScriptAuthorization).not.toHaveBeenCalled();
  });

  it('报告缺失时重读详情，只撤销核对出代次不符的非当前角色', async () => {
    await grant(CHAR_1);
    const character = await grant(CHAR_2);
    const pending = deferred<typeof CHAR_2>();
    mocked.getCharacter.mockImplementationOnce((id: string) => id === 'c2' ? pending.promise : Promise.resolve(first));
    mocked.getCharacter.mockImplementationOnce((id: string) => id === 'c2' ? pending.promise : Promise.resolve(first));
    const reset = character.resetImportedScriptAuthorizations();
    expect(character.currentScriptAuthorized).toBe(false);
    pending.resolve(CHAR_2);
    await reset;
    expect(character.currentScriptAuthorized).toBe(true);
    expect(character.scriptAuthorizations.map(row => row.characterId)).toEqual(['c2']);
    await character.selectCharacter('c1');
    expect(character.currentScriptAuthorized).toBe(false);
  });

  it.each([null, false, undefined, 'invalid'])('核对失败或回执代次 %s 无效时保留原授权并暂停执行，刷新原卡后恢复', async generation => {
    const character = await grant(CHAR_1);
    if (generation === false) mocked.getCharacter.mockRejectedValueOnce(new Error('离线'));
    else mocked.getCharacter.mockResolvedValueOnce({ ...CHAR_1, script_authorization_generation: generation });
    await character.resetImportedScriptAuthorizations();
    expect(character.currentScriptAuthorized).toBe(false);
    expect(character.scriptAuthorizations).toHaveLength(1);
    expect(character.importedScriptCheckPending).toBe(true);
    character.currentCharacterId = 'c2';
    expect(character.importedScriptCheckPending).toBe(false);
    character.currentCharacterId = 'c1';
    mocked.getCharacter.mockResolvedValueOnce(CHAR_1);
    await character.refreshCharacterScripts('c1');
    expect(character.currentScriptAuthorized).toBe(true);
    expect(character.importedScriptCheckPending).toBe(false);
  });

  it('对旧对象的授权请求和详情返回晚于覆盖导入时均不得放行新对象', async () => {
    const character = useCharacterStore();
    const pending = deferred<typeof CHAR_1>();
    mocked.getCharacter.mockReturnValueOnce(pending.promise);
    character.currentCharacterId = 'c1';
    const authorization = character.authorizeCurrentCharacterScripts();
    await vi.waitFor(() => expect(mocked.getCharacter).toHaveBeenCalledOnce());
    mocked.getCharacter.mockResolvedValueOnce(first);
    await character.resetImportedScriptAuthorizations(['c1']);
    pending.resolve(CHAR_1);
    await authorization;
    expect(mocked.getScriptAuthorization).not.toHaveBeenCalled();
    expect(character.currentScriptAuthorized).toBe(false);
    expect(character.scriptAuthorizations).toHaveLength(0);
  });
});

describe('角色列表与保存回执', () => {
  it('用后端清洗过的标签更新本地列表，允许清空', async () => {
    const store = useCharacterStore();
    mocked.listCharacters.mockResolvedValueOnce([{ ...CHAR_1, tags: ['旧'] }]);
    await store.loadCharacters(false);
    mocked.updateCharacter.mockResolvedValueOnce({ ...CHAR_1, tags: ['新'] });
    await store.updateCharacterPrompt('c1', { tags: ['  新 ', '新'] });
    expect(store.characters[0].tags).toEqual(['新']);
    mocked.updateCharacter.mockResolvedValueOnce({ ...CHAR_1, tags: [] });
    await store.updateCharacterPrompt('c1', { tags: [] });
    expect(store.characters[0].tags).toEqual([]);
  });
  it('错误回执不得污染原角色', async () => {
    const store = useCharacterStore();
    mocked.listCharacters.mockResolvedValueOnce([{ ...CHAR_1, tags: ['旧'] }]);
    await store.loadCharacters(false);
    mocked.updateCharacter.mockResolvedValueOnce({ ...CHAR_2, tags: ['另一个角色'] });
    await expect(store.updateCharacterPrompt('c1', { tags: ['新'] })).rejects.toThrow();
    expect(store.characters[0]).toMatchObject({ id: 'c1', chara_name: CHAR_1.chara_name, tags: ['旧'] });
  });
  it('同一角色重复保存不并发，失败后可再次保存', async () => {
    const store = useCharacterStore();
    const task = deferred<unknown>();
    mocked.updateCharacter.mockReturnValueOnce(task.promise);
    const first = store.updateCharacterPrompt('c1', { tags: ['一'] });
    await expect(store.updateCharacterPrompt('c1', { tags: ['二'] })).rejects.toThrow();
    expect(mocked.updateCharacter).toHaveBeenCalledTimes(1);
    task.resolve(CHAR_2);
    await expect(first).rejects.toThrow();
    mocked.updateCharacter.mockResolvedValueOnce({ ...CHAR_1, tags: ['三'] });
    await store.updateCharacterPrompt('c1', { tags: ['三'] });
  });
});

describe('导入和删除角色时保持用户最后选择的位置', () => {
  const imported = { ...CHAR_1, id: 'c3', chara_name: '新旅人' };
  const card = () => new File(['{}'], 'card.json', { type: 'application/json' });

  it.each(['切换角色','切换会话','切走又切回'])('上传期间%s，完成后只刷新书架', async choice => {
    const character = useCharacterStore();
    const chat = useChatStore();
    await character.loadCharacters();
    await character.selectCharacter('c2');
    const hold = deferred<typeof imported>();
    mocked.uploadCharacter.mockReturnValueOnce(hold.promise);
    const job = character.uploadCharacter(card());
    if (choice === '切换角色') await character.selectCharacter('c1');
    else {
      await chat.switchSession('s9');
      if (choice === '切走又切回') await chat.switchSession('s8');
    }
    const target = [character.currentCharacterId, chat.currentSessionId, chat.chatRevision];
    mocked.listCharacters.mockResolvedValueOnce([imported, CHAR_1, CHAR_2]);
    hold.resolve(imported);
    expect((await job).id).toBe(imported.id);
    expect(character.characters[0].id).toBe(imported.id);
    expect([character.currentCharacterId, chat.currentSessionId, chat.chatRevision]).toEqual(target);
  });

  it('上传完成但书架正在刷新时切换角色，迟到的列表也不能抢回', async () => {
    const character = useCharacterStore();
    await character.loadCharacters();
    const hold = deferred<Array<typeof CHAR_1>>();
    mocked.uploadCharacter.mockResolvedValueOnce(imported);
    mocked.listCharacters.mockReturnValueOnce(hold.promise);
    const job = character.uploadCharacter(card());
    await flush();
    await character.selectCharacter('c2');
    hold.resolve([imported, CHAR_1, CHAR_2]);
    await job;
    expect(character.currentCharacterId).toBe('c2');
    expect(useChatStore().currentSessionId).toBe('s8');
  });

  it('上传成功但刷新失败时保留原会话，重试只读书架，不重复上传', async () => {
    const character = useCharacterStore();
    await character.loadCharacters();
    mocked.uploadCharacter.mockResolvedValueOnce(imported);
    mocked.listCharacters.mockRejectedValueOnce(new Error('读取失败'));
    expect((await character.uploadCharacter(card())).id).toBe('c3');
    expect(character.currentCharacterId).toBe('c1');
    expect(useChatStore().currentSessionId).toBe('s1');
    expect(useUiPrefsStore().dataLoadError).toBeTruthy();
    mocked.listCharacters.mockResolvedValueOnce([imported, CHAR_1, CHAR_2]);
    await character.retryDataLoad();
    expect(mocked.uploadCharacter).toHaveBeenCalledOnce();
    expect(character.characters[0].id).toBe('c3');
  });

  it('目标不变且书架包含新卡时正常打开', async () => {
    const character = useCharacterStore();
    await character.loadCharacters();
    mocked.uploadCharacter.mockResolvedValueOnce(imported);
    mocked.listCharacters.mockResolvedValueOnce([imported, CHAR_1, CHAR_2]);
    await character.uploadCharacter(card());
    expect(character.currentCharacterId).toBe('c3');
  });

  it('并行导入按发起顺序决定要打开的角色，先完成的老请求也不抢焦点', async () => {
    const character = useCharacterStore();
    await character.loadCharacters();
    const last = deferred<typeof imported>();
    mocked.uploadCharacter.mockResolvedValueOnce(imported).mockReturnValueOnce(last.promise);
    mocked.listCharacters.mockResolvedValueOnce([imported, CHAR_1, CHAR_2]);
    const older = character.uploadCharacter(card());
    const newer = character.uploadCharacter(card());
    await older;
    const intermediate = character.currentCharacterId;
    const next = { ...imported, id: 'c4' };
    mocked.listCharacters.mockResolvedValueOnce([next, imported, CHAR_1, CHAR_2]);
    last.resolve(next);
    await newer;
    expect(intermediate).toBe('c1');
    expect(character.currentCharacterId).toBe('c4');
  });

  it('已删除角色即使书架刷新失败也不能继续读旧会话或输入', async () => {
    const character = useCharacterStore();
    const chat = useChatStore();
    await character.loadCharacters();
    mocked.listCharacters.mockRejectedValueOnce(new Error('读取失败'));
    await character.deleteCharacter('c1');
    expect(character.currentCharacterId).toBeNull();
    expect(character.characters.map(c => c.id)).toEqual(['c2']);
    expect(chat.currentSessionId).toBeNull();
    expect(chat.sessions).toEqual([]);
    expect(useUiPrefsStore().dataLoadError).toBeTruthy();
  });
});
