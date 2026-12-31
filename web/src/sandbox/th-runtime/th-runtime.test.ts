// @vitest-environment node
import vm from 'node:vm';
import { describe, expect, it, vi } from 'vitest';
import {
  buildEcosystemRuntimeJs,
  buildUnifiedCompatScript,
  IFRAME_EVENTS,
  TAVERN_EVENTS,
  type TavernRuntimeSnapshot,
} from './index';

function makeSnapshot(overrides: Partial<TavernRuntimeSnapshot> = {}): TavernRuntimeSnapshot {
  return {
    version: '1.13.0',
    sessionId: 'sess-1',
    characterId: 'char-1',
    characterName: '爱丽丝',
    charAvatarPath: '/api/avatars/alice.png',
    userName: '旅人',
    userAvatarPath: '/api/avatars/user.png',
    generating: false,
    currentMessageId: 1,
    lastMessageId: 2,
    iframeName: 'TH-message--1--0',
    scriptId: 'script-alpha',
    messages: [
      {
        message_id: 0,
        name: '爱丽丝',
        role: 'assistant',
        is_hidden: false,
        message: '开场白 B',
        data: { floor: 0, shared: 'from-msg-0' },
        extra: { tag: 'intro' },
        swipe_id: 1,
        swipes: ['开场白 A', '开场白 B'],
        swipes_data: [{ floor: 0, v: 'A' }, { floor: 0, shared: 'from-msg-0' }],
        swipes_info: [{ info: 'A' }, { tag: 'intro' }],
      },
      {
        message_id: 1,
        name: '旅人',
        role: 'user',
        is_hidden: false,
        message: '你好！',
        data: { msgKey: 'from-msg-1' },
        extra: {},
        swipe_id: 0,
        swipes: ['你好！'],
        swipes_data: [{ msgKey: 'from-msg-1' }],
        swipes_info: [{}],
      },
      {
        message_id: 2,
        name: 'system',
        role: 'system',
        is_hidden: true,
        message: '隐藏系统提示',
        data: { hiddenKey: true },
        extra: {},
        swipe_id: 0,
        swipes: ['隐藏系统提示'],
        swipes_data: [{ hiddenKey: true }],
        swipes_info: [{}],
      },
    ],
    variables: {
      global: { gOnly: 1, overlap: 'global', nested: { g: true, keep: 'g' } },
      preset: { pOnly: 2, overlap: 'preset' },
      character: { cOnly: 3, overlap: 'character' },
      chat: { chatOnly: 4, overlap: 'chat', arr: [1, 2], nested: { keep: 'chat', delMe: 'bye' } },
      script: { 'script-alpha': { sOnly: 5, overlap: 'script' } },
      extension: { 'my-ext': { extFlag: true } },
    },
    mvu: {
      stat_data: { hp: [100, '初始'], gold: 50 },
      display_data: { hp: 100, gold: 50 },
    },
    worldbooks: {
      all: ['全局书', '主世界书', '附加书'],
      global: ['全局书'],
      char: { primary: '主世界书', additional: ['附加书'] },
      chat: '聊天书',
    },
    characters: [{ id: 'char-1', name: '爱丽丝' }],
    chatMetadata: { topic: 'adventure' },
    ...overrides,
  };
}

function bootRuntime(
  snapshot: TavernRuntimeSnapshot = makeSnapshot(),
  opts: { mode?: 'sandbox' | 'resource-frame' | 'render-frame'; rpcMock?: (op: string, ...args: unknown[]) => Promise<unknown> } = {},
) {
  const posted: Array<Record<string, unknown>> = [];
  const toastrErrors: Array<unknown[]> = [];
  const script = buildUnifiedCompatScript({
    mode: opts.mode ?? 'resource-frame',
    channel: 'test-channel',
    nonce: 'nonce-test',
    snapshot,
    installDomViewport: false,
  });

  const ctx: Record<string, unknown> = {
    parent: {
      postMessage: (msg: Record<string, unknown>) => posted.push(msg),
    },
    toastr: {
      error: (...args: unknown[]) => toastrErrors.push(args),
      info: vi.fn(),
      success: vi.fn(),
      warning: vi.fn(),
    },
    console,
    Promise,
    Object,
    Array,
    Map,
    Set,
    Proxy,
    Reflect,
    Error,
    JSON,
    RegExp,
    Number,
    String,
    Boolean,
    Math,
    Date,
    parseInt,
    parseFloat,
    isNaN,
    isFinite,
    setTimeout,
    clearTimeout,
    structuredClone,
    crypto: globalThis.crypto,
    addEventListener: () => {},
    location: { reload: vi.fn() },
  };
  if (opts.rpcMock) {
    ctx.__kdSandboxRpc = opts.rpcMock;
  }
  ctx.window = ctx;
  ctx.globalThis = ctx;
  vm.createContext(ctx);
  new vm.Script(script).runInContext(ctx);
  return { ctx, posted, toastrErrors };
}

describe('th-runtime 统一 JSR v4.13.0 运行时', () => {
  it('精确导出 9 个 iframe_events 与 82 个 tavern_events 常量', () => {
    expect(Object.keys(IFRAME_EVENTS)).toHaveLength(9);
    expect(Object.keys(TAVERN_EVENTS)).toHaveLength(82);
    const { ctx } = bootRuntime();
    expect(vm.runInContext('getScriptId()', ctx)).toBe('script-alpha');
    expect(vm.runInContext('TavernHelper.getScriptId()', ctx)).toBe('script-alpha');
    const ie = ctx.iframe_events as Record<string, string>;
    const te = ctx.tavern_events as Record<string, string>;
    expect(Object.keys(ie)).toHaveLength(9);
    expect(ie.MESSAGE_IFRAME_RENDER_STARTED).toBe('message_iframe_render_started');
    expect(ie.GENERATION_REQUESTED).toBe('js_generation_requested');
    expect(ie.GENERATION_ENDED).toBe('js_generation_ended');
    expect(Object.keys(te)).toHaveLength(82);
    expect(te.CHAT_CHANGED).toBe('chat_id_changed');
    expect(te.GENERATION_AFTER_COMMANDS).toBe('GENERATION_AFTER_COMMANDS');
    expect(te.CHARACTER_DELETED).toBe('characterDeleted');
    expect(te.SMOOTH_STREAM_TOKEN_RECEIVED).toBe('stream_token_received');
    expect(te.CHARACTER_MANAGEMENT_DROPDOWN).toBe('charManagementDropdown');
    expect(te.MEDIA_ATTACHMENT_DELETED).toBe('media_attachment_deleted');
  });

  it('事件总线支持变长多参、MakeFirst/MakeLast 排序、stop/remove/clear 与跨帧桥接防回声', async () => {
    const { ctx, posted } = bootRuntime();
    const order: string[] = [];
    const received: unknown[][] = [];
    const on = ctx.eventOn as (ev: string, fn: (...a: unknown[]) => void) => { stop: () => void };
    const makeFirst = ctx.eventMakeFirst as (ev: string, fn: (...a: unknown[]) => void) => { stop: () => void };
    const makeLast = ctx.eventMakeLast as (ev: string, fn: (...a: unknown[]) => void) => { stop: () => void };
    const once = ctx.eventOnce as (ev: string, fn: (...a: unknown[]) => void) => { stop: () => void };
    const emit = ctx.eventEmit as (ev: string, ...a: unknown[]) => Promise<void>;
    const clearListener = ctx.eventClearListener as (fn: (...a: unknown[]) => void) => void;

    const fnB = (...args: unknown[]) => { order.push('B'); received.push(args); };
    const fnA = () => { order.push('A'); };
    const fnC = () => { order.push('C'); };
    const fnOnce = () => { order.push('ONCE'); };

    on('multi_ev', fnB);
    makeFirst('multi_ev', fnA);
    makeLast('multi_ev', fnC);
    once('multi_ev', fnOnce);

    await emit('multi_ev', 1, 'two', { three: 3 });
    expect(order).toEqual(['A', 'B', 'C', 'ONCE']);
    expect(received[0]).toEqual([1, 'two', { three: 3 }]);
    // 上行 cross-event 已发送给宿主
    expect(posted.some((m) => m.type === 'cross-event' && m.name === 'multi_ev' && Array.isArray(m.args) && m.args.length === 3)).toBe(true);

    // 二次触发时 once 不再运行；clearListener 后 fnB 也不再运行
    order.length = 0;
    posted.length = 0;
    clearListener(fnB);
    // 宿主下推 __kdOnHostCrossEvent 只在本地派发，绝不回声上报 cross-event
    await (ctx.__kdOnHostCrossEvent as (name: string, args: unknown[]) => Promise<void>)('multi_ev', ['host']);
    expect(order).toEqual(['A', 'C']);
    expect(posted.filter((m) => m.type === 'cross-event')).toHaveLength(0);
  });

  it('7 作用域同步变量 API：get/getAll/replace/updateVariablesWith(同步与异步)/insertOrAssign/insertVariables/deleteVariable', async () => {
    const { ctx } = bootRuntime();
    const getVars = ctx.getVariables as (opt?: Record<string, unknown>) => Record<string, unknown>;
    const getAll = ctx.getAllVariables as () => Record<string, unknown>;
    const replaceVars = ctx.replaceVariables as (v: Record<string, unknown>, opt?: Record<string, unknown>) => void;
    const updateWith = ctx.updateVariablesWith as (
      fn: (v: Record<string, unknown>) => Record<string, unknown> | Promise<Record<string, unknown>>,
      opt?: Record<string, unknown>,
    ) => Record<string, unknown> | Promise<Record<string, unknown>>;
    const insertOrAssign = ctx.insertOrAssignVariables as (v: Record<string, unknown>, opt?: Record<string, unknown>) => Record<string, unknown>;
    const insertVars = ctx.insertVariables as (v: Record<string, unknown>, opt?: Record<string, unknown>) => Record<string, unknown>;
    const delVar = ctx.deleteVariable as (path: string, opt?: Record<string, unknown>) => { variables: Record<string, unknown>; delete_occurred: boolean };

    // 7 作用域同步读取
    expect(getVars({ type: 'global' }).gOnly).toBe(1);
    expect(getVars({ type: 'preset' }).pOnly).toBe(2);
    expect(getVars({ type: 'character' }).cOnly).toBe(3);
    expect(getVars({ type: 'chat' }).chatOnly).toBe(4);
    expect(getVars({ type: 'message', message_id: 0 }).shared).toBe('from-msg-0');
    expect(getVars({ type: 'message', message_id: 'latest' }).msgKey).toBe('from-msg-1'); // 跳过隐藏系统消息
    expect(getVars({ type: 'script', script_id: 'script-alpha' }).sOnly).toBe(5);
    expect(getVars({ type: 'extension', extension_id: 'my-ext' }).extFlag).toBe(true);

    // getAllVariables 合并顺序 global < preset < character < chat < message < script
    const all = getAll();
    expect(all.gOnly).toBe(1);
    expect(all.pOnly).toBe(2);
    expect(all.cOnly).toBe(3);
    expect(all.chatOnly).toBe(4);
    expect(all.msgKey).toBe('from-msg-1');
    expect(all.sOnly).toBe(5);
    expect(all.overlap).toBe('script');

    // insertOrAssignVariables 数组替换语义 + 深合并
    const assigned = insertOrAssign({ arr: [9], nested: { added: 1 } }, { type: 'chat' });
    expect(assigned.arr).toEqual([9]);
    expect(assigned.nested).toEqual({ keep: 'chat', delMe: 'bye', added: 1 });

    // insertVariables 非覆盖合并（已有键必须胜出）
    const inserted = insertVars({ arr: [100], nested: { keep: 'SHOULD_NOT_WIN', fresh: 'ok' } }, { type: 'chat' });
    expect(inserted.arr).toEqual([9]);
    expect((inserted.nested as Record<string, unknown>).keep).toBe('chat');
    expect((inserted.nested as Record<string, unknown>).fresh).toBe('ok');

    // deleteVariable 点路径删除 + delete_occurred 准确反馈
    const d1 = delVar('nested.delMe', { type: 'chat' });
    expect(d1.delete_occurred).toBe(true);
    expect((d1.variables.nested as Record<string, unknown>).delMe).toBeUndefined();
    const d2 = delVar('nested.notExist', { type: 'chat' });
    expect(d2.delete_occurred).toBe(false);

    // updateVariablesWith 同步 updater 返回同步普通对象（非 Promise）
    const syncRet = updateWith((v) => ({ ...v, count: 42 }), { type: 'preset' });
    expect(typeof (syncRet as Promise<unknown>).then).toBe('undefined');
    expect((syncRet as Record<string, unknown>).count).toBe(42);

    // updateVariablesWith 异步 updater 返回 Promise
    const asyncRet = updateWith(async (v) => ({ ...v, asyncVal: 'done' }), { type: 'preset' });
    expect(typeof (asyncRet as Promise<unknown>).then).toBe('function');
    const resolved = await asyncRet;
    expect(resolved.asyncVal).toBe('done');

    // replaceVariables 同步覆盖
    replaceVars({ clean: true }, { type: 'character' });
    expect(getVars({ type: 'character' })).toEqual({ clean: true });
  });

  it('同步 getChatMessages(range/swipes/role/hide_state) 与同步世界书名(getCharWorldbookNames 永不返回 null)', async () => {
    const mockEntries = [
      { uid: 7, comment: '规则', enabled: true, keys: ['剑', '/magic/i'], content: '内容', constant: false, position: 4, depth: 2, order: 50 },
    ];
    const rpcMock = vi.fn(async (op: string) => {
      if (op === 'lorebook-entries') return mockEntries;
      if (op === 'lorebook-set') return { updated: 1, entries: mockEntries };
      return null;
    });
    const { ctx } = bootRuntime(makeSnapshot(), { rpcMock });
    const getChat = ctx.getChatMessages as (range: number | string, opts?: Record<string, unknown>) => Array<Record<string, unknown>>;

    expect((ctx.getLastMessageId as () => number)()).toBe(2);
    expect((ctx.getCurrentMessageId as () => number)()).toBe(1);

    const last = getChat(-1);
    expect(last).toHaveLength(1);
    expect(last[0].message_id).toBe(2);
    expect(last[0].is_hidden).toBe(true);

    const span = getChat('0-{{lastMessageId}}', { hide_state: 'unhidden' });
    expect(span.map((m) => m.message_id)).toEqual([0, 1]);
    expect(span[0].message).toBe('开场白 B');

    const withSwipes = getChat(0, { include_swipes: true });
    expect(withSwipes[0].swipes).toEqual(['开场白 A', '开场白 B']);
    expect(withSwipes[0].swipe_id).toBe(1);
    expect(withSwipes[0].swipes_info).toHaveLength(2);
    expect(withSwipes[0].message).toBeUndefined();

    // 世界书同步读
    expect((ctx.getWorldbookNames as () => string[])()).toEqual(['全局书', '主世界书', '附加书']);
    expect((ctx.getGlobalWorldbookNames as () => string[])()).toEqual(['全局书']);
    expect((ctx.getCharWorldbookNames as () => unknown)()).toEqual({ primary: '主世界书', additional: ['附加书'] });
    expect((ctx.getChatWorldbookName as () => string | null)()).toBe('聊天书');

    // 无角色世界书时 getCharWorldbookNames 也永不返回 null
    const emptyWb = bootRuntime(makeSnapshot({ worldbooks: { all: [], global: [], char: { primary: null, additional: [] }, chat: null } }));
    expect((emptyWb.ctx.getCharWorldbookNames as () => unknown)()).toEqual({ primary: null, additional: [] });

    // V3 getWorldbook 返回标准 V3 WorldbookEntry 形态
    const v3Entries = await (ctx.getWorldbook as (name: string) => Promise<Array<Record<string, unknown>>>)('主世界书');
    expect(v3Entries).toHaveLength(1);
    expect(v3Entries[0].name).toBe('规则');
    expect((v3Entries[0].strategy as { type: string; keys: unknown[] }).type).toBe('selective');
    expect((v3Entries[0].strategy as { keys: unknown[] }).keys[1]).toBeInstanceOf(RegExp);
    expect(v3Entries[0].position).toEqual({ type: 'at_depth', role: 'system', depth: 2, order: 50 });
  });

  it('SillyTavern Proxy 直读属性、initializeGlobal/waitGlobalInitialized 真实闩锁、errorCatched 同步/异步重抛、版本与扩展探测、宏与 triggerSlash', async () => {
    const { ctx, posted, toastrErrors } = bootRuntime();
    const st = ctx.SillyTavern as Record<string, unknown>;
    expect(st.name1).toBe('旅人');
    expect(st.name2).toBe('爱丽丝');
    expect(st.characterId).toBe('char-1');
    expect(Array.isArray(st.chat)).toBe(true);
    expect((st.chat as unknown[]).length).toBe(3);
    expect((st.getContext as () => Record<string, unknown>)().name2).toBe('爱丽丝');
    expect((st.event_types as Record<string, string>).CHAT_CHANGED).toBe('chat_id_changed');

    // 版本 & 扩展探测
    expect((ctx.getTavernHelperVersion as () => string)()).toBe('4.13.0');
    expect((ctx.getFrontendVersion as () => string)()).toBe('4.13.0');
    expect((ctx.getMessageId as (n: string) => number)('TH-message--9--0')).toBe(9);
    const isExt = ctx.isInstalledExtension as (id: string) => boolean;
    expect(isExt('JS-Slash-Runner')).toBe(true);
    expect(isExt('TavernHelper')).toBe(true);
    expect(isExt('MVU')).toBe(true);
    expect(isExt('some-random-ext')).toBe(false);

    // waitGlobalInitialized 真实 Promise 闩锁
    const waitGlobal = ctx.waitGlobalInitialized as (name: string) => Promise<unknown>;
    const initGlobal = ctx.initializeGlobal as (name: string, val: unknown) => void;
    expect(await waitGlobal('Mvu')).toBe(ctx.Mvu);

    let resolvedLater = false;
    const pending = waitGlobal('MyCardLib').then((val) => {
      resolvedLater = true;
      return val;
    });
    await Promise.resolve();
    expect(resolvedLater).toBe(false);
    initGlobal('MyCardLib', { ready: 123 });
    expect(await pending).toEqual({ ready: 123 });
    expect(posted.some((m) => m.type === 'global-init' && m.name === 'MyCardLib')).toBe(true);

    // errorCatched 同步 + 异步捕获上报并重抛
    const errorCatched = ctx.errorCatched as <T extends (...a: unknown[]) => unknown>(fn: T) => T;
    const badSync = errorCatched(() => { throw new Error('sync boom'); });
    expect(() => badSync()).toThrow('sync boom');
    const badAsync = errorCatched(async () => { throw new Error('async boom'); });
    await expect(badAsync()).rejects.toThrow('async boom');
    expect(toastrErrors.length).toBe(2);

    // 宏展开与 builtin
    const sub = ctx.substitudeMacros as (t: string) => string;
    expect(sub('{{user}}->{{char}}@{{lastMessageId}}:{{getvar::hp}}/{{getglobalvar::gOnly}}/{{get_preset_variable::pOnly}}'))
      .toBe('旅人->爱丽丝@2:100/1/2');
    const builtin = (ctx.TavernHelper as { builtin: Record<string, (...a: unknown[]) => unknown> }).builtin;
    expect(String(builtin.uuidv4())).toMatch(/^[0-9a-f-]{36}$/i);
    expect(builtin.parseRegexFromString('/hello/gi')).toBeInstanceOf(RegExp);
    expect(builtin.duringGenerating()).toBe(false);
    expect(String(builtin.renderMarkdown('**bold**'))).toContain('<strong>bold</strong>');

    // sync-delta 实时同步状态
    (ctx.__kdOnHostSyncDelta as (d: Record<string, unknown>) => void)({ generating: true, userName: '新旅人' });
    expect(builtin.duringGenerating()).toBe(true);
    expect(st.name1).toBe('新旅人');

    // triggerSlash -> tavern-slash -> __kdOnSlashResult
    const slashPromise = (ctx.triggerSlashWithResult as (cmd: string) => Promise<string>)('/getvar hp');
    const slashReq = posted.find((m) => m.type === 'tavern-slash') as { id: string; command: string };
    expect(slashReq.command).toBe('/getvar hp');
    (ctx.__kdOnSlashResult as (m: Record<string, unknown>) => void)({ id: slashReq.id, ok: true, pipe: '100' });
    expect(await slashPromise).toBe('100');
  });

  it('Phase 3: th-runtime 防二次解包保留 2 项/3 项真实数组、按楼层 getMvuData/replaceMvuData(Promise)、async parseMessage(<Update>/Dr. Smith/copy/test) 与 2 参 VARIABLE_UPDATE_ENDED', async () => {
    const snap = makeSnapshot({
      mvu: {
        stat_data: {
          hp: 100,
          bag2: ['剑', '盾'],
          bag3: ['剑', '药水', '钥匙'],
        },
        display_data: { hp: '100' },
        delta_data: {},
        schema: { type: 'object', properties: {} },
        initialized_lorebooks: { 主书: [] },
        mvuUnwrapped: true,
      },
      messages: [
        {
          message_id: 0,
          name: '爱丽丝',
          role: 'assistant',
          is_hidden: false,
          message: '开场',
          swipe_id: 0,
          swipes: ['开场'],
          swipes_data: [{ stat_data: { hp: 100, floor: 0 }, display_data: {} }],
          swipes_info: [{}],
          data: { stat_data: { hp: 100, floor: 0 }, display_data: {} },
          extra: {},
        },
        {
          message_id: 1,
          name: '爱丽丝',
          role: 'assistant',
          is_hidden: false,
          message: '回合1',
          swipe_id: 0,
          swipes: ['回合1'],
          swipes_data: [{ stat_data: { hp: 80, floor: 1 }, display_data: {} }],
          swipes_info: [{}],
          data: { stat_data: { hp: 80, floor: 1 }, display_data: {} },
          extra: {},
        },
      ],
      currentMessageId: 1,
    });
    const { ctx } = bootRuntime(snap);
    const mvu = ctx.Mvu as {
      getMvuData: (opts?: Record<string, unknown>) => Record<string, unknown>;
      replaceMvuData: (data: Record<string, unknown>, opts?: Record<string, unknown>) => Promise<void>;
      parseMessage: (msg: string, oldData?: Record<string, unknown>) => Promise<Record<string, unknown> | undefined>;
      getMvuVariable: (d: Record<string, unknown>, path: string, opts?: Record<string, unknown>) => unknown;
      setMvuVariable: (d: Record<string, unknown>, path: string, v: unknown, opts?: Record<string, unknown>) => Promise<boolean>;
      getRecordFromMvuData: (d: Record<string, unknown>, path: string) => Record<string, unknown> | undefined;
      getCurrentMvuData: () => Record<string, unknown>;
      events: Record<string, string>;
      on: (ev: string, fn: (...a: unknown[]) => void) => () => void;
    };

    // 1. mvuUnwrapped=true 防止 2 字符串数组 ["剑","盾"] 被二次解包成 "剑"
    const rootData = mvu.getMvuData();
    expect((rootData.stat_data as Record<string, unknown>).bag2).toEqual(['剑', '盾']);
    expect((rootData.stat_data as Record<string, unknown>).bag3).toEqual(['剑', '药水', '钥匙']);
    expect(rootData.initialized_lorebooks).toEqual({ 主书: [] });

    // sync-delta 带 mvuUnwrapped=true 同样不二次解包
    (ctx.__kdOnHostSyncDelta as (d: Record<string, unknown>) => void)({
      mvu: {
        stat_data: { hp: 95, bag2: ['火把', '绳索'], bag3: ['剑', '药水', '钥匙'] },
        display_data: { hp: '100->95' },
        delta_data: { hp: '100->95' },
        mvuUnwrapped: true,
      },
    });
    expect((mvu.getMvuData().stat_data as Record<string, unknown>).bag2).toEqual(['火把', '绳索']);

    // 2. 按楼层读 getMvuData({ type: 'message', message_id }) & getCurrentMvuData
    expect((mvu.getMvuData({ type: 'message', message_id: 0 }).stat_data as Record<string, unknown>).floor).toBe(0);
    expect((mvu.getCurrentMvuData().stat_data as Record<string, unknown>).floor).toBe(1);

    // 3. replaceMvuData 返回 Promise + 派发 2 参 VARIABLE_UPDATE_ENDED(after, before)
    const ended: Array<[Record<string, unknown>, Record<string, unknown>]> = [];
    mvu.on(mvu.events.VARIABLE_UPDATE_ENDED, (a, b) => {
      ended.push([a as Record<string, unknown>, b as Record<string, unknown>]);
    });
    const rep = mvu.replaceMvuData({ stat_data: { hp: 70, bag2: ['火把', '绳索'] } });
    expect(rep).toBeInstanceOf(Promise);
    await rep;
    expect(ended.length).toBeGreaterThanOrEqual(1);
    const [afterM, beforeM] = ended[ended.length - 1];
    expect((afterM.stat_data as Record<string, unknown>).hp).toBe(70);
    expect((beforeM.stat_data as Record<string, unknown>).hp).toBe(95);
    expect((afterM.delta_data as Record<string, unknown>).hp).toBeTruthy();

    // 4. async parseMessage 支持 <Update>、Dr. Smith 含点键、copy 与失败 test 回滚
    const parsed = await mvu.parseMessage(
      `<Update><JSONPatch>[{"op":"replace","path":"/NPC/Dr. Smith/hp","value":42},{"op":"copy","from":"/NPC/Dr. Smith/hp","path":"/mirror"}]</JSONPatch></Update>`,
      { stat_data: { hp: 70 }, display_data: {}, delta_data: {} },
    );
    if (!parsed) throw new Error('expected parsed MVU result');
    expect(((parsed.stat_data as Record<string, Record<string, Record<string, unknown>>>).NPC['Dr. Smith']).hp).toBe(42);
    expect((parsed.stat_data as Record<string, unknown>).mirror).toBe(42);
    expect(mvu.getMvuVariable(parsed, 'mirror')).toBe(42);
    await mvu.setMvuVariable(parsed, 'hp', 55, { reason: '休息' });
    expect(mvu.getMvuVariable(parsed, 'hp')).toBe(55);
    expect(mvu.getRecordFromMvuData(parsed, 'stat')?.hp).toBe(55);
  });

  it('Phase 5: TavernRegex / MacroLike / injectPrompts / generate / Preset / Audio / ChatWorldbook / Avatar & Display', async () => {
    expect(buildEcosystemRuntimeJs()).toContain('formatAsTavernRegexedString');
    const rpcCalls: Array<{ op: string; args: unknown[] }> = [];
    const snap = makeSnapshot({
      regexes: [
        {
          id: 'g1',
          script_name: '全局替换',
          enabled: true,
          find_regex: '/\\[TAG\\](.*?)\\[\\/TAG\\]/g',
          trim_strings: ['!'],
          replace_string: '《$1》',
          source: { user_input: false, ai_output: true, slash_command: false, world_info: false, reasoning: false },
          destination: { display: true, prompt: false },
          run_on_edit: false,
          min_depth: 0,
          max_depth: 3,
          scope: 'global',
        },
        {
          id: 'c1',
          script_name: '角色停用',
          enabled: false,
          find_regex: '/abc/g',
          trim_strings: [],
          replace_string: 'xyz',
          source: { user_input: true, ai_output: true, slash_command: false, world_info: false, reasoning: false },
          destination: { display: true, prompt: true },
          run_on_edit: false,
          min_depth: null,
          max_depth: null,
          scope: 'character',
        },
      ],
      characterRegexEnabled: true,
      presetName: 'Default',
      presetNames: ['Default', 'Story'],
      presets: {
        in_use: { name: 'Default', settings: { temperature: 1 }, prompts: [{ id: 'main', role: 'system', content: 'sys', enabled: true }], prompts_unused: [], extensions: {} },
        Default: { name: 'Default', settings: { temperature: 1 }, prompts: [], prompts_unused: [], extensions: {} },
        Story: { name: 'Story', settings: { temperature: 0.7 }, prompts: [], prompts_unused: [], extensions: {} },
      },
      worldbooks: {
        all: ['全局书', '主世界书', '附加书'],
        global: ['全局书'],
        char: { primary: '主世界书', additional: ['附加书'] },
        chat: null,
      },
      characters: [{ id: 'char-1', name: '爱丽丝', avatar_path: '/api/avatars/alice.png' }],
    });

    let book = [{ uid: 1, comment: '条目1', content: '内容1', enabled: true, keys: ['k'] }];
    const { ctx, posted } = bootRuntime(snap, {
      rpcMock: (op, ...args) => {
        rpcCalls.push({ op, args });
        if (op === 'generate' || op === 'generate-raw') return Promise.resolve('生成回复');
        if (op === 'stop-generation' || op === 'stop-all-generation') return Promise.resolve(true);
        if (op === 'replace-tavern-regexes' || op === 'preset-replace') return Promise.resolve({ ok: true });
        if (op === 'preset-load') return Promise.resolve({ ok: true, loaded: true });
        if (op === 'chat-worldbook-get-or-create') return Promise.resolve('chat_sess-1');
        if (op === 'lorebook-entries') return Promise.resolve(book);
        if (op === 'lorebook-create') {
          book = [...book, { uid: 2, comment: '条目2', content: '内容2', enabled: true, keys: [] }];
          return Promise.resolve({ created: 1, entries: book });
        }
        if (op === 'lorebook-delete') {
          book = book.filter(e => e.uid !== 1);
          return Promise.resolve({ ok: true, deleted: 1, entries: book });
        }
        return Promise.resolve(null);
      },
    });
    const th = ctx.TavernHelper as Record<string, (...a: unknown[]) => unknown>;

    // 1. TavernRegex + MacroLike
    expect(th.isCharacterTavernRegexesEnabled()).toBe(true);
    expect((th.getTavernRegexes({ scope: 'global', enable_state: 'enabled' }) as unknown[]).length).toBe(1);
    expect((th.getTavernRegexes({ scope: 'character', enable_state: 'disabled' }) as unknown[]).length).toBe(1);
    const reg = th.registerMacroLike(/\{\{HERO\}\}/g, '勇者') as { unregister: () => void };
    expect(th.substitudeMacros('我是{{HERO}}')).toBe('我是勇者');
    expect(th.formatAsTavernRegexedString('[TAG]hello![/TAG] {{HERO}}', 'ai_output', 'display', { depth: 1 })).toBe('《hello》 勇者');
    reg.unregister();
    expect(th.substitudeMacros('我是{{HERO}}')).toBe('我是{{HERO}}');

    await th.updateTavernRegexesWith((list: unknown[]) => list, { scope: 'global' });
    expect(rpcCalls.some((c) => c.op === 'replace-tavern-regexes')).toBe(true);

    // 2. injectPrompts / uninjectPrompts
    const inj = th.injectPrompts([{ id: 'inj-1', content: '提示', role: 'user', depth: 1 }], { once: true }) as { uninject: () => void };
    expect(posted.some((m) => m.type === 'inject-prompts')).toBe(true);
    inj.uninject();
    expect(posted.some((m) => m.type === 'uninject-prompts')).toBe(true);

    // 3. generate / generateRaw / stopGeneration + SSRF 拦截
    expect(await th.generate({ user_input: '你好' })).toBe('生成回复');
    expect(await th.generateRaw({ ordered_prompts: ['chat_history'] })).toBe('生成回复');
    await expect(th.generateRaw({ custom_api: { apiurl: 'https://evil.test' } })).rejects.toThrow(/安全策略禁止/);
    expect(await th.stopGenerationById('g1')).toBe(true);
    expect(await th.stopAllGeneration()).toBe(true);

    // 4. Preset API
    expect(th.getLoadedPresetName()).toBe('Default');
    expect(th.getPresetNames()).toEqual(['in_use', 'Default', 'Story']);
    expect((th.getPreset('Story') as { settings: { temperature: number } }).settings.temperature).toBe(0.7);
    await th.setPreset('in_use', { settings: { temperature: 0.5 } });
    expect((th.getPreset('in_use') as { settings: { temperature: number } }).settings.temperature).toBe(0.5);
    expect(th.loadPreset('Story')).toBe(true);
    await vi.waitFor(() => expect(th.getLoadedPresetName()).toBe('Story'));

    // 5. Audio API (8 modern + 5 legacy)
    th.replaceAudioList('bgm', [{ title: 'Battle', url: '/bgm/battle.mp3' }]);
    th.appendAudioList('bgm', [{ title: 'Town', url: '/bgm/town.mp3' }]);
    expect((th.getAudioList('bgm') as unknown[]).length).toBe(2);
    th.playAudio('bgm', { title: 'Battle', url: '/bgm/battle.mp3' });
    expect((th.getCurrentAudio('bgm') as { playing: boolean }).playing).toBe(true);
    th.pauseAudio('bgm');
    expect((th.getCurrentAudio('bgm') as { playing: boolean }).playing).toBe(false);
    th.setAudioSettings('bgm', { volume: 35, muted: true });
    expect((th.getAudioSettings('bgm') as { volume: number; muted: boolean }).volume).toBe(35);
    th.audioMode('bgm', 'repeat_one');
    th.audioEnable('bgm', false);
    th.audioImport('ambient', ['/amb/rain.mp3'], true);
    th.audioSelect('ambient', '/amb/rain.mp3');
    th.audioPlay('ambient', 'pause');
    expect((th.getAudioSettings('bgm') as { mode: string; enabled: boolean })).toMatchObject({ mode: 'repeat_one', enabled: false });
    expect((th.getAudioList('ambient') as Array<{ url: string }>)[0].url).toBe('/amb/rain.mp3');

    // 6. Worldbook CRUD wrappers
    expect(await th.getOrCreateChatWorldbook('chat_sess-1')).toBe('chat_sess-1');
    expect(th.getLorebooks()).toContain('chat_sess-1');
    const createdWb = (await th.createWorldbookEntries('主书', [{ comment: '条目2', content: '内容2' }])) as { new_entries: unknown[] };
    expect(createdWb.new_entries).toHaveLength(1);
    const delWb = (await th.deleteWorldbookEntries('主书', (e: { uid: number }) => e.uid === 1)) as { deleted_entries: unknown[] };
    expect(delWb.deleted_entries).toHaveLength(1);
    await th.updateLorebookEntriesWith('主书', (entries: unknown[]) => entries);

    // 7. Character / Avatar / Display helpers (on both window.* and TavernHelper.*)
    expect(ctx.getCharAvatarPath).toBe(th.getCharAvatarPath);
    expect(th.getCharAvatarPath('爱丽丝')).toBe('/api/avatars/alice.png');
    expect(th.getPersonaAvatarPath()).toBe('/api/avatars/user.png');
    expect(th.getCurrentCharacterName()).toBe('爱丽丝');
    expect(th.formatAsDisplayedMessage('**粗体** [TAG]展示[/TAG]', { message_id: 0 })).toContain('<strong>粗体</strong>');
    await th.refreshOneMessage(0);
    expect(posted.some((m) => m.type === 'refresh-message' && m.message_id === 0)).toBe(true);
  });
});

describe('世界书脚本写入回执', () => {
  const initial = [{ uid: 4, comment: '甲' }, { uid: 9, comment: '乙' }];
  const add = [{ name: '丙' }];
  const remove = (e: { uid: number }) => e.uid === 4;
  const runtime = (rpcMock: (op: string, ...args: unknown[]) => Promise<unknown>) =>
    bootRuntime(makeSnapshot(), { rpcMock }).ctx.TavernHelper as Record<string, (...args: unknown[]) => Promise<unknown>>;

  it.each([
    ['拒绝', (): unknown => ({ ok: false, entries: [], reason: '无权限' }), 'rejected'],
    ['布尔拒绝', (): unknown => false, 'rejected'],
    ['缺失', (): unknown => null, 'unavailable'],
    ['取消', (): unknown => { throw new DOMException('取消', 'AbortError'); }, 'cancelled'],
    ['异常', (): unknown => { throw new Error('错误'); }, 'error'],
    ['超时', (): unknown => { throw new Error('tavern-call 超时(宿主未响应)'); }, 'timeout'],
  ] as const)('%s后新增和删除均返回零变更，不尝试整书覆盖或污染缓存', async (_kind, fail, code) => {
    let connected = true;
    const writes: string[] = [];
    const th = runtime(async (op) => {
      if (op === 'lorebook-entries') return connected ? initial : null;
      writes.push(op);
      return fail();
    });
    const old = await th.getWorldbook('主世界书');
    expect(await th.createWorldbookEntries('主世界书', add)).toMatchObject({
      ok: false, code, reason: expect.any(String), new_entries: [], worldbook: old,
    });
    expect(await th.deleteWorldbookEntries('主世界书', remove)).toMatchObject({
      ok: false, code, reason: expect.any(String), deleted_entries: [], worldbook: old,
    });
    expect(writes).toEqual(['lorebook-create', 'lorebook-delete']);
    connected = false;
    expect(await th.getWorldbook('主世界书')).toEqual(old);
  });

  it('部分成功按实际 UID 差集回执，不按输入长度或返回顺序推断', async () => {
    let book = initial;
    const th = runtime(async (op) => {
      if (op === 'lorebook-entries') return book;
      if (op === 'lorebook-create') {
        book = [{ uid: 12, comment: '丙' }, ...book];
        return { created: 1, entries: book };
      }
      book = book.filter(e => e.uid !== 4);
      return { ok: true, deleted: 1, entries: book };
    });
    const created = await th.createWorldbookEntries('主世界书', [...add, { name: '丁' }]);
    expect(created).toMatchObject({ code: 'partial', new_entries: [{ uid: 12 }], worldbook: await th.getWorldbook('主世界书') });
    const deleted = await th.deleteWorldbookEntries('主世界书', (e: { uid: number }) => e.uid < 10);
    expect(deleted).toMatchObject({ code: 'partial', deleted_entries: [{ uid: 4 }], worldbook: await th.getWorldbook('主世界书') });
  });

  it('拒绝后可重试，并发重复请求只提交一次，不把整本书当作空批新增', async () => {
    let book = initial;
    let allow = false;
    const writes: string[] = [];
    const th = runtime(async (op) => {
      if (op === 'lorebook-entries') return book;
      writes.push(op);
      if (!allow) return { ok: false };
      if (op === 'lorebook-create') {
        book = [...book, { uid: book.length + 10, comment: '丙' }];
        return { created: 1, entries: book };
      }
      book = book.filter(e => e.uid !== 4);
      return { ok: true, deleted: 1, entries: book };
    });
    const create = () => th.createWorldbookEntries('主世界书', add);
    const del = () => th.deleteWorldbookEntries('主世界书', remove);
    await create();
    await del();
    allow = true;
    expect((await Promise.all([create(), create()]))[0]).toMatchObject({ new_entries: [{ uid: 12 }] });
    expect(await th.createWorldbookEntries('主世界书', [])).toMatchObject({ new_entries: [] });
    expect((await Promise.all([del(), del()]))[0]).toMatchObject({ deleted_entries: [{ uid: 4 }] });
    expect(await del()).toMatchObject({ deleted_entries: [] });
    expect(writes).toEqual(['lorebook-create', 'lorebook-delete', 'lorebook-create', 'lorebook-delete']);
    expect(book.map(e => e.uid)).toEqual([9, 12]);
  });

  it('相同并发新增从读取基线开始合并，不因第二次读得较晚重复提交', async () => {
    let reads = 0;
    let writes = 0;
    const th = runtime(async op => {
      if (op === 'lorebook-entries') {
        ++reads;
        if (reads > 1) await new Promise(resolve => setTimeout(resolve, 5));
        return initial;
      }
      ++writes;
      return { created: 1, entries: [...initial, { uid: 10, comment: '丙' }] };
    });
    await Promise.all([th.createWorldbookEntries('主世界书', add), th.createLorebookEntries('主世界书', add)]);
    expect(writes).toBe(1);
  });

  it('响应丢失后重试先核对上次新增是否已经入库，含装饰器也不重写', async () => {
    for (const content of ['正文', '@@depth 1\n正文']) {
      let book: Array<{ uid: number; comment: string; content?: string }> = initial;
      let writes = 0;
      const th = runtime(async (op) => {
        if (op === 'lorebook-entries') return book;
        writes++;
        book = [...book, { uid: 10, comment: '丙', content: '正文' }];
        throw new Error('timeout');
      });
      const draft = [{ name: '丙', content }];
      await th.createWorldbookEntries('主世界书', draft);
      await th.createWorldbookEntries('主世界书', draft);
      expect(writes).toBe(1);
      expect(await th.getWorldbook('主世界书')).toMatchObject([{ uid: 4 }, { uid: 9 }, { uid: 10 }]);
    }
  });

  it('宿主声称已删除或新增，返回的书仍为原 UID 时不得报成功', async () => {
    const th = runtime(async op => op === 'lorebook-entries' ? initial : {
      ok: true, deleted: 1, created: 1, created_ids: [4], entries: initial,
    });
    expect(await th.deleteWorldbookEntries('主世界书', remove)).toMatchObject({ ok: false, deleted_entries: [] });
    expect(await th.createWorldbookEntries('主世界书', add)).toMatchObject({ ok: false, new_entries: [] });
  });

  it('无应答时新增和删除均能结束等待并保留原书', async () => {
    vi.useFakeTimers();
    try {
      const th = runtime(async op => op === 'lorebook-entries' ? initial : new Promise(() => {}));
      const pending = Promise.all([th.createWorldbookEntries('主世界书', add), th.deleteWorldbookEntries('主世界书', remove)]);
      await vi.advanceTimersByTimeAsync(16_000);
      const [created, deleted] = await pending;
      expect(created).toMatchObject({ code: 'timeout', new_entries: [] });
      expect(deleted).toMatchObject({ code: 'timeout', deleted_entries: [] });
      expect(await th.getWorldbook('主世界书')).toMatchObject([{ uid: 4 }, { uid: 9 }]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('会话书绑定被拒绝后不在脚本内凭空创建书名', async () => {
    const { ctx } = bootRuntime(makeSnapshot({
      worldbooks: { all: [], global: [], char: { primary: null, additional: [] }, chat: null },
    }), { rpcMock: async () => ({ ok: false }) });
    const th = ctx.TavernHelper as Record<string, (...args: unknown[]) => unknown>;
    expect(await th.getOrCreateChatWorldbook('临时')).toBeNull();
    expect(th.getChatWorldbookName()).toBeNull();
    expect(th.getWorldbookNames()).toEqual([]);
  });

  it('读失败时不使用旧副本实施删除或覆盖', async () => {
    let read = true;
    const writes: string[] = [];
    const th = runtime(async op => {
      if (op === 'lorebook-entries') return read ? initial : null;
      writes.push(op);
      return { ok: true };
    });
    const old = await th.getWorldbook('主世界书');
    read = false;
    expect(await th.deleteWorldbookEntries('主世界书', remove)).toMatchObject({ ok: false, deleted_entries: [], worldbook: old });
    expect(await th.updateWorldbookWith('主世界书', () => [])).toEqual(old);
    expect(writes).toEqual([]);
  });

  it('V2 兼容接口与 V3 更新拒绝时保留最后确认状态，不返回草稿', async () => {
    let read = true;
    const th = runtime(async op => {
      if (op === 'lorebook-entries') return read ? initial : null;
      return { ok: false, reason: '无权限', entries: [] };
    });
    const v2 = await th.getLorebookEntries('主世界书');
    const v3 = await th.getWorldbook('主世界书');
    const edit = (entries: { content: string }[]) => { entries[0].content = '草稿'; };
    expect(await th.createLorebookEntries('主世界书', add)).toMatchObject({ ok: false, created: 0, entries: v2 });
    expect(await th.updateLorebookEntriesWith('主世界书', edit)).toEqual(v2);
    expect(await th.updateWorldbookWith('主世界书', edit)).toEqual(v3);
    await th.replaceWorldbook('主世界书', []);
    read = false;
    expect(await th.getWorldbook('主世界书')).toEqual(v3);
    expect(await th.getOrCreateChatWorldbook('另一本')).toEqual('聊天书');
  });
});
