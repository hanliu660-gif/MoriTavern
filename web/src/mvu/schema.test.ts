// Phase 3 MVU 综合测试：真实 js-yaml [InitVar]、$meta 剥离与 initialized_lorebooks 去重、
// <Update> 别名、RFC 6901 ~0/~1 与含点键（Dr. Smith）、RFC 6902 copy/test 原子回滚、
// 真实 delta_data、以及 registerMvuSchema 真实 Zod 强转 / transform / extensible:false / template 自动播种。
import { afterEach, describe, expect, it } from 'vitest';
import { applyInitVarEntries } from './initvar';
import { applyMvuCommands, replayMvuVariables, withInitVarSeed } from './mvuStore';
import { hasUpdateVariable, parseUpdateVariable } from './parser';
import {
  clearRegisteredMvuSchemas,
  EXTENSIBLE_MARKER,
  registerMvuSchema,
  validateAndCoerceStatData,
  z,
} from './schema';
import { unwrapStatTree } from './unwrap';
import { applyCommands, computeDeltaData, emptyVariables, parseInitVarContent, pathGet, statValue } from './variables';

afterEach(() => {
  clearRegisteredMvuSchemas();
});

describe('CORE-P0-4: 真实 js-yaml [InitVar] 解析、元数据剥离与 lorebook 去重', () => {
  it('解析 YAML 序列、内联数组、VWD 二元组、块标量(|/>)与 <initvar>/围栏剥离', () => {
    const raw = [
      '<initvar>',
      '```yaml',
      '角色:',
      '  好感度: [0, "初始"]',
      '  标签: [冒险者, 魔法师]',
      '  背包:',
      '    - 铁剑',
      '    - 治疗药水',
      '    - 铜钥匙',
      '  简介: |-',
      '    第一行',
      '    第二行',
      '  外貌: >-',
      '    银色长发',
      '    碧绿双眸',
      '```',
      '</initvar>',
    ].join('\n');

    const parsed = parseInitVarContent(raw);
    expect(statValue(pathGet(parsed.statData, '角色.好感度'))).toBe(0);
    // 显式 VWD 二元组保留原因
    expect(pathGet(parsed.statData, '角色.好感度')).toEqual([0, '初始']);
    // 2 元素非 VWD 数组与 3 元素序列按真实数组保留，不被截断
    const bare = unwrapStatTree(parsed.statData) as {
      角色: { 好感度: number; 标签: string[]; 背包: string[]; 简介: string; 外貌: string };
    };
    expect(bare.角色.好感度).toBe(0);
    expect(bare.角色.标签).toEqual(['冒险者', '魔法师']);
    expect(bare.角色.背包).toEqual(['铁剑', '治疗药水', '铜钥匙']);
    expect(bare.角色.简介).toBe('第一行\n第二行');
    expect(bare.角色.外貌).toBe('银色长发 碧绿双眸');
  });

  it('支持 JSON / JSON5（尾逗号 + 单引号）回退解析', () => {
    const raw = `{
      // JSON5 注释
      '状态': {
        '生命': 100,
        '技能': ['火球', '护盾', '闪现',],
      },
    }`;
    const parsed = parseInitVarContent(raw);
    const bare = unwrapStatTree(parsed.statData) as { 状态: { 生命: number; 技能: string[] } };
    expect(bare.状态.生命).toBe(100);
    expect(bare.状态.技能).toEqual(['火球', '护盾', '闪现']);
  });

  it('递归剥离 $meta / $arrayMeta / $__META_EXTENSIBLE__$ 并在 schema 中保留约束与 template', () => {
    const raw = [
      'NPC列表:',
      '  $meta:',
      '    extensible: true',
      '    template:',
      '      好感: 0',
      '      状态: "中立"',
      '  艾莉丝:',
      '    好感: 50',
      '    状态: "友好"',
      '核心属性:',
      '  $meta:',
      '    extensible: false',
      '  HP: 100',
      '任务数组:',
      `  - ${EXTENSIBLE_MARKER}`,
      '  - 主线任务',
    ].join('\n');

    const parsed = parseInitVarContent(raw);
    const bare = unwrapStatTree(parsed.statData) as Record<string, unknown>;
    const npcs = bare.NPC列表 as Record<string, unknown>;
    const core = bare.核心属性 as Record<string, unknown>;
    expect('$meta' in npcs).toBe(false);
    expect('$meta' in core).toBe(false);
    expect(bare.任务数组).toEqual(['主线任务']);
    expect(parsed.schema?.properties.NPC列表?.type).toBe('object');
    expect((parsed.schema?.properties.NPC列表 as { template?: unknown } | undefined)?.template).toEqual({
      好感: 0,
      状态: '中立',
    });
    expect((parsed.schema?.properties.核心属性 as { extensible?: boolean } | undefined)?.extensible).toBe(false);
    expect((parsed.schema?.properties.任务数组 as { extensible?: boolean } | undefined)?.extensible).toBe(true);
  });

  it('applyInitVarEntries 追踪 initialized_lorebooks 并跳过已初始化世界书的重复播种', () => {
    const vars = emptyVariables();
    applyInitVarEntries(vars, [
      { comment: '[InitVar]基础', content: '金币: 10\n角色名: "旅人"', lorebook: '主世界书' },
    ]);
    expect(vars.initialized_lorebooks?.主世界书).toEqual(['[InitVar]基础']);
    expect(statValue(pathGet(vars.stat_data, '金币'))).toBe(10);

    // 同一世界书已被标记初始化：后续新增条目不再覆盖/重复写入
    applyInitVarEntries(vars, [
      { comment: '[InitVar]追加', content: '新字段: 999', lorebook: '主世界书' },
      { comment: '[InitVar]扩展', content: '扩展字段: 42', lorebook: '扩展世界书' },
    ]);
    expect(pathGet(vars.stat_data, '新字段')).toBeUndefined();
    expect(statValue(pathGet(vars.stat_data, '扩展字段'))).toBe(42);
    expect(vars.initialized_lorebooks?.扩展世界书).toEqual(['[InitVar]扩展']);
  });
});

describe('Phase 3: <Update> 别名、RFC 6901 ~0/~1 与含点键、RFC 6902 copy/test 与真实 delta_data', () => {
  it('识别 <Update> 标签别名并与 <UpdateVariable> 等价解析', () => {
    const content = `剧情正文。\n<Update>\n_.set('hp', 100, 85); // 受伤\n</Update>`;
    expect(hasUpdateVariable(content)).toBe(true);
    const parsed = parseUpdateVariable(content);
    expect(parsed.commands).toHaveLength(1);
    expect(parsed.commands[0]).toMatchObject({ op: 'set', path: 'hp', newValue: 85, reason: '受伤' });
  });

  it('RFC 6901 ~1 -> / 与 ~0 -> ~ 解码，且 /NPC/Dr. Smith/hp 含点键不被拆成 Dr 与 Smith', () => {
    const content = [
      '<Update>',
      '<JSONPatch>',
      '[',
      '  {"op": "replace", "path": "/NPC/Dr. Smith/hp", "value": 72},',
      '  {"op": "add", "path": "/符号/a~1b/c~01d", "value": "ok"}',
      ']',
      '</JSONPatch>',
      '</Update>',
    ].join('\n');

    const vars = emptyVariables();
    const parsed = parseUpdateVariable(content);
    expect(parsed.commands[0].segments).toEqual(['NPC', 'Dr. Smith', 'hp']);
    expect(parsed.commands[1].segments).toEqual(['符号', 'a/b', 'c~1d']);

    applyCommands(vars, parsed.commands);
    const bare = unwrapStatTree(vars.stat_data) as Record<string, Record<string, Record<string, unknown>>>;
    expect(bare.NPC['Dr. Smith'].hp).toBe(72);
    expect('Dr' in bare.NPC).toBe(false);
    expect(bare.符号['a/b']['c~1d']).toBe('ok');
  });

  it('RFC 6902 copy 深拷贝源节点；test 通过继续执行、失败则整批原子回滚', () => {
    const vars = emptyVariables();
    applyCommands(vars, [
      { op: 'set', path: '背包.主武器', oldValue: null, newValue: '圣剑', reason: '初始' },
      { op: 'set', path: '金币', oldValue: null, newValue: 100, reason: '初始' },
    ]);

    // 1. copy + 通过的 test
    const okPatch = parseUpdateVariable(`<Update><JSONPatch>[
      {"op": "test", "path": "/金币", "value": 100},
      {"op": "copy", "from": "/背包/主武器", "path": "/背包/备用武器"},
      {"op": "replace", "path": "/金币", "value": 60}
    ]</JSONPatch></Update>`);
    applyCommands(vars, okPatch.commands);
    expect(statValue(pathGet(vars.stat_data, '背包.备用武器'))).toBe('圣剑');
    expect(statValue(pathGet(vars.stat_data, '金币'))).toBe(60);

    // 2. 失败的 test：前面的 replace 必须全部回滚
    const failPatch = parseUpdateVariable(`<Update><JSONPatch>[
      {"op": "replace", "path": "/金币", "value": 9999},
      {"op": "test", "path": "/金币", "value": 50}
    ]</JSONPatch></Update>`);
    applyCommands(vars, failPatch.commands);
    expect(statValue(pathGet(vars.stat_data, '金币'))).toBe(60);
  });

  it('computeDeltaData 与 applyMvuCommands 仅记录变更叶子并产出完整 6 字段 MvuData', () => {
    const seeded = withInitVarSeed(emptyVariables(), {
      '[InitVar]初始': 'HP: 100\nMP: 50\n姓名: "爱丽丝"',
    });
    const next = applyMvuCommands(seeded, [
      { op: 'set', path: 'HP', oldValue: 100, newValue: 80, reason: '战斗' },
    ]);
    expect(next.delta_data).toEqual({ HP: '100->80(战斗)' });
    expect('MP' in (next.delta_data ?? {})).toBe(false);
    expect('姓名' in (next.delta_data ?? {})).toBe(false);
    expect(next.schema).toBeDefined();
    expect(next.initialized_lorebooks).toBeDefined();

    // 删除字段也会出现在 delta_data 中
    const afterDel = computeDeltaData({ a: [1, ''], b: [2, ''] }, { a: [1, ''] });
    expect(afterDel).toEqual({ b: '2->null(删除)' });
  });

  it('replayMvuVariables 支持回放 <Update> 消息与多字段快照', () => {
    const out = replayMvuVariables([
      {
        role: 'assistant',
        content: '开场\n<Update>_.set("hp", 0, 90); // 初始</Update>',
      },
      {
        role: 'assistant',
        content: '续写\n<Update><JSONPatch>[{"op":"replace","path":"/NPC/Dr. Who/level","value":12}]</JSONPatch></Update>',
      },
    ]);
    const bare = unwrapStatTree(out.stat_data) as Record<string, unknown>;
    expect(bare.hp).toBe(90);
    expect((bare.NPC as Record<string, Record<string, unknown>>)['Dr. Who'].level).toBe(12);
    expect(out.delta_data).toBeDefined();
  });
});

describe('Phase 3: registerMvuSchema 真实 Zod 强转、transform、extensible:false 与 template 自动播种', () => {
  it('宿主侧 registerMvuSchema 执行类型强转、.transform()、extensible:false 未知键剥离与 template 自动播种', () => {
    const schema = (z as Record<string, (...a: unknown[]) => unknown>).object({
      hp: ((z as Record<string, Record<string, () => Record<string, (...a: unknown[]) => unknown>>>).coerce.number()
        .transform as (fn: (v: unknown) => unknown) => unknown)((v: unknown) =>
        Math.max(0, Math.min(100, Number(v))),
      ),
      npcs: ((z as Record<string, (...a: unknown[]) => Record<string, (...a: unknown[]) => unknown>>).record(
        (z as Record<string, () => unknown>).string(),
        (z as Record<string, (...a: unknown[]) => unknown>).object({
          affection: (z as Record<string, Record<string, () => unknown>>).coerce.number(),
          mood: (z as Record<string, () => unknown>).string(),
        }),
      ).meta as (m: Record<string, unknown>) => unknown)({
        template: { affection: 10, mood: '平静' },
      }),
    });
    const closedSchema = (schema as { strict: () => unknown }).strict();
    registerMvuSchema(closedSchema as Parameters<typeof registerMvuSchema>[0]);

    const prev = { hp: 50, npcs: { 艾莉丝: { affection: 80, mood: '开心' } } };
    const next = validateAndCoerceStatData(
      {
        hp: '150', // 字符串应被强转为数字并 transform 钳位到 100
        rogueKey: '应被 strict/extensible:false 剥离',
        npcs: {
          艾莉丝: { affection: 80, mood: '开心' },
          新角色: { mood: '好奇' }, // 新增键应自动播种 template.affection = 10
        },
      },
      prev,
    );

    expect(next.hp).toBe(100);
    expect('rogueKey' in next).toBe(false);
    expect((next.npcs as Record<string, Record<string, unknown>>).新角色).toEqual({
      affection: 10,
      mood: '好奇',
    });
  });

  it('[InitVar] 中的 $meta.extensible:false 与 $meta.template 在 applyMvuCommands 更新时真实生效', () => {
    const seeded = withInitVarSeed(emptyVariables(), {
      '[InitVar]规则': [
        '核心:',
        '  $meta:',
        '    extensible: false',
        '  生命: 100',
        '伙伴:',
        '  $meta:',
        '    extensible: true',
        '    template:',
        '      好感: 0',
        '      等级: 1',
      ].join('\n'),
    });

    const after = applyMvuCommands(seeded, [
      { op: 'set', path: '核心.非法键', oldValue: null, newValue: '偷渡', reason: '测试' },
      { op: 'set', path: '核心.生命', oldValue: 100, newValue: 88, reason: '扣血' },
      { op: 'set', path: '伙伴.蕾姆', oldValue: null, newValue: { 好感: 25 }, reason: '入队' },
    ]);

    const bare = unwrapStatTree(after.stat_data) as {
      核心: Record<string, unknown>;
      伙伴: Record<string, Record<string, unknown>>;
    };
    expect(bare.核心.生命).toBe(88);
    expect('非法键' in bare.核心).toBe(false);
    expect(bare.伙伴.蕾姆).toEqual({ 好感: 25, 等级: 1 });
  });
});
