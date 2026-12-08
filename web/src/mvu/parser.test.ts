import { describe, it, expect } from 'vitest';
import {
  parseUpdateVariable,
  parseJsValue,
  hasUpdateVariable,
} from './parser';

describe('parseUpdateVariable', () => {
  it('提取并剥离 UpdateVariable 块', () => {
    const text = '正文开头\n<UpdateVariable>\n  <Analysis>判断</Analysis>\n  _.set("user.身份", "旧", "新");//原因\n</UpdateVariable>\n正文结尾';
    const { cleaned, commands } = parseUpdateVariable(text);
    expect(cleaned).not.toContain('UpdateVariable');
    expect(cleaned).toContain('正文开头');
    expect(cleaned).toContain('正文结尾');
    expect(cleaned.trim()).toBe('正文开头\n\n正文结尾'.replace(/\n\n/, '\n\n'));
    expect(commands).toHaveLength(1);
    expect(commands[0].path).toBe('user.身份');
    expect(commands[0].oldValue).toBe('旧');
    expect(commands[0].newValue).toBe('新');
    expect(commands[0].reason).toBe('原因');
  });

  it('解析数字与嵌套路径', () => {
    const text = '<UpdateVariable>_.set("心之所向.好感度", 0, 15);</UpdateVariable>';
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(1);
    expect(commands[0].newValue).toBe(15);
    expect(commands[0].oldValue).toBe(0);
  });

  it('多语句依次解析', () => {
    const text =
      '<UpdateVariable>\n_.set("a.b", 1, 2);\n_.set("c", "x", "y");\n</UpdateVariable>';
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(2);
    expect(commands[0].path).toBe('a.b');
    expect(commands[1].path).toBe('c');
  });

  it('容忍大小写与属性', () => {
    const text = '<updatevariable lang="zh">_.set("a",1,2)</updatevariable>';
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(1);
  });

  it('无块时原样返回', () => {
    const { cleaned, commands } = parseUpdateVariable('普通消息');
    expect(cleaned).toBe('普通消息');
    expect(commands).toHaveLength(0);
  });

  it('块内注释不干扰解析', () => {
    const text =
      '<UpdateVariable>\n// 这是注释\n_.set("a", 1, 2);// 行注释\n/* 块注释 */ _.set("b", 3, 4);\n</UpdateVariable>';
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(2);
    expect(commands[0].reason).toContain('行注释');
  });

  it('字符串内逗号与括号不切分', () => {
    const text = '<UpdateVariable>_.set("名字", "a,b(1)", "c");</UpdateVariable>';
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(1);
    expect(commands[0].newValue).toBe('c');
  });

  it('hasUpdateVariable 快速判断', () => {
    expect(hasUpdateVariable('<UpdateVariable>x</UpdateVariable>')).toBe(true);
    expect(hasUpdateVariable('普通')).toBe(false);
  });

  it('提取块内 <initvar> 段原文(开场白初始化约定)', () => {
    // wuwa 备用开场形态:<UpdateVariable><initvar>YAML</initvar></UpdateVariable>
    const text =
      '开场正文\n<UpdateVariable>\n<initvar>\n当前时间: "第1年 10月13日 周日 14:00"\n好感度: 80\n</initvar>\n</UpdateVariable>\n<StatusPlaceHolderImpl/>';
    const { cleaned, commands, initvar } = parseUpdateVariable(text);
    expect(initvar).toContain('当前时间');
    expect(initvar).toContain('好感度: 80');
    expect(commands).toHaveLength(0); // initvar 段不含 _.set,不产生命令
    expect(cleaned).not.toContain('initvar');
    expect(cleaned).toContain('<StatusPlaceHolderImpl/>');
  });

  it('initvar 与 _.set 命令共存于同一块', () => {
    const text =
      '<UpdateVariable>\n<initvar>\n世界.年分: 2026\n</initvar>\n_.set("a.b", 1, 2);\n</UpdateVariable>';
    const { commands, initvar } = parseUpdateVariable(text);
    expect(initvar).toContain('世界.年分: 2026');
    expect(commands).toHaveLength(1);
    expect(commands[0].path).toBe('a.b');
  });

  it('无 initvar 时字段为 undefined', () => {
    const { initvar } = parseUpdateVariable('<UpdateVariable>_.set("a",1,2)</UpdateVariable>');
    expect(initvar).toBeUndefined();
  });
});

describe('parseJsValue', () => {
  it('字符串字面量(单双引号)', () => {
    expect(parseJsValue("'hi'")).toBe('hi');
    expect(parseJsValue('"hi"')).toBe('hi');
  });
  it('数字/布尔/null', () => {
    expect(parseJsValue('15')).toBe(15);
    expect(parseJsValue('true')).toBe(true);
    expect(parseJsValue('null')).toBe(null);
  });
  it('数组/对象', () => {
    expect(parseJsValue('[1,2,3]')).toEqual([1, 2, 3]);
    expect(parseJsValue('{"a":1}')).toEqual({ a: 1 });
  });
});

describe('parseJsonPatch(酒馆助手格式)', () => {
  it('JSONPatch 块:剥离 + 解析 replace/delta/remove/move', () => {
    const text =
      '正文开头\n<UpdateVariable>\n<Analysis>好感度上升</Analysis>\n<JSONPatch>\n[\n  { "op": "replace", "path": "/心之所向/好感度", "value": 150 },\n  { "op": "delta", "path": "/世界/年分", "value": 1 },\n  { "op": "remove", "path": "/芽衣/旧字段" },\n  { "op": "move", "from": "/a/b", "to": "/a/c" }\n]\n</JSONPatch>\n</UpdateVariable>\n正文结尾';
    const { cleaned, commands } = parseUpdateVariable(text);
    expect(cleaned).not.toContain('UpdateVariable');
    expect(cleaned).toContain('正文开头');
    expect(cleaned).toContain('正文结尾');
    expect(commands).toHaveLength(4);
    expect(commands[0]).toMatchObject({ op: 'set', path: '心之所向.好感度', newValue: 150 });
    expect(commands[1]).toMatchObject({ op: 'delta', path: '世界.年分', newValue: 1 });
    expect(commands[2]).toMatchObject({ op: 'remove', path: '芽衣.旧字段' });
    expect(commands[3]).toMatchObject({ op: 'move', path: 'a.c', from: 'a.b' });
  });

  it('JSONPatch 优先于同块内 _.set(不混用)', () => {
    const text =
      '<UpdateVariable><JSONPatch>[{"op":"replace","path":"/x","value":1}]</JSONPatch>_.set("y", 0, 2);</UpdateVariable>';
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(1);
    expect(commands[0].path).toBe('x');
  });

  it('无 JSONPatch 回落 _.set 解析', () => {
    const text = '<UpdateVariable>_.set("a.b", 1, 2);//原因</UpdateVariable>';
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(1);
    expect(commands[0].path).toBe('a.b');
  });

  it('RFC 6902 add / insert 路由至 insert，仅 delta / addvar 路由至 delta', () => {
    const text = [
      '<UpdateVariable><JSONPatch>',
      '[',
      '  { "op": "add", "path": "/物品/-", "value": "长剑" },',
      '  { "op": "insert", "path": "/物品/0", "value": "盾牌" },',
      '  { "op": "add", "path": "/好感度", "value": 10 },',
      '  { "op": "delta", "path": "/好感度", "value": 5 },',
      '  { "op": "addvar", "path": "/金币", "value": -20 }',
      ']',
      '</JSONPatch></UpdateVariable>',
    ].join('\n');
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(5);
    expect(commands[0]).toMatchObject({ op: 'insert', path: '物品.-', newValue: '长剑' });
    expect(commands[1]).toMatchObject({ op: 'insert', path: '物品.0', newValue: '盾牌' });
    expect(commands[2]).toMatchObject({ op: 'insert', path: '好感度', newValue: 10 });
    expect(commands[3]).toMatchObject({ op: 'delta', path: '好感度', newValue: 5 });
    expect(commands[4]).toMatchObject({ op: 'delta', path: '金币', newValue: -20 });
  });
});

describe('全部 7 种 MVU 文本命令解析', () => {
  it('解析 _.set / _.assign / _.insert / _.add / _.remove / _.unset / _.delete（含 1/2/3 参、嵌套结构与注释）', () => {
    const text = [
      '<UpdateVariable>',
      '<Analysis>示例 _.delete("不该执行") 仅用于思考说明</Analysis>',
      '// _.remove("被注释掉的路径");',
      '/* _.add("块注释内", 99); */',
      '_.set("状态.天气", "晴", "雨"); // 变天',
      '_.assign("背包", "红药水"); // 拾取物品',
      '_.assign("角色", { hp: 80, tags: ["勇者", "法师"], alive: true }); // 深合并',
      '_.assign("角色", "武器", "铁剑"); // 3参设键',
      '_.insert("队列", "末尾项"); // 2参追加',
      '_.insert("队列", 1, { id: 2, text: "a,b(1)" }); // 3参下标插入',
      '_.add("好感度", +5); // 加分',
      '_.add("体力", -12.5); // 消耗',
      '_.remove("背包", "红药水"); // 2参按值删',
      '_.unset("角色", "临时标记"); // 2参删键',
      '_.delete("队列", 0); // 2参按索引删',
      '_.remove("废弃字段"); // 1参删路径',
      'foo_add("忽略非MVU标识符", 1);',
      '</UpdateVariable>',
    ].join('\n');
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(12);
    expect(commands[0]).toMatchObject({ op: 'set', path: '状态.天气', oldValue: '晴', newValue: '雨', reason: '变天' });
    expect(commands[1]).toMatchObject({ op: 'assign', path: '背包', newValue: '红药水', reason: '拾取物品' });
    expect(commands[2]).toMatchObject({
      op: 'assign',
      path: '角色',
      newValue: { hp: 80, tags: ['勇者', '法师'], alive: true },
      reason: '深合并',
    });
    expect(commands[3]).toMatchObject({ op: 'insert', path: '角色.武器', newValue: '铁剑', reason: '3参设键' });
    expect(commands[4]).toMatchObject({ op: 'assign', path: '队列', newValue: '末尾项', reason: '2参追加' });
    expect(commands[5]).toMatchObject({
      op: 'insert',
      path: '队列.1',
      newValue: { id: 2, text: 'a,b(1)' },
      reason: '3参下标插入',
    });
    expect(commands[6]).toMatchObject({ op: 'delta', path: '好感度', newValue: 5, reason: '加分' });
    expect(commands[7]).toMatchObject({ op: 'delta', path: '体力', newValue: -12.5, reason: '消耗' });
    expect(commands[8]).toMatchObject({ op: 'removeItem', path: '背包', newValue: '红药水', reason: '2参按值删' });
    expect(commands[9]).toMatchObject({ op: 'removeItem', path: '角色', newValue: '临时标记', reason: '2参删键' });
    expect(commands[10]).toMatchObject({ op: 'removeItem', path: '队列', newValue: 0, reason: '2参按索引删' });
    expect(commands[11]).toMatchObject({ op: 'remove', path: '废弃字段', newValue: null, reason: '1参删路径' });
  });

  it('不把下一行独立注释偷作上一条语句的 reason，且字符串内伪命令不误切', () => {
    const text = [
      '<UpdateVariable>',
      '_.set("台词", "他说 _.remove(\'x\') 没用");',
      '// 下一行独立注释',
      '_.unset("旧键");',
      '</UpdateVariable>',
    ].join('\n');
    const { commands } = parseUpdateVariable(text);
    expect(commands).toHaveLength(2);
    expect(commands[0]).toMatchObject({ op: 'set', path: '台词', newValue: "他说 _.remove('x') 没用", reason: '' });
    expect(commands[1]).toMatchObject({ op: 'remove', path: '旧键', reason: '' });
  });
});
