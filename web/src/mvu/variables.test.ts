import { describe, it, expect } from 'vitest';
import {
  pathGet,
  pathSet,
  pathDelete,
  statValue,
  applyCommands,
  emptyVariables,
  collectFromInitVarContent,
} from './variables';
import { parseUpdateVariable, type UpdateCommand } from './parser';
import { unwrapStatTree } from './unwrap';

describe('pathGet / pathSet', () => {
  it('点路径取值', () => {
    const obj = { a: { b: { c: 1 } } };
    expect(pathGet(obj, 'a.b.c')).toBe(1);
    expect(pathGet(obj, 'a.x')).toBeUndefined();
    expect(pathGet(null, 'a')).toBeUndefined();
  });

  it('点路径设值并自动建对象', () => {
    const obj: Record<string, unknown> = {};
    pathSet(obj, 'a.b.c', 42);
    expect(obj).toEqual({ a: { b: { c: 42 } } });
  });

  it('数组索引支持', () => {
    const obj: Record<string, unknown> = {};
    pathSet(obj, 'list.0.name', 'x');
    expect((obj.list as unknown[])[0]).toEqual({ name: 'x' });
  });

  it('拒绝 __proto__/constructor/prototype 危险段(防原型污染)', () => {
    const obj: Record<string, unknown> = {};
    pathSet(obj, '__proto__.polluted', 'yes');
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
    expect(obj).toEqual({});
    pathSet(obj, 'constructor.prototype.hacked', 'yes');
    expect(({} as Record<string, unknown>).hacked).toBeUndefined();
    pathSet(obj, 'a.prototype.b', 1);
    expect(pathGet(obj, 'a.prototype.b')).toBeUndefined();
    expect(pathGet(obj, '__proto__.x')).toBeUndefined();
    // 普通路径不受影响
    pathSet(obj, 'a.b', 1);
    expect(pathGet(obj, 'a.b')).toBe(1);
  });
});

describe('pathDelete', () => {
  it('删除叶子键与中间路径', () => {
    const obj: Record<string, unknown> = { a: { b: { c: 1 } }, keep: 1 };
    pathDelete(obj, 'a.b.c');
    expect(obj).toEqual({ a: { b: {} }, keep: 1 });
    pathDelete(obj, 'a');
    expect(obj).toEqual({ keep: 1 });
  });

  it('路径不存在时静默(不抛错)', () => {
    const obj: Record<string, unknown> = {};
    pathDelete(obj, 'x.y.z');
    expect(obj).toEqual({});
  });

  it('删除数组下标使用 splice，不留稀疏 null/undefined 空洞（兼容裸数组与 statPair 包装数组）', () => {
    const raw: Record<string, unknown> = { items: ['a', 'b', 'c'] };
    pathDelete(raw, 'items.1');
    expect(raw.items).toEqual(['a', 'c']);
    expect((raw.items as unknown[]).length).toBe(2);
    expect(1 in (raw.items as unknown[])).toBe(true);
    expect(JSON.stringify(raw.items)).toBe('["a","c"]');

    const wrapped: Record<string, unknown> = { items: [['x', 'y', 'z'], '初始'] };
    pathDelete(wrapped, 'items.0');
    expect(wrapped.items).toEqual([['y', 'z'], '初始']);
    expect(statValue(pathGet(wrapped, 'items'))).toEqual(['y', 'z']);
  });
});

describe('statValue', () => {
  it('取成对数组的 [0]', () => {
    expect(statValue(['新', '原因'])).toBe('新');
    expect(statValue(5)).toBe(5);
  });
});

describe('applyCommands', () => {
  it('应用命令到变量树并生成 display', () => {
    const vars = emptyVariables();
    const cmds: UpdateCommand[] = [
      { path: '世界.年分', oldValue: '2026', newValue: '2027', reason: '时间流逝' },
      { path: '芽衣.好感度', oldValue: 0, newValue: 15, reason: '初识' },
    ];
    applyCommands(vars, cmds);
    expect(statValue(pathGet(vars.stat_data, '世界.年分'))).toBe('2027');
    expect(pathGet(vars.display_data, '世界.年分')).toBe('2026->2027(时间流逝)');
    expect(statValue(pathGet(vars.stat_data, '芽衣.好感度'))).toBe(15);
  });

  it('remove 语义:stat_data 删键,display_data 保留展示记录', () => {
    const vars = emptyVariables();
    applyCommands(vars, [{ op: 'remove', path: 'a', oldValue: 1, newValue: null, reason: '删除' }]);
    expect(pathGet(vars.stat_data, 'a')).toBeUndefined();
    expect(pathGet(vars.display_data, 'a')).toBe('->null(删除)');
  });

  it('move 语义:源存在时目标设值、源删除', () => {
    const vars = emptyVariables();
    applyCommands(vars, [{ op: 'set', path: 'src', oldValue: null, newValue: 9, reason: 'x' }]);
    applyCommands(vars, [{ op: 'move', path: 'dst', from: 'src', oldValue: null, newValue: null, reason: '移动' }]);
    expect(statValue(pathGet(vars.stat_data, 'dst'))).toBe(9);
    expect(pathGet(vars.stat_data, 'src')).toBeUndefined();
  });

  it('move 语义:源缺失时整条跳过(不置 null、不设目标)', () => {
    const vars = emptyVariables();
    applyCommands(vars, [{ op: 'move', path: 'dst', from: 'missing', oldValue: null, newValue: null, reason: '移动' }]);
    expect(pathGet(vars.stat_data, 'dst')).toBeUndefined();
    expect(pathGet(vars.stat_data, 'missing')).toBeUndefined();
  });

  it('危险路径命令被静默拒绝', () => {
    const vars = emptyVariables();
    applyCommands(vars, [{ op: 'set', path: '__proto__.polluted', oldValue: null, newValue: 1, reason: 'x' }]);
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });

  it('RFC 6902 add(insert) 与 delta 语义分离：add 覆写/插入，delta 数值累加', () => {
    const vars = emptyVariables();
    applyCommands(vars, [
      { op: 'set', path: '好感度', oldValue: null, newValue: 50, reason: '初始' },
      { op: 'set', path: '背包', oldValue: null, newValue: ['木剑', '草药'], reason: '初始' },
    ]);

    const patch = parseUpdateVariable([
      '<UpdateVariable><JSONPatch>',
      '[',
      '  { "op": "add", "path": "/好感度", "value": 10 },',
      '  { "op": "delta", "path": "/好感度", "value": 5 },',
      '  { "op": "add", "path": "/背包/-", "value": "火把" },',
      '  { "op": "insert", "path": "/背包/1", "value": "盾牌" },',
      '  { "op": "remove", "path": "/背包/0" }',
      ']',
      '</JSONPatch></UpdateVariable>',
    ].join('\n'));
    applyCommands(vars, patch.commands);

    // add 将 50 覆写为 10（不是 50+10=60），随后 delta +5 → 15
    expect(statValue(pathGet(vars.stat_data, '好感度'))).toBe(15);
    // 背包: [木剑, 草药] -> add '-' 火把 -> insert@1 盾牌 -> remove@0 (splice 无空洞)
    expect(statValue(pathGet(vars.stat_data, '背包'))).toEqual(['盾牌', '草药', '火把']);
    expect(unwrapStatTree(vars.stat_data)).toEqual({
      好感度: 15,
      背包: ['盾牌', '草药', '火把'],
    });
  });

  it('端到端执行 _.assign / _.insert / _.add / _.remove / _.unset / _.delete（不误删整棵容器）', () => {
    const vars = emptyVariables();
    applyCommands(vars, [
      { op: 'set', path: '背包', oldValue: null, newValue: ['木剑', '草药', '绳索'], reason: '初始' },
      { op: 'set', path: '角色', oldValue: null, newValue: { hp: 100, mood: '平静', temp: '删我' }, reason: '初始' },
    ]);

    const block = parseUpdateVariable([
      '<UpdateVariable>',
      '_.assign("背包", "钥匙"); // 追加',
      '_.insert("背包", 1, "铁盾"); // 指定下标插入',
      '_.assign("角色", { hp: 85, buff: "加速" }); // 深合并保留 mood',
      '_.assign("角色", "武器", "银剑"); // 3参设键',
      '_.add("角色.hp", -15); // 扣血',
      '_.remove("背包", 0); // 按索引移除木剑',
      '_.delete("背包", "草药"); // 按值移除草药',
      '_.unset("角色", "temp"); // 仅删单个键，保留角色其余键',
      '</UpdateVariable>',
    ].join('\n'));
    applyCommands(vars, block.commands);

    expect(unwrapStatTree(vars.stat_data)).toEqual({
      背包: ['铁盾', '绳索', '钥匙'],
      角色: {
        hp: 70,
        mood: '平静',
        buff: '加速',
        武器: '银剑',
      },
    });
  });

  it('2 参 removeItem 对裸数组与越界索引/对象元素安全生效且不毁坏容器', () => {
    const vars = emptyVariables();
    vars.stat_data.nums = [10, 20, 30];
    vars.stat_data.objs = [[{ id: 1 }, { id: 2 }], '初始'];
    applyCommands(vars, [
      // 30 越界（length=3），回退按值匹配删除 30
      { op: 'removeItem', path: 'nums', oldValue: null, newValue: 30, reason: '按值' },
      // 999 既越界又不存在 → 静默跳过不清空容器
      { op: 'removeItem', path: 'nums', oldValue: null, newValue: 999, reason: '不存在' },
      // 深等匹配对象元素
      { op: 'removeItem', path: 'objs', oldValue: null, newValue: { id: 1 }, reason: '删对象' },
    ]);
    expect(vars.stat_data.nums).toEqual([10, 20]);
    expect(statValue(pathGet(vars.stat_data, 'objs'))).toEqual([{ id: 2 }]);
  });
});

describe('collectFromInitVarContent', () => {
  it('解析 _.set 语句', () => {
    const out = collectFromInitVarContent(
      '_.set("芽衣.当前打扮", "连帽外套", "初始");\n_.set("世界.年分", "旧年", 2026);',
    );
    expect(statValue(pathGet(out, '芽衣.当前打扮'))).toBe('初始');
    expect(statValue(pathGet(out, '世界.年分'))).toBe(2026);
  });

  it('JSON 对象包裹为成对数组', () => {
    const out = collectFromInitVarContent('{"a": 1, "b": {"c": "x"}}');
    expect(statValue(pathGet(out, 'a'))).toBe(1);
    expect(statValue(pathGet(out, 'b.c'))).toBe('x');
  });

  it('YAML 风格缩进键值对', () => {
    const out = collectFromInitVarContent(
      '世界:\n  年分: 2024\n  月份: 2\n芽衣:\n  当前打扮: "宽大白外套"\n  好感度: 15\n身体资讯:\n  情绪: "平静"\n',
    );
    expect(statValue(pathGet(out, '世界.年分'))).toBe(2024);
    expect(statValue(pathGet(out, '世界.月份'))).toBe(2);
    expect(statValue(pathGet(out, '芽衣.当前打扮'))).toBe('宽大白外套');
    expect(statValue(pathGet(out, '芽衣.好感度'))).toBe(15);
    expect(statValue(pathGet(out, '身体资讯.情绪'))).toBe('平静');
  });

  it('YAML 块标量(>- 折叠 / | 字面):真实卡「露出日记-0615」[InitVar] 的衣物描述', () => {
    // 取自该卡世界书 entry 33「墨墨露出变量描述[InitVar]」原文的关键子集:
    // 8 个衣柜类别的每件衣服都用 `>-` 折叠块标量写描述,不认块标量会把描述行
    // 当成新的键值对(键名变 `>-`、描述被拆成半截键),整页卡「着装」列表因此全空。
    const out = collectFromInitVarContent(
      [
        '主角:',
        '  衣柜:',
        '    上装:',
        '      $meta:',
        '        extensible: true',
        '      白色宽大T恤: >-',
        '        纯棉,厚0.8mm,低弹.设计基准:胸围差13/腰围68.圆领,口深8cm宽20cm.(暴露值:5)',
        '      霖州大学校服衬衫: >',
        '        涤棉混纺(65/35),厚0.5mm,低弹',
        '        翻领,长袖.(暴露值:2)',
        '    备注: |-',
        '      第一行',
        '      第二行',
      ].join('\n'),
    );
    expect(statValue(pathGet(out, '主角.衣柜.上装.白色宽大T恤'))).toBe(
      '纯棉,厚0.8mm,低弹.设计基准:胸围差13/腰围68.圆领,口深8cm宽20cm.(暴露值:5)',
    );
    // `>` 折叠（YAML 1.2 clip 语义）:相邻非空行以空格连接并保留单个尾换行；`>-` 为 strip 去尾换行
    expect(statValue(pathGet(out, '主角.衣柜.上装.霖州大学校服衬衫'))).toBe(
      '涤棉混纺(65/35),厚0.5mm,低弹 翻领,长袖.(暴露值:2)\n',
    );
    // 块标量内容不得再被解析成键，且 $meta 元数据键被递归剥离（移入 schema）
    expect(Object.keys((pathGet(out, '主角.衣柜.上装') as Record<string, unknown>) ?? {})).toEqual([
      '白色宽大T恤',
      '霖州大学校服衬衫',
    ]);
    // `|` 字面:保留换行
    expect(statValue(pathGet(out, '主角.衣柜.备注'))).toBe('第一行\n第二行');
  });

  it('wuwa 备用开场 initvar 真实片段(注释/三层嵌套/布尔/空容器)', () => {
    // 取自 wuwa 卡备用开场 1(花房)尾部 <UpdateVariable><initvar> 原文的关键子集
    const out = collectFromInitVarContent(
      [
        '# === 核心时空 ===',
        '当前时间: "第1年 10月13日 周日 14:00"',
        '所在地点: "黑海岸-泰缇斯枢纽-花房"',
        '',
        '# === 剧情进度锁 自动修正至最新版本后日谈) ===',
        '_storyState:',
        '  majorVerIdx: 100',
        '  isPostScript: true',
        '  _anchorPart: "100"',
        '主角信息:',
        '  是否是漂泊者: true',
        '  性爱状态:',
        '    是否正在性爱: false',
        '    高潮进度: 0',
        '  物品栏: {}',
        '女性角色:',
        '  守岸人:',
        '    好感度: 80',
        '    私密资料:',
        '      性爱日志: []',
      ].join('\n'),
    );
    expect(statValue(pathGet(out, '当前时间'))).toBe('第1年 10月13日 周日 14:00');
    expect(statValue(pathGet(out, '所在地点'))).toBe('黑海岸-泰缇斯枢纽-花房');
    expect(statValue(pathGet(out, '_storyState.majorVerIdx'))).toBe(100);
    expect(statValue(pathGet(out, '_storyState.isPostScript'))).toBe(true);
    expect(statValue(pathGet(out, '主角信息.是否是漂泊者'))).toBe(true);
    expect(statValue(pathGet(out, '主角信息.性爱状态.是否正在性爱'))).toBe(false);
    expect(statValue(pathGet(out, '主角信息.性爱状态.高潮进度'))).toBe(0);
    expect(statValue(pathGet(out, '女性角色.守岸人.好感度'))).toBe(80);
    // 空容器:{} 保持为对象叶子,[] 包装为成对数组
    expect(pathGet(out, '主角信息.物品栏')).toEqual({});
    expect(statValue(pathGet(out, '女性角色.守岸人.私密资料.性爱日志'))).toEqual([]);
  });
});
