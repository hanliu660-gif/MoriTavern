import { afterEach, describe, it, expect, vi } from 'vitest';
import { createLodashShim, installMvuGlobals, MVU_EVENTS, setMvuHostContext } from './host';
import { clearRegisteredMvuSchemas } from './schema';
import { emptyVariables } from './variables';

/** createLodashShim 返回 Record<string, unknown>(src 故意宽松:动态挂 window._ 的酒馆生态 shim,
 *  不适合在 src 固化签名);测试侧窄化为本套件用到的方法签名集合,断言行为不变 */
interface LodashShim {
  get: (obj: unknown, path: string, def?: unknown) => unknown;
  set: (obj: Record<string, unknown>, path: string, value: unknown) => void;
  isEmpty: (v: unknown) => boolean;
  forEach: (collection: unknown, fn: (value: unknown, key: string | number) => void) => void;
  has: (obj: unknown, path: string) => boolean;
  keys: (v: unknown) => unknown[];
  values: (v: unknown) => unknown[];
  isArray: (v: unknown) => boolean;
  isObject: (v: unknown) => boolean;
  isNil: (v: unknown) => boolean;
}

describe('createLodashShim', () => {
  const _ = createLodashShim() as unknown as LodashShim;

  it('_.get 支持路径与默认值,stat_data 叶子自动解包取 [0]', () => {
    const data = { user: { name: '指挥官' }, pair: ['勇气', '条件'] };
    expect(_.get(data, 'user.name')).toBe('指挥官');
    expect(_.get(data, 'user.missing', '缺省')).toBe('缺省');
    // MagVarUpdate 生态约定:叶子为 [新值, 条件] 成对数组,取 [0]
    expect(_.get(data, 'pair')).toBe('勇气');
  });

  it('_.get 严格按 VWD 二元组解包，绝不截断真实数组（3+ 项、单项、空数组、数值对、包裹双项数组）', () => {
    const data = {
      bag3: ['剑', '药水', '钥匙'],
      bag1: ['剑'],
      bag0: [],
      nums: [1, 2],
      wrapped2: [['剑', '盾'], ''],
      vwd: [100, '生命值'],
    };
    expect(_.get(data, 'bag3')).toEqual(['剑', '药水', '钥匙']);
    expect(_.get(data, 'bag1')).toEqual(['剑']);
    expect(_.get(data, 'bag0')).toEqual([]);
    expect(_.get(data, 'nums')).toEqual([1, 2]);
    expect(_.get(data, 'wrapped2')).toEqual(['剑', '盾']);
    expect(_.get(data, 'vwd')).toBe(100);
  });

  it('_.set 写入路径', () => {
    const obj: Record<string, unknown> = {};
    _.set(obj, 'a.b.c', 1);
    expect((obj.a as Record<string, unknown>).b).toEqual({ c: 1 });
  });

  it('_.isEmpty 覆盖 null/undefined/空串/空数组/空对象', () => {
    expect(_.isEmpty(null)).toBe(true);
    expect(_.isEmpty(undefined)).toBe(true);
    expect(_.isEmpty('')).toBe(true);
    expect(_.isEmpty([])).toBe(true);
    expect(_.isEmpty({})).toBe(true);
    expect(_.isEmpty('abc')).toBe(false);
    expect(_.isEmpty([1])).toBe(false);
    expect(_.isEmpty({ a: 1 })).toBe(false);
    expect(_.isEmpty(0)).toBe(false);
  });

  it('_.forEach 遍历对象与数组,回调 (value, key)', () => {
    const seen: string[] = [];
    _.forEach({ a: 1, b: 2 }, (v: unknown, k: string | number) => seen.push(`${k}=${v}`));
    expect(seen.sort()).toEqual(['a=1', 'b=2']);
    seen.length = 0;
    _.forEach(['x', 'y'], (v: unknown, k: string | number) => seen.push(`${k}=${v}`));
    expect(seen).toEqual(['0=x', '1=y']);
  });

  it('_.has / _.keys / _.values / isArray / isObject / isNil', () => {
    expect(_.has({ a: { b: 1 } }, 'a.b')).toBe(true);
    expect(_.has({ a: 1 }, 'a.x')).toBe(false);
    expect(_.keys({ a: 1, b: 2 })).toEqual(['a', 'b']);
    expect(_.values({ a: 1, b: 2 })).toEqual([1, 2]);
    expect(_.isArray([1])).toBe(true);
    expect(_.isObject({})).toBe(true);
    expect(_.isObject(null)).toBe(false);
    expect(_.isNil(null)).toBe(true);
    expect(_.isNil(0)).toBe(false);
  });
});

describe('installMvuGlobals', () => {
  afterEach(() => {
    setMvuHostContext(null);
    clearRegisteredMvuSchemas();
    vi.unstubAllGlobals();
  });

  it('挂载的 Mvu.isDuringExtraAnalysis 是返回 false 的函数（对齐 MagVarUpdate 契约）', () => {
    const winStub: Record<string, unknown> = {};
    vi.stubGlobal('window', winStub);
    installMvuGlobals();
    const mvu = winStub.Mvu as { isDuringExtraAnalysis: unknown };
    expect(typeof mvu.isDuringExtraAnalysis).toBe('function');
    expect((mvu.isDuringExtraAnalysis as () => boolean)()).toBe(false);
  });

  it('完整 Mvu 全局 API：按楼层 getMvuData/replaceMvuData(Promise)、async parseMessage、变量读写与 2 参 VARIABLE_UPDATE_ENDED', async () => {
    const winStub: Record<string, unknown> = {};
    vi.stubGlobal('window', winStub);
    installMvuGlobals();
    const mvu = winStub.Mvu as {
      getMvuData: (opts?: Record<string, unknown>) => Record<string, unknown>;
      replaceMvuData: (data: Record<string, unknown>, opts?: Record<string, unknown>) => Promise<void>;
      parseMessage: (msg: string, oldData?: Record<string, unknown>) => Promise<Record<string, unknown> | undefined>;
      getMvuVariable: (d: Record<string, unknown>, path: string, opts?: Record<string, unknown>) => unknown;
      setMvuVariable: (d: Record<string, unknown>, path: string, val: unknown, opts?: Record<string, unknown>) => Promise<boolean>;
      getRecordFromMvuData: (d: Record<string, unknown>, path: string) => Record<string, unknown> | undefined;
      getCurrentMvuData: () => Record<string, unknown>;
      replaceCurrentMvuData: (d: Record<string, unknown>) => Promise<void>;
      reloadInitVar: (d?: Record<string, unknown>) => Promise<boolean>;
      events: typeof MVU_EVENTS;
      on: (ev: string, fn: (...a: unknown[]) => void) => () => void;
    };

    const vars = emptyVariables();
    vars.stat_data = { hp: [100, '初始'], bag: [['剑', '药水', '钥匙'], '初始'] };
    const messages = [
      { role: 'assistant', extra: { mvu: { stat_data: { hp: [100, '楼层0'] }, display_data: { hp: '100' } } } },
      { role: 'assistant', extra: { mvu: { stat_data: { hp: [75, '楼层1'] }, display_data: { hp: '100->75' } } } },
    ];
    setMvuHostContext({
      container: {} as Element,
      variables: vars,
      messages,
      currentMessageId: 1,
      initVarEntries: { '[InitVar]基础': 'mp: 30' },
    });

    // 1. 按楼层读取 getMvuData({ type: 'message', message_id }) & getCurrentMvuData
    const floor0 = mvu.getMvuData({ type: 'message', message_id: 0 });
    expect((floor0.stat_data as Record<string, unknown>).hp).toEqual([100, '楼层0']);
    const curFloor = mvu.getCurrentMvuData();
    expect((curFloor.stat_data as Record<string, unknown>).hp).toEqual([75, '楼层1']);

    // 2. replaceMvuData 返回 Promise 且派发 2 参 VARIABLE_UPDATE_ENDED(after, before)
    const endedCalls: Array<[unknown, unknown]> = [];
    const offEnded = mvu.on(MVU_EVENTS.VARIABLE_UPDATE_ENDED, (after, before) => {
      endedCalls.push([after, before]);
    });
    const repPromise = mvu.replaceMvuData({ stat_data: { hp: [60, '界面改写'], bag: [['剑', '药水', '钥匙'], '初始'] } });
    expect(repPromise).toBeInstanceOf(Promise);
    await repPromise;
    expect(endedCalls.length).toBeGreaterThanOrEqual(1);
    const [afterRep, beforeRep] = endedCalls[endedCalls.length - 1] as [
      { stat_data: Record<string, unknown>; delta_data: Record<string, unknown> },
      { stat_data: Record<string, unknown> },
    ];
    expect(afterRep.stat_data.hp).toEqual([60, '界面改写']);
    expect(beforeRep.stat_data.hp).toEqual([100, '初始']);
    expect(afterRep.delta_data.hp).toBeTruthy();

    // 3. getMvuVariable / setMvuVariable / getRecordFromMvuData
    const cur = mvu.getMvuData();
    expect(mvu.getMvuVariable(cur, 'hp')).toBe(60);
    expect(mvu.getMvuVariable(cur, 'bag')).toEqual(['剑', '药水', '钥匙']);
    expect(mvu.getMvuVariable(cur, 'missing', { default_value: '兜底' })).toBe('兜底');
    expect(await mvu.setMvuVariable(cur, 'hp', 45, { reason: '中毒' })).toBe(true);
    expect(mvu.getMvuVariable(cur, 'hp')).toBe(45);
    expect(mvu.getRecordFromMvuData(cur, 'stat')?.hp).toEqual([45, '中毒']);

    // 4. async parseMessage 支持 <Update>、Dr. Smith、copy/test 并触发完整生命周期事件
    const seenEvents: string[] = [];
    const off1 = mvu.on(MVU_EVENTS.VARIABLE_UPDATE_STARTED, () => seenEvents.push('started'));
    const off2 = mvu.on(MVU_EVENTS.COMMAND_PARSED, () => seenEvents.push('parsed'));
    const off3 = mvu.on(MVU_EVENTS.SINGLE_VARIABLE_UPDATED, () => seenEvents.push('single'));
    const parsedOut = await mvu.parseMessage(
      `<Update><JSONPatch>[{"op":"replace","path":"/NPC/Dr. Smith/hp","value":99},{"op":"copy","from":"/NPC/Dr. Smith/hp","path":"/backup"}]</JSONPatch></Update>`,
      cur,
    );
    if (!parsedOut) throw new Error('expected parsed MVU output');
    expect(((parsedOut.stat_data as Record<string, Record<string, Record<string, unknown>>>).NPC['Dr. Smith']).hp).toEqual([99, '更新']);
    expect((parsedOut.stat_data as Record<string, unknown>).backup).toEqual([99, '更新']);
    expect(seenEvents).toEqual(expect.arrayContaining(['started', 'parsed', 'single']));

    // 5. reloadInitVar 补齐 InitVar 初始种子
    const reloaded = await mvu.reloadInitVar(cur);
    expect(reloaded).toBe(true);
    expect(mvu.getMvuVariable(cur, 'mp')).toBe(30);

    offEnded();
    off1();
    off2();
    off3();
  });
});
