import { expect, it } from 'vitest';
import { blankProject, readManifest } from './files';
import { inspectScript } from './diagnostics';

it('只分析真实调用，跳过注释、字符串、正则和复杂动态访问', async () => {
  const manifest = readManifest(blankProject().files);
  const result = await inspectScript([
    '/* mori.missing.invalid() */ const demo = "mori.chat.edit()";',
    'const example = /mori.variables.set[(]/;',
    'mori[group][fn]();',
    'mori.ui.toast("就绪")',
  ].join('\n'), manifest);
  expect(result).toEqual([]);
});

it('标出缺失能力、事件和错误的方法名，拒绝异步语法与模块导入，不执行代码', async () => {
  const manifest = readManifest(blankProject().files);
  const results = await inspectScript([
    'mori.chat.messages();',
    'mori.events.on("message", function(){})',
    'mori.ui.unknown(); mori.debug.elapsed();',
    'mori.variables["setLocal"]("count",1);',
    'mori.media.asset("assets/missing.png");',
    'mori.events.on("action", () => {});',
    'async function go(){}',
    'throw Error("不能执行这段代码");',
  ].join('\n'), manifest);
  expect(results.map(r => r.line)).toEqual([1, 2, 3, 3, 4, 5, 7]);
  expect(results.map(r => r.message).join(' ')).toMatch(/chat.read.*events.*unknown.*debug.*storage.*missing/s);
  const syntax = await inspectScript('import { x } from "./x.js";', manifest);
  expect(syntax[0].severity).toBe('error');
  expect(syntax[0].line).toBe(1);
});
