import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { extractRenderTemplates, parseRenderSlot, stripRenderTagTitle } from './renderTemplates';

function loadSandboxEjsHelpers() {
  const html = readFileSync(
    resolve(__dirname, '../../../server-rs/src/api/resource_frame_template.html'),
    'utf8',
  );
  const start = html.indexOf('function __kdEscapeEjsHtml(');
  const end = html.indexOf('function __kdBuildEjsArgs(');
  expect(start).toBeGreaterThan(0);
  expect(end).toBeGreaterThan(start);
  const snippet = html.slice(start, end);
  const fn = new Function(
    `${snippet}\nreturn { __kdEscapeEjsHtml, __kdStripOuterHtmlFence, __kdCompileEjs };`,
  );
  return fn() as {
    __kdEscapeEjsHtml: (v: unknown) => string;
    __kdStripOuterHtmlFence: (s: string) => string;
    __kdCompileEjs: (tpl: string) => (...args: unknown[]) => Promise<string>;
  };
}

describe('renderTemplates ([RENDER:BEFORE] / [RENDER:AFTER] 提取)', () => {
  it('按大小写不敏感识别 RENDER:BEFORE 与 RENDER:AFTER，忽略普通/GENERATE 条目', () => {
    expect(parseRenderSlot('[RENDER:AFTER]MVU叙事状态界面')).toBe('after');
    expect(parseRenderSlot('  [render:before] 顶部提示')).toBe('before');
    expect(parseRenderSlot('[GENERATE:AFTER]提示词')).toBeNull();
    expect(parseRenderSlot('普通世界书条目')).toBeNull();
    expect(stripRenderTagTitle('[RENDER:AFTER]MVU叙事状态界面', 'after')).toBe('MVU叙事状态界面');
  });

  it('过滤禁用条目，支持数组与对象两种 character_book.entries 结构并按 order 升序排序', () => {
    const result = extractRenderTemplates({
      '0': { uid: 10, comment: '[RENDER:AFTER]后二', content: '<div>B</div>', disable: false, order: 200 },
      '1': { uid: 11, comment: '[RENDER:AFTER]后一', content: '<div>A</div>', enabled: true, order: 50 },
      '2': { uid: 12, comment: '[RENDER:AFTER]已禁用', content: '<div>X</div>', enabled: false, order: 10 },
      '3': { uid: 13, comment: '[RENDER:BEFORE]前置头', content: '<p>H</p>', enabled: true, order: 10 },
      '4': { uid: 14, comment: '普通世界书', content: '设定正文', enabled: true, order: 1 },
    });
    expect(result.before.map((x) => x.title)).toEqual(['前置头']);
    expect(result.after.map((x) => x.title)).toEqual(['后一', '后二']);
    expect(result.hash).toContain('after:11:50:');
  });

  it('沙箱内真实 V8 EJS 编译器完整支持 ?. / ?? / 箭头函数 / async / <%= / <%- / 注释与空输出', async () => {
    const { __kdEscapeEjsHtml, __kdStripOuterHtmlFence, __kdCompileEjs } = loadSandboxEjsHelpers();
    const tpl = [
      '<%# 圣像之下风格 ES2024 EJS 模板 %>',
      '<%',
      "const source = getvar('stat_data', { defaults: {} });",
      "const root = source && typeof source === 'object' && !Array.isArray(source) ? source : {};",
      'const isObject = value => value && typeof value === "object";',
      "const name = isObject(root.user) ? (root.user?.姓名 ?? '未知圣女') : '未知圣女';",
      'const rawHtml = await Promise.resolve("<b>维斯佩拉</b>");',
      '-%>',
      '```html',
      '<div class="mvu-card"><span><%= name %></span><%- rawHtml %></div>',
      '```',
    ].join('\n');
    const compiled = __kdCompileEjs(tpl);
    const getvar = (k: string, opts?: { defaults?: unknown }) =>
      k === 'stat_data' ? { user: { 姓名: '<圣女A>' } } : opts?.defaults;
    const rawOut = await compiled(__kdEscapeEjsHtml, getvar);
    const html = __kdStripOuterHtmlFence(rawOut).trim();
    expect(html).toBe('<div class="mvu-card"><span>&lt;圣女A&gt;</span><b>维斯佩拉</b></div>');

    // 条件不满足输出空串
    const emptyCompiled = __kdCompileEjs('<% if (false) { %><div>hidden</div><% } %>');
    expect((await emptyCompiled(__kdEscapeEjsHtml, getvar)).trim()).toBe('');
  });
});
