import { describe, it, expect } from 'vitest';
import {
  scopeCss,
  applyKeyframeRename,
  buildScopedScriptHtml,
  renderScopedScripts,
  expandReplaceRefs,
  expandDisplayMacros,
  hasStatusPlaceholderScript,
  buildMessageRenderText,
  sanitizeScopedCss,
  sanitizeStyleAttribute,
  extractBodyLoadUrl,
  buildRemoteResourceHtml,
  stableFrameNonce,
  demoteInlineHandlers,
  sanitizeMessageHtml,
  sanitizeVisibleHtml,
  extractScripts,
  stripHiddenPlaceholders,
  isScriptedPageDocument,
  stripDocumentFence,
  buildInlineCardHtml,
  inlineCardNonce,
} from './render';
import { inlineCardPayload, resetInlineCards } from './inlineCardRegistry';
import type { RegexScript } from './api';

describe('scopeCss', () => {
  it('普通规则加前缀', () => {
    const { css } = scopeCss('.a { color: red } .b, .c { x: 1 }', 's1');
    expect(css).toContain('[data-kd-scope="s1"] .a { color: red }');
    expect(css).toContain('[data-kd-scope="s1"] .b, [data-kd-scope="s1"] .c { x: 1 }');
  });

  it('keyframes 重命名并映射', () => {
    const { css, keyframes } = scopeCss('@keyframes pulse-glow { 0% { opacity: 0 } }', 's2');
    expect(keyframes.get('pulse-glow')).toBe('kd-s2-pulse-glow');
    expect(css).toContain('@keyframes kd-s2-pulse-glow');
  });

  it('嵌套 @media 内部规则加前缀', () => {
    const { css } = scopeCss('@media (max-width: 600px) { .x { color: blue } }', 's3');
    expect(css).toContain('[data-kd-scope="s3"] .x');
  });

  it('@font-face 原样保留', () => {
    const { css } = scopeCss("@font-face { font-family: 'X'; src: url(x) }", 's4');
    expect(css).toContain('@font-face');
    expect(css).toContain('url(x)');
  });
});

describe('applyKeyframeRename', () => {
  it('替换 animation 中的名字', () => {
    const map = new Map([['pulse-glow', 'kd-s-pulse-glow']]);
    const out = applyKeyframeRename('.card { animation: pulse-glow 4s infinite }', map);
    expect(out).toContain('animation: kd-s-pulse-glow 4s infinite');
  });

  it('不重复替换已带前缀的 keyframes 定义名', () => {
    const map = new Map([['pulse-glow', 'kd-s-pulse-glow']]);
    const css = '@keyframes kd-s-pulse-glow { from { opacity: 0 } } .card { animation: pulse-glow 1s }';
    const out = applyKeyframeRename(css, map);
    expect(out).toContain('@keyframes kd-s-pulse-glow');
    expect(out).not.toContain('kd-s-kd-s-pulse-glow');
    expect(out).toContain('animation: kd-s-pulse-glow 1s');
  });

  it('@import 内部分号不被切分', () => {
    const { css } = scopeCss(
      "@import url('https://x/font.css?wght@300;400&family=Noto'); .a { color: red }",
      's5',
    );
    expect(css).toContain("@import url('https://x/font.css?wght@300;400&family=Noto');");
    expect(css).toContain('[data-kd-scope="s5"] .a');
  });
});

describe('sanitizeScopedCss', () => {
  it('渲染保真:position/z-index/视口单位等布局声明放行(renderHtml 逐卡信任模型)', () => {
    // 角色卡界面(悬浮球/弹窗/全屏遮罩)依赖这些声明;整段剥掉会让卡片「只有文字没有界面」
    const css = '.x{position:fixed;z-index:999;inset:0;top:0;width:100vw;height:100vh;pointer-events:none;cursor:pointer;content:"x";color:red}';
    const safe = sanitizeScopedCss(css);
    expect(safe).toContain('position: fixed');
    expect(safe).toContain('z-index: 999');
    expect(safe).toContain('top: 0');
    expect(safe).toContain('width: 100vw');
    expect(safe).toContain('pointer-events: none');
    expect(safe).toContain('cursor: pointer');
    expect(safe).toContain('content: "x"');
    expect(safe).toContain('color: red');
  });

  it('仍剥脚本绑定/expression/javascript: 与非白名单 url()', () => {
    const safe = sanitizeScopedCss(
      '.a{behavior:url(x.htc);-moz-binding:url(x.xml#b);width:expression(alert(1));background:url(javascript:alert(1))}' +
      '.b{background:url(http://evil.test/x.png)}' + // http 混合内容不放行
      '.c{background:url(https://cdn.test/x.png);mask:url("data:image/svg+xml;base64,AA")}' +
      '.d{background:url(data:text/html;base64,PGh0bWw)}', // 非 image 的 data: 不放行
    );
    expect(safe).not.toMatch(/behavior|-moz-binding|expression|javascript:/i);
    expect(safe).not.toContain('http://evil.test');
    expect(safe).not.toContain('data:text/html');
    expect(safe).toContain('https://cdn.test/x.png');
    expect(safe).toContain('data:image/svg+xml');
  });

  it('拒绝外部资源和非白名单 at-rule,安全保留 @media/@supports 并递归清洗内部危险声明', () => {
    const safe = sanitizeScopedCss(
      '@import "x"; @font-face{x:y} @media(max-width:600px){.x{color:red;behavior:url(x.htc)}} @keyframes k{from{opacity:0}}',
    );
    expect(safe).not.toMatch(/@import|@font-face|behavior/i);
    expect(safe).toContain('@media(max-width:600px)');
    expect(safe).toContain('color: red');
    expect(safe).toContain('@keyframes k');
  });
});

describe('CSS 注释处理(回归:注释吞掉紧随声明)', () => {
  it('注释写在声明之间时,两侧声明都保留(赛马娘卡 body 纸纹背景)', () => {
    // 作者卡常把说明写在声明之间;旧实现把注释文本并入下一条的属性名 → 整条声明被丢弃
    const css =
      'margin: 0; background-color: #fce8e6; /* 信纸质感 */ background-image: radial-gradient(circle at top left, rgba(255,255,255,0.8) 0%, transparent 100%); font-family: sans-serif;';
    const safe = sanitizeScopedCss(`body{${css}}`);
    expect(safe).toContain('background-color: #fce8e6');
    expect(safe).toContain('background-image: radial-gradient');
    expect(safe).toContain('font-family: sans-serif');
    expect(safe).not.toContain('/*');
  });

  it('注释在属性名前(.select-item 的 gap / .description-box 的 padding)', () => {
    const safe = sanitizeScopedCss(
      '.select-item{display:flex; /* 竖向排列更清爽 */ gap:8px}' +
        '.description-box{border-left:4px solid #f6a192; /* 温柔粉橘边框 */ padding:15px 20px}',
    );
    expect(safe).toContain('gap: 8px');
    expect(safe).toContain('padding: 15px 20px');
  });

  it('注释含花括号时不破坏顶层块切分', () => {
    const safe = sanitizeScopedCss('/* 说明 { 花括号 } */ .a{color:red} .b{color:blue}');
    expect(safe).toContain('.a { color: red }');
    expect(safe).toContain('.b { color: blue }');
  });

  it('引号内的 /* 不被当注释(合法 url 值)', () => {
    const safe = sanitizeScopedCss('.a{background:url("https://a/x/*.png")}');
    expect(safe).toContain('https://a/x/*.png');
  });

  it('无其他声明的纯注释规则被丢弃,不留空壳', () => {
    expect(sanitizeScopedCss('.a{/* 只有注释 */}')).toBe('');
  });

  it('剥注释后安全拦截不回退', () => {
    const safe = sanitizeScopedCss(
      '.a{ /* 说明 */ behavior:url(x.htc)}' +
        '.b{ /* 说明 */ width:expression(alert(1))}' +
        '.c{ /* 说明 */ background:url(javascript:alert(1))}' +
        '.d{ /* 说明 */ background:url(http://evil.test/x.png)}',
    );
    expect(safe).not.toMatch(/behavior|expression|javascript:|evil\.test/i);
  });

  it('style 属性清洗同样剥注释(sanitizeStyleAttribute 共用管线)', () => {
    const safe = sanitizeStyleAttribute('color: red; /* 说明 */ padding: 4px');
    expect(safe).toContain('color: red');
    expect(safe).toContain('padding: 4px');
    expect(safe).not.toContain('/*');
  });
});

describe('buildScopedScriptHtml', () => {
  const script = '```html\n<style>\n.a { color: red }\n@keyframes k { from{opacity:0} to{opacity:1} }\n</style>\n<div class="a">Hi</div>\n<script>window.__x = 1;</script>\n```';

  it('生成作用域容器 + 脚本源码 + 稳定 scopeId', () => {
    const a = buildScopedScriptHtml(script, 'm1');
    const b = buildScopedScriptHtml(script, 'm1');
    expect(a.scopeId).toBe(b.scopeId); // 稳定
    expect(a.html).toContain(`data-kd-scope="k${'m1'}"`);
    expect(a.html).toContain('[data-kd-scope=');
    expect(a.html).toContain('>Hi</div>');
    expect(a.scripts.length).toBe(1);
    expect(a.scripts[0]).toContain('window.__x = 1');
    // 脚本不含 import
    expect(a.scripts[0]).not.toContain('import');
  });

  it('危险 HTML 被清理，但安全 HTML 在未授权 JavaScript 时仍可显示', () => {
    const s = '<style>.a{color:red}</style><div class="a" onclick="steal()"><a href="javascript:steal()">安全文本</a><img src="https://evil.test/a.png"><script>steal()</script></div>';
    const r = buildScopedScriptHtml(s, 'm2');
    expect(r.html).toContain('安全文本');
    // 真实事件处理器属性降级为 data-kd-on*(不在宿主文档执行);javascript: 链接 / 内联脚本清除
    expect(r.html).not.toMatch(/javascript:|<script/i);
    expect(r.html).not.toMatch(/\sonclick=/i);
    expect(r.html).toContain('data-kd-onclick=');
    // https 图片保留(WuWa 开场 Logo 等外链图依赖此能力)
    expect(r.html).toContain('https://evil.test/a.png');
    expect(r.scripts).toEqual(['steal()']);
  });

  it('插图修复:角色卡 scoped HTML 中的 http 图床图片保留(2026-11-06)', () => {
    const s = '<img src="http://img.example/a.png" alt="图">';
    const r = buildScopedScriptHtml(s, 'm-http-img');
    expect(r.html).toContain('src="http://img.example/a.png"');
    expect(r.html).toContain('alt="图"');
  });

  it('危险样式能力被清理:https url 与 position 放行,@import 仍剥除', () => {
    const s = '<style>@import url(https://evil.test/a.css); .a{background:url(https://evil.test/x);position:fixed}</style><div class="a">正文</div>';
    const r = buildScopedScriptHtml(s, 'm3');
    expect(r.html).toContain('正文');
    expect(r.html).not.toMatch(/@import/i);
    // renderHtml 逐卡信任模型:https 外链图与定位声明保留(界面保真所需)
    expect(r.html).toContain('url(https://evil.test/x)');
    expect(r.html).toContain('position: fixed');
  });

  it('style 属性保留且值过声明级清洗(布局保留,危险声明剥除)', () => {
    const s = '<div style="position:fixed;top:10px;behavior:url(x.htc);background:url(http://evil.test/x)">样式文本</div>';
    const r = buildScopedScriptHtml(s, 'm4');
    expect(r.html).toContain('style=');
    // sanitize-html 会重新序列化 style 值(空格可能被规范化),按声明存在性断言
    expect(r.html).toMatch(/position:\s*fixed/);
    expect(r.html).toMatch(/top:\s*10px/);
    expect(r.html).not.toMatch(/behavior|http:\/\/evil\.test/i);
  });
});

describe('renderScopedScripts', () => {
  it('命中脚本返回 html+blocks,未命中返回 null', () => {
    const scripts: RegexScript[] = [
      {
        id: '1',
        script_name: '状态栏',
        find_regex: '<StatusPlaceHolderImpl/>',
        replace_string: '<div class="sb">状态</div>',
        enabled: true,
        // 显示渲染类脚本(非隐藏剥除类),必填字段补 false
        markdown_only: false,
      },
    ];
    const r = renderScopedScripts('前文 <StatusPlaceHolderImpl/> 后文', scripts, 'm9');
    expect(r).not.toBeNull();
    expect(r!.html).toContain('前文');
    expect(r!.html).toContain('状态');
    expect(r!.blocks).toHaveLength(1);

    const none = renderScopedScripts('无命中', scripts, 'm9');
    expect(none).toBeNull();
  });

  it('楼层深度过滤:min_depth 脚本对浅层消息不生效(wuwa 主开场空白回归)', () => {
    // wuwa 卡真实结构:「删除远楼层开场标记」(minDepth=2,空替换串)清理历史楼层的
    // 开场占位符;「鸣潮开场」把当前楼层的占位符渲染成创建界面。深度丢失会让删除
    // 脚本误删当前开场,渲染脚本无匹配 → 空白气泡。
    const scripts: RegexScript[] = [
      {
        id: '1',
        script_name: '删除远楼层开场标记',
        find_regex: '\\[角色创建与故事开场\\]',
        replace_string: '',
        markdown_only: true,
        enabled: true,
        min_depth: 2,
      },
      {
        id: '2',
        script_name: '鸣潮开场',
        find_regex: '\\[角色创建与故事开场\\]',
        replace_string: '<div class="wuwa-panel">创建界面</div>',
        markdown_only: true,
        enabled: true,
      },
    ];
    const MSG = '[角色创建与故事开场]';
    // 当前开场(depth 0/1):删除脚本不适用,渲染脚本命中出界面
    const d0 = renderScopedScripts(MSG, scripts, 'm1', 0);
    expect(d0).not.toBeNull();
    expect(d0!.html).toContain('创建界面');
    const d1 = renderScopedScripts(MSG, scripts, 'm1', 1);
    expect(d1).not.toBeNull();
    // 远楼层(depth >= 2):删除脚本生效,占位符清除后无命中返回 null
    expect(renderScopedScripts(MSG, scripts, 'm1', 2)).toBeNull();
    // max_depth:仅对近楼层生效
    const nearOnly: RegexScript[] = [
      { ...scripts[1], id: '3', max_depth: 1 },
    ];
    expect(renderScopedScripts(MSG, nearOnly, 'm1', 0)).not.toBeNull();
    expect(renderScopedScripts(MSG, nearOnly, 'm1', 2)).toBeNull();
    // 不传 depth:不过滤(兼容旧调用)
    expect(renderScopedScripts(MSG, nearOnly, 'm1')).not.toBeNull();
  });

  it('UpdateVariable 块先剥离再渲染', () => {
    const scripts: RegexScript[] = [
      {
        id: '1',
        script_name: 'x',
        find_regex: 'PH',
        replace_string: '<b>hit</b>',
        enabled: true,
        markdown_only: false,
      },
    ];
    const text = '<UpdateVariable>_.set("a",1,2)</UpdateVariable> PH';
    const r = renderScopedScripts(text, scripts, 'm9');
    if (!r) throw new Error('expected render result');
    expect(r.html).not.toContain('UpdateVariable');
    expect(r.html).not.toContain('_.set');
    expect(r.html).toContain('hit');
  });

  it('状态栏渲染脚本优先于包裹脚本(碧蓝卡场景:ui 手机界面不被「状态栏代码块」吞掉)', () => {
    // 模拟碧蓝卡脚本链:包裹脚本(把占位符包回围栏)排在渲染脚本(整页界面)前
    const wrap: RegexScript = {
      id: '8', script_name: '状态栏代码块',
      find_regex: '<StatusPlaceHolderImpl\\/>',
      replace_string: '```\n<StatusPlaceHolderImpl/>\n```',
      enabled: true,
      markdown_only: false,
    };
    const ui: RegexScript = {
      id: '9', script_name: 'ui',
      find_regex: '<StatusPlaceHolderImpl/>',
      replace_string: '<head><style>.ui-x{color:red}</style></head><body><div class="ui-x">手机界面</div><script>window.__ui = 1</script></body>',
      enabled: true,
      markdown_only: false,
    };
    const r = renderScopedScripts('正文 <StatusPlaceHolderImpl/>', [wrap, ui], 'bl');
    if (!r) throw new Error('expected render result');
    // ui 脚本应命中并渲染界面(而不是被包裹脚本先吞掉)
    expect(r.html).toContain('手机界面');
    expect(r.blocks.some((b) => b.scripts.some((s) => s.includes('window.__ui')))).toBe(true);
    // 包裹脚本不应命中(占位符已被渲染脚本消费),不得残留围栏
    expect(r.html).not.toContain('```');
    expect(r.html).not.toContain('数据');
  });

  it('包裹脚本替换值被清洗后为空 → 不产生空容器', () => {
    // 只有「状态栏代码块」脚本:替换值为围栏包占位符,围栏内标签被白名单丢弃 → 空
    const wrap: RegexScript = {
      id: '8', script_name: '状态栏代码块',
      find_regex: '<StatusPlaceHolderImpl/>',
      replace_string: '```\n<StatusPlaceHolderImpl/>\n```',
      enabled: true,
      markdown_only: false,
    };
    const r = renderScopedScripts('前文 <StatusPlaceHolderImpl/>', [wrap], 'bl2');
    if (!r) throw new Error('expected render result');
    // 正文仍渲染(前文),但不得出现空的 scoped 容器或围栏残留
    expect(r.html).toContain('前文');
    expect(r.html).not.toContain('data-kd-scope');
    expect(r.html).not.toContain('```');
    expect(r.blocks).toHaveLength(0);
  });

  it('隐藏类脚本(markdown_only + 空替换)先剥除 thinking/剧情等块,只留开场剧情', () => {
    const hideThinking: RegexScript = {
      id: '0', script_name: '隐藏thinking', markdown_only: true,
      find_regex: '<thinking>([\\s\\S]*)</thinking>',
      replace_string: '', enabled: true,
    };
    const hidePlot: RegexScript = {
      id: '2', script_name: '隐藏剧情', markdown_only: true,
      find_regex: '<now_plot>([\\s\\S]*)</now_plot>',
      replace_string: '', enabled: true,
    };
    const ui: RegexScript = {
      id: '9', script_name: 'ui', markdown_only: true,
      find_regex: '<StatusPlaceHolderImpl/>',
      replace_string: '<div class="ui-x">手机界面</div>',
      enabled: true,
    };
    const text = '<thinking>给AI看的计划</thinking>\n开场剧情内容 <StatusPlaceHolderImpl/>\n<now_plot>隐藏的剧情指导</now_plot>';
    const r = renderScopedScripts(text, [hideThinking, hidePlot, ui], 'hide');
    if (!r) throw new Error('expected render result');
    // 开场剧情保留,思考块/剧情指导被剥除,界面占位符被 ui 脚本渲染
    expect(r.html).toContain('开场剧情内容');
    expect(r.html).toContain('手机界面');
    expect(r.html).not.toContain('给AI看的计划');
    expect(r.html).not.toContain('隐藏的剧情指导');
    expect(r.html).not.toContain('<thinking');
    expect(r.html).not.toContain('<now_plot');
    // 纯隐藏块场景(无渲染脚本命中)→ null(调用方走 markdown + stripHiddenPlaceholders 路径)
    const r2 = renderScopedScripts('<thinking>x</thinking> 正文', [hideThinking], 'hide2');
    expect(r2).toBeNull();
  });

  it('prompt_only=true 的隐藏脚本(对AI隐藏状态栏)不剥占位符;destructive(!markdown_only && !prompt_only)在无损显示层生效', () => {
    const hideForAi: RegexScript = {
      id: '7', script_name: '对AI隐藏状态栏', markdown_only: false, prompt_only: true,
      find_regex: '<StatusPlaceHolderImpl/>',
      replace_string: '', enabled: true,
    };
    const ui: RegexScript = {
      id: '9', script_name: 'ui', markdown_only: true,
      find_regex: '<StatusPlaceHolderImpl/>',
      replace_string: '<div class="ui-x">手机界面</div>',
      enabled: true,
    };
    const r = renderScopedScripts('正文 <StatusPlaceHolderImpl/>', [hideForAi, ui], 'ph');
    if (!r) throw new Error('expected render result');
    // prompt_only=true 的隐藏脚本不应剥掉占位符;渲染脚本仍渲染界面
    expect(r.html).toContain('手机界面');
    expect(r.html).not.toContain('StatusPlaceHolderImpl');

    // destructive(!markdown_only && !prompt_only) 隐藏脚本在显示层生效
    const destructiveHide: RegexScript = {
      id: '10', script_name: '破坏性清理', markdown_only: false, prompt_only: false,
      find_regex: '/<noise>[\\s\\S]*?<\\/noise>/g',
      replace_string: '', enabled: true,
    };
    const r2 = renderScopedScripts('<noise>杂讯</noise> 正文 <StatusPlaceHolderImpl/>', [destructiveHide, ui], 'ph2');
    if (!r2) throw new Error('expected r2');
    expect(r2.html).toContain('手机界面');
    expect(r2.html).not.toContain('杂讯');
  });
});

describe('expandReplaceRefs', () => {
  it('展开 $1 捕获组与 {{match}}/$0 全匹配(ST 语义)', () => {
    const args = ['12', '12', 0, '前文 12 后文'];
    expect(expandReplaceRefs('<b>$1</b>', args)).toBe('<b>12</b>');
    expect(expandReplaceRefs('{{match}}', args)).toBe('12');
    expect(expandReplaceRefs('[ $0 ]', args)).toBe('[ 12 ]');
  });

  it('不存在的捕获组展开为空串', () => {
    const args = ['x', 'x', 0, 'x'];
    expect(expandReplaceRefs('$2|$9', args)).toBe('|');
  });

  it('展开 $<name> 命名捕获组', () => {
    const args = ['ab', 'a', 'b', 0, 'ab', { first: 'a', second: 'b' }];
    expect(expandReplaceRefs('$<second>$<first>', args)).toBe('ba');
    expect(expandReplaceRefs('$<missing>', args)).toBe('');
  });

  it('$$、$&、$`、$\' 一律字面保留(ST 函数替换语义:非 $n/$<name> 不展开)', () => {
    // wuwa 卡 safeReplace 的模板字面量 `(.*)$\` 此前被 $` 展开吞掉反引号,整个脚本解析失败
    const args = ['12', '12', 2, 'ab12cd'];
    expect(expandReplaceRefs('$$', args)).toBe('$$');
    expect(expandReplaceRefs('$&', args)).toBe('$&');
    expect(expandReplaceRefs('$`', args)).toBe('$`');
    expect(expandReplaceRefs("$'", args)).toBe("$'");
    expect(expandReplaceRefs('new RegExp(`(^\\s*${k}\\s*:)(.*)$`, \'m\')', args)).toBe(
      'new RegExp(`(^\\s*${k}\\s*:)(.*)$`, \'m\')',
    );
  });
});

describe('expandDisplayMacros / 脚本替换串身份宏', () => {
  it('展开 {{user}}/{{char}} 及别名,大小写不敏感', () => {
    const out = expandDisplayMacros('{{user}}对{{CHAR}}说({{user_name}}/{{character_name}})', {
      charName: '守岸人',
      userName: '漂泊者',
    });
    expect(out).toBe('漂泊者对守岸人说(漂泊者/守岸人)');
  });

  it('userName 缺省为「用户」(与后端 content_display 展开一致)', () => {
    expect(expandDisplayMacros('{{user}}档案', { charName: '守岸人' })).toBe('用户档案');
  });

  it('renderScopedScripts:替换串注入的宏在渲染前展开(含 <script> 源码内)', () => {
    // wuwa 状态栏:替换串里 JS 源码含 name: '{{user}}'(sex-monitor),HTML 含 {{user}}档案
    const scripts: RegexScript[] = [
      {
        id: 'st',
        script_name: '[状态栏]MVU浪潮状态栏',
        find_regex: '/<StatusPlaceHolderImpl\\/>/',
        replace_string:
          '<div class="bar">{{user}}档案</div><script>const n = \'{{user}}\';</script>',
        markdown_only: false,
        enabled: true,
      },
    ];
    const out = renderScopedScripts('正文<StatusPlaceHolderImpl/>', scripts, 'm1', 0, {
      charName: '守岸人',
      userName: '漂泊者',
    });
    expect(out).not.toBeNull();
    expect(out!.html).toContain('漂泊者档案');
    expect(out!.html).not.toContain('{{user}}');
    // 脚本块源码内的 '{{user}}' 同样被展开(ST substituteParams 作用于脚本替换后全文)
    expect(out!.blocks[0].scripts.join('\n')).toContain("const n = '漂泊者';");
  });

  it('renderScopedScripts:macros 缺省时保持原样(兼容旧调用)', () => {
    const scripts: RegexScript[] = [
      {
        id: 'st',
        script_name: 'x',
        find_regex: '/<StatusPlaceHolderImpl\\/>/',
        replace_string: '<div>{{user}}档案</div>',
        markdown_only: false,
        enabled: true,
      },
    ];
    const out = renderScopedScripts('正文<StatusPlaceHolderImpl/>', scripts, 'm1', 0);
    expect(out!.html).toContain('{{user}}档案');
  });
});

describe('hasStatusPlaceholderScript', () => {
  const st: RegexScript = {
    id: '1',
    script_name: '状态栏',
    find_regex: '<StatusPlaceHolderImpl/>',
    replace_string: '<div class="sb">卡</div>',
    markdown_only: true,
    enabled: true,
  };

  it('存在启用且有替换串的占位符脚本 → true', () => {
    expect(hasStatusPlaceholderScript([st])).toBe(true);
  });

  it('禁用 / 空替换串 / 不匹配占位符 → false', () => {
    expect(hasStatusPlaceholderScript([{ ...st, enabled: false }])).toBe(false);
    expect(hasStatusPlaceholderScript([{ ...st, replace_string: '' }])).toBe(false);
    expect(hasStatusPlaceholderScript([{ ...st, find_regex: '其他' }])).toBe(false);
    expect(hasStatusPlaceholderScript([])).toBe(false);
  });

  it('大小写不敏感匹配占位符', () => {
    expect(hasStatusPlaceholderScript([{ ...st, find_regex: '<statusplaceholderimpl/>' }])).toBe(true);
  });
});

describe('buildMessageRenderText', () => {
  it('有状态栏 + 有状态栏脚本 → 正文后追加占位符(供脚本命中渲染 HTML 卡片)', () => {
    const out = buildMessageRenderText('正文', '好感度 0→3', true);
    expect(out).toBe('正文\n<StatusPlaceHolderImpl/>');
  });

  it('无状态栏或角色卡无状态栏脚本 → 原样返回正文', () => {
    expect(buildMessageRenderText('正文', null, true)).toBe('正文');
    expect(buildMessageRenderText('正文', '好感度 0→3', false)).toBe('正文');
    expect(buildMessageRenderText('正文', '', true)).toBe('正文');
  });

  it('正文已含占位符(备用开场自带界面)时不再追加,避免双卡片重复渲染', () => {
    const out = buildMessageRenderText('正文 <StatusPlaceHolderImpl/>', '好感度 0→3', true);
    expect(out).toBe('正文 <StatusPlaceHolderImpl/>');
  });
});

describe('extractBodyLoadUrl / buildRemoteResourceHtml', () => {
  it("提取 $('body').load('https://…') → URL(吸血鬼卡 first_mes 形态)", () => {
    const t = "```text\r\n<body>\r\n<h1>提示</h1>\r\n<script>  $('body').load('https://files.yuzuki-rii.xyz/bby/v2.1.html')\r\n</script>\r\n</body>\r\n```";
    expect(extractBodyLoadUrl(t)).toBe('https://files.yuzuki-rii.xyz/bby/v2.1.html');
  });

  it('双引号与空白变体也能提取', () => {
    expect(extractBodyLoadUrl('<script> $("body") .load( "https://a.b/c" ) </script>')).toBe('https://a.b/c');
  });

  it('非 https / 非 load 模式 → null', () => {
    expect(extractBodyLoadUrl("<script>$('body').load('http://a.b/c')</script>")).toBeNull();
    expect(extractBodyLoadUrl("<script>$('body').load('javascript:alert(1)')</script>")).toBeNull();
    expect(extractBodyLoadUrl('普通消息无资源界面')).toBeNull();
    expect(extractBodyLoadUrl("$('body').html('https://a.b')")).toBeNull();
  });

  it('资源卡片 HTML 含沙箱 iframe 与新窗口链接,URL 经转义存储', () => {
    const html = buildRemoteResourceHtml('https://files.yuzuki-rii.xyz/bby/v2.1.html', 'test');
    expect(html).toContain('class="sv-resource-card"');
    expect(html).toContain('data-kd-resource-url="' + encodeURIComponent('https://files.yuzuki-rii.xyz/bby/v2.1.html') + '"');
    expect(html).toContain('data-kd-resource-frame="1"');
    expect(html).toContain('sandbox="allow-scripts allow-popups allow-forms allow-modals"');
    expect(html).toContain('referrerpolicy="no-referrer"');
    expect(html).toContain('在新窗口打开');
    // 宽屏切换按钮:作者页游戏界面为全屏设计,沙箱 iframe 的撑满样式进不了宿主
    // 文档,由宿主侧整卡 fixed 撑满补足(点击委托在 ChatWindow)
    expect(html).toContain('data-kd-resource-wide="1"');
    expect(html).not.toContain('data-kd-wide="1"');
    // 不直接用 src 直嵌(作者服务器可能禁止 iframe 嵌入)
    expect(html).not.toContain('src="https://files.yuzuki-rii.xyz');
  });

  it('nonce 按 (url+seed) 稳定派生:同一消息重渲染产出相同 HTML,iframe 不被重建', () => {
    // 回归:早期 nonce 用 Date.now+Math.random,消息 computed 每次重算都产出不同
    // iframe src → v-html 变化 → iframe 重建,资源页(吸血鬼卡 1.25MB)反复重新下载
    const url = 'https://files.yuzuki-rii.xyz/bby/v2.1.html';
    const a = buildRemoteResourceHtml(url, 'm42');
    const b = buildRemoteResourceHtml(url, 'm42');
    expect(a).toBe(b);
    // 不同消息(seed 不同)nonce 必须不同(ready/boot 双向认证按 nonce 隔离)
    const c = buildRemoteResourceHtml(url, 'm43');
    expect(c).not.toBe(a);
    expect(stableFrameNonce(`${url}m42`)).toBe(stableFrameNonce(`${url}m42`));
    expect(stableFrameNonce('a')).not.toBe(stableFrameNonce('b'));
  });

  it('资源卡片 iframe 加载宿主文档且不 lazy(投递时序依赖 iframe 尽快就绪)', () => {
    const html = buildRemoteResourceHtml('https://files.yuzuki-rii.xyz/bby/v2.1.html', 't2');
    expect(html).toContain('src="/resource-frame.html#');
    expect(html).not.toContain('loading="lazy"');
  });
});

describe('sanitizeVisibleHtml(表单控件保留)', () => {
  it('保留开场界面的表单控件与状态属性(WuWa 开场:协议勾选/身份/版本/区域)', () => {
    const html = '<form><label for="a">身份</label>' +
      '<input type="text" id="a" name="custom" placeholder="自定义身份" class="wuwa-input">' +
      '<input type="checkbox" id="agree" checked disabled>' +
      '<select id="ver" class="wuwa-select"><option value="v1" selected>版本一</option><option value="v2">版本二</option></select>' +
      '<textarea id="plot" name="plot" placeholder="补充剧情" rows="3"></textarea>' +
      '<button type="button" onclick="steal()">确认</button></form>';
    const r = buildScopedScriptHtml(`<style>.wuwa-input{color:red}</style>${html}`, 'form1');
    expect(r.html).toContain('type="text"');
    expect(r.html).toContain('placeholder="自定义身份"');
    expect(r.html).toContain('type="checkbox"');
    expect(r.html).toContain('<select');
    expect(r.html).toContain('<option');
    expect(r.html).toContain('<textarea');
    expect(r.html).toContain('>版本一</option>');
    expect(r.html).toContain('<label');
    // 真实事件处理器属性不存在(降级为 data-kd-on*,宿主文档无 inline 执行)
    expect(r.html).not.toMatch(/\sonclick=|\sonchange=|\soninput=/i);
    expect(r.html).toContain('data-kd-onclick=');
  });

  it('事件处理器降级为 data-kd-on*(真实 on* 属性不存活),禁用/勾选状态保留', () => {
    const s = '<input type="checkbox" id="agree" onchange="send()" disabled><select onchange="go()"><option selected>选一</option></select>';
    const r = buildScopedScriptHtml(s, 'form2');
    expect(r.html).not.toMatch(/\sonchange=|\sonclick=|\soninput=/i);
    expect(r.html).toContain('data-kd-onchange=');
    expect(r.html).toContain('disabled');
    expect(r.html).toContain('selected');
  });
});

describe('scopeCss(body/html 根选择器重写)', () => {
  // wuwa 状态栏等作者 CSS 按整文档思维写 `body.theme-blue .x`(实测 35 处):
  // 直接加祖先前缀会变成 `[scope] body.x` 永不命中,状态栏大面积掉样式。
  // 作用域容器即「文档根」,前导 body/html 须重写为容器自身。
  it('body 开头的选择器重写为作用域容器(类链落到容器)', () => {
    const { css } = scopeCss('body.theme-blue .tide-card { color: red; }', 'sc1');
    expect(css).toContain('[data-kd-scope="sc1"].theme-blue .tide-card');
    expect(css).not.toContain(' body.theme-blue');
  });

  it('裸 body 与 html body 前缀映射为容器;body 后代/子代保持组合器', () => {
    const { css } = scopeCss('body { margin: 0; } html body > .x { top: 0; } body .y { left: 0; }', 'sc2');
    expect(css).toContain('[data-kd-scope="sc2"] {');
    expect(css).toContain('[data-kd-scope="sc2"] > .x');
    expect(css).toContain('[data-kd-scope="sc2"] .y');
  });

  it('非 body 选择器与普通单词(如 bodyshop)不受影响', () => {
    const { css } = scopeCss('.card { color: blue; } bodyshop { top: 1px; }', 'sc3');
    expect(css).toContain('[data-kd-scope="sc3"] .card');
    expect(css).toContain('[data-kd-scope="sc3"] bodyshop');
  });

  it('@media 内的 body 选择器同样重写', () => {
    const { css } = scopeCss('@media (max-width: 600px) { body.dark .p { color: #fff; } }', 'sc4');
    expect(css).toContain('[data-kd-scope="sc4"].dark .p');
  });
});

describe('demoteInlineHandlers(inline 事件降级桥)', () => {
  // wuwa 状态栏 72 处 onclick(switchTab 等):sanitizeVisibleHtml 会剥真实 on* 属性,
  // 降级为 data-kd-on* 后可存活,宿主绑监听转发沙箱求值(沙箱 CSP 含 unsafe-eval)。
  it('on* 属性改写为 data-kd-on*,单双引号与裸值均覆盖', () => {
    const html = demoteInlineHandlers(
      `<button onclick="switchTab('a',this)">x</button><div onmouseover='h()'>y</div><span oninput=g()>z</span>`,
    );
    expect(html).toContain(`data-kd-onclick="switchTab('a',this)"`);
    expect(html).toContain('data-kd-onmouseover="h()"');
    expect(html).toContain('data-kd-oninput="g()"');
    expect(html).not.toContain(' onclick=');
  });

  it('属性内的引号转义为 &quot;,避免截断属性串', () => {
    const html = demoteInlineHandlers(`<b onclick="x(&quot;v&quot;)">t</b>`);
    expect(html).toContain('data-kd-onclick="x(&quot;v&quot;)"');
  });

  it('文本中的 on 字样(非属性)不误伤', () => {
    const html = demoteInlineHandlers(`<p>click the button</p><div class="onion">t</div>`);
    expect(html).toContain('<div class="onion">');
    expect(html).not.toContain('data-kd-');
  });

  it('经 buildScopedScriptHtml 管线后 data-kd-on* 存活过白名单', () => {
    const { html } = buildScopedScriptHtml(
      '```html\n<div><button onclick="go(this)">go</button></div>\n```',
      'dm1',
    );
    expect(html).toContain('data-kd-onclick="go(this)"');
    expect(html).not.toContain(' onclick=');
  });

  it('赛马娘卡形态:select onchange / input oninput / button onclick 全部降级存活,尾部脚本被提取', () => {
    // 实景:该卡首楼 HTML 由 regex 替换串给出(含内联事件 + 尾部 <script> 定义
    // updateDictDesc/submitCreation)。此处锁定入口链:三类事件降级为 data-kd-on* 且
    // 过白名单存活,脚本正文被 extractScripts 收入 scripts[](供沙箱求值)。
    const cardHtml = [
      '```html',
      '<!DOCTYPE html><html><head><style>#scroll-container{position:relative}</style></head><body>',
      '<select id="identity-select" onchange="updateDictDesc(\'identity\', this.value)">',
      '<option value="">—</option><option value="trainer1">训练员</option></select>',
      '<input type="text" id="identity-custom-input" oninput="updateDictDesc(\'identity\', \'custom\')">',
      '<div class="description-box" id="identity-desc-box">欢迎</div>',
      '<button class="start-btn" onclick="submitCreation()">开始你的特雷森物语</button>',
      '<script>function submitCreation(){return getSelectedOrCustomText("identity-select","identity-custom-input");}</script>',
      '</body></html>',
      '```',
    ].join('\n');
    const scoped = buildScopedScriptHtml(cardHtml, 'uma1');
    expect(scoped.html).toContain('data-kd-onchange=');
    expect(scoped.html).toContain('data-kd-oninput=');
    expect(scoped.html).toContain('data-kd-onclick="submitCreation()"');
    // 真实 on* 属性一律不存活(宿主文档绝不执行卡内 inline 代码)
    expect(scoped.html).not.toMatch(/\son(change|input|click)=/);
    // 表单控件与 id 保留(脚本经 getElementById/#id 定位)
    expect(scoped.html).toContain('id="identity-select"');
    expect(scoped.html).toContain('id="identity-desc-box"');
    // 尾部脚本被提取进 scripts[](沙箱执行面)
    expect(scoped.scripts.join('\n')).toContain('function submitCreation()');
  });
});

describe('sanitizeMessageHtml(酒馆式消息白名单,RPFLOW 提交 3)', () => {
  it('结构标签放行:details/summary、表格、标题、列表、引用、代码', () => {
    const html = sanitizeMessageHtml(
      '<details open><summary>面板</summary><table><tr><th colspan="2">属性</th></tr><tr><td>体力</td><td>80</td></tr></table></details>' +
        '<h2>标题</h2><ul><li>项</li></ul><dl><dt>词</dt><dd>解</dd></dl>' +
        '<blockquote>引</blockquote><pre><code>x=1</code></pre><hr>',
    );
    expect(html).toContain('<details open>');
    expect(html).toContain('<summary>面板</summary>');
    expect(html).toContain('<table>');
    expect(html).toContain('colspan="2"');
    expect(html).toContain('<h2>标题</h2>');
    expect(html).toContain('<li>项</li>');
    expect(html).toContain('<dt>词</dt>');
    expect(html).toContain('<blockquote>引</blockquote>');
    expect(html).toContain('<pre><code>x=1</code></pre>');
    expect(html).toContain('<hr />');
  });

  it('P1-1 非正则内联 HTML:保留清洗后 style、安全 class/id 与作用域化 <style>,严格剥离危险属性与脚本', () => {
    const html = sanitizeMessageHtml(
      '<style>.card{color:red;behavior:url(x.htc)}</style>' +
        '<div style="color:red;width:expression(alert(1))" class="card" id="box1" onclick="bad()" srcdoc="<script>1</script>" data-kd-onclick="evil()">内容</div>' +
        '<span style="font-size:18px;background:url(http://evil.test/x.png)">行内</span>',
      'm42',
    );
    expect(html).toContain('data-kd-scope="km42"');
    expect(html).toContain('[data-kd-scope="km42"] .card { color: red }');
    expect(html).not.toMatch(/behavior|expression|evil\.test/i);
    expect(html).toContain('class="card"');
    expect(html).toContain('id="box1"');
    expect(html).toMatch(/style="color:\s*red"/);
    expect(html).toMatch(/style="font-size:\s*18px"/);
    expect(html).not.toContain('onclick');
    expect(html).not.toContain('srcdoc');
    expect(html).not.toContain('data-kd-onclick');
    expect(html).toContain('内容');
    expect(html).toContain('行内');
  });

  it('XSS 向量:script/事件/javascript 协议/未知标签全部丢弃', () => {
    expect(sanitizeMessageHtml('<script>alert(1)</script>正文')).not.toContain('script');
    const img = sanitizeMessageHtml('<img src=x onerror=alert(1)>');
    expect(img).not.toContain('onerror');
    const a = sanitizeMessageHtml('<a href="javascript:alert(1)">链接</a>');
    expect(a).not.toContain('javascript:');
    expect(a).toContain('链接');
    const iframe = sanitizeMessageHtml('<iframe src="https://evil.example"></iframe>后');
    expect(iframe).not.toContain('iframe');
    expect(iframe).toContain('后');
    // 未知标签(卡片自定义)按 discard 丢弃,文本内容保留
    const custom = sanitizeMessageHtml('<MyWidget>部件</MyWidget>');
    expect(custom).not.toContain('<MyWidget>');
    expect(custom).toContain('部件');
  });

  it('<StatusBlock> 映射为 div.sv-status-block(原属性全丢,大小写不敏感)', () => {
    const html = sanitizeMessageHtml('<StatusBlock style="color:red" onclick="x()">体力:80</StatusBlock>');
    expect(html).toContain('<div class="sv-status-block">体力:80</div>');
    expect(html).not.toContain('style=');
    expect(html).not.toContain('onclick');
    expect(sanitizeMessageHtml('<statusblock>a</statusblock>')).toContain('class="sv-status-block"');
  });

  it('P1-1 class 保留安全自定义类名,同时仍严剥 data-kd-* 与事件属性', () => {
    const html = sanitizeMessageHtml('<div class="sv-status-block custom-badge" data-kd-resource="1" onmouseover="x()">x</div>');
    expect(html).toContain('class="sv-status-block custom-badge"');
    expect(html).not.toContain('data-kd-resource');
    expect(html).not.toContain('onmouseover');
  });

  it('a:仅 https 保留 + 新窗口属性;img:data:/https:/http(2026-11-06 插图修复)', () => {
    const a = sanitizeMessageHtml('<a href="https://example.com/x" title="t">链接</a>');
    expect(a).toContain('href="https://example.com/x"');
    expect(a).toContain('target="_blank"');
    expect(a).toContain('rel="noopener noreferrer"');
    // http 被拒(scheme 白名单仅 https)
    expect(sanitizeMessageHtml('<a href="http://example.com">x</a>')).not.toContain('href=');
    expect(sanitizeMessageHtml('<img src="data:image/png;base64,AAA" alt="a">')).toContain('data:image/png');
    expect(sanitizeMessageHtml('<img src="https://example.com/a.png" width="120">')).toContain('width="120"');
    // http 图床插图保留(2026-11-06 实机取证:此前被白名单丢弃,表现为「插图消失」)
    expect(sanitizeMessageHtml('<img src="http://example.com/a.png">')).toContain('src="http://example.com/a.png"');
    // 其他危险协议仍拒
    expect(sanitizeMessageHtml('<img src="javascript:alert(1)">')).not.toContain('src=');
  });

  it('注释剥除;s 标签放行(删除线卡片常用)', () => {
    expect(sanitizeMessageHtml('a<!-- 隐藏 -->b')).toBe('ab');
    expect(sanitizeMessageHtml('原价<s>99</s>现价')).toContain('<s>99</s>');
  });

  it('C2: display:none 隐藏 AI 指导块在剥 style 前整块移除,不泄露正文', () => {
    const raw =
      '可见正文<div style="display: none;"><p>这是给AI看的指导</p><div>嵌套秘密</div></div>后文' +
      '<span style="color:red; display:none !important;">密语</span>';
    const out = sanitizeMessageHtml(raw);
    expect(out).toContain('可见正文');
    expect(out).toContain('后文');
    expect(out).not.toContain('给AI看的指导');
    expect(out).not.toContain('嵌套秘密');
    expect(out).not.toContain('密语');
  });

  it('C2: 保护独立占位标签 <USER>/<user> 不被 discard 吞掉(宅女日志)', () => {
    const out = sanitizeMessageHtml('<p>欢迎回来，<USER>！你好 <user>。</p>');
    expect(out).toContain('&lt;USER&gt;');
    expect(out).toContain('&lt;user&gt;');
  });
});

describe('C1/C2 社区卡渲染与白名单兼容', () => {
  it('C1a: extractScripts 跳过 text/plain、application/json 数据脚本,并剥离 export', () => {
    const html =
      '<script class="polar-raw-data" type="text/plain">选项A\n<img onerror=alert(1)></script>' +
      '<script type="application/json">{"k":1}</script>' +
      '<script type="text/javascript">import { z } from "zod"; export const run = () => 1;</script>';
    const scripts = extractScripts(html);
    const expected =
      'const {z}=(globalThis.__kdImportShim?globalThis.__kdImportShim("zod"):{}); const run = () => 1;';
    expect(scripts).toHaveLength(1);
    expect(scripts[0]).toBe(expected);

    const scoped = buildScopedScriptHtml(html, 'inert1');
    expect(scoped.scripts).toEqual([expected]);
    expect(scoped.html).not.toContain('<script');
    expect(scoped.html).toContain('class="polar-raw-data"');
    expect(scoped.html).toContain('data-kd-raw-script="1"');
    expect(scoped.html).toMatch(/display:\s*none/);
    // 内容经 HTML 转义,无 XSS 执行面
    expect(scoped.html).toContain('&lt;img onerror=alert(1)&gt;');
  });

  it('C1b: 行内词替换保持单一连续段落,不拆出块级 <div data-kd-scope>(赛马娘 牡蛎/baka)', () => {
    const scripts: RegexScript[] = [
      { id: '1', script_name: '牡蛎', find_regex: '/不行了/g', replace_string: '牡蛎', markdown_only: true, enabled: true },
      { id: '2', script_name: 'baka', find_regex: '/笨蛋/g', replace_string: 'baka', markdown_only: true, enabled: true },
    ];
    const r = renderScopedScripts('我真的不行了，你这个笨蛋！', scripts, 'uma');
    expect(r).not.toBeNull();
    expect(r?.html.trim()).toBe('<p>我真的牡蛎，你这个baka！</p>');
    expect(r?.html).not.toContain('data-kd-scope');
    expect(r?.blocks).toHaveLength(0);
  });

  it('C1b: 行内 HTML 替换保留在段落内且清洗危险属性', () => {
    const scripts: RegexScript[] = [
      {
        id: '1',
        script_name: '高亮',
        find_regex: '/关键/g',
        replace_string: '<span class="hl" style="color:red">关键</span>',
        markdown_only: true,
        enabled: true,
      },
    ];
    const r = renderScopedScripts('这是一段关键文本。', scripts, 'hl1');
    expect(r).not.toBeNull();
    expect(r?.html).toMatch(/^<p>这是一段<span class="hl" style="color:red">关键<\/span>文本。<\/p>\s*$/);
  });

  it('C1c: prompt_only=true 且 markdown_only=false 的脚本在显示层与 stripHiddenPlaceholders 中跳过', () => {
    const scripts: RegexScript[] = [
      {
        id: 'p1',
        script_name: '仅提示词替换',
        find_regex: '/正文/g',
        replace_string: 'AI专用',
        markdown_only: false,
        prompt_only: true,
        enabled: true,
      },
      {
        id: 'p2',
        script_name: '对AI隐藏小剧场',
        find_regex: '/<theater>[\\s\\S]*?<\\/theater>/g',
        replace_string: '',
        markdown_only: false,
        prompt_only: true,
        enabled: true,
      },
    ];
    expect(renderScopedScripts('这是正文', scripts, 'po1')).toBeNull();
    expect(stripHiddenPlaceholders('主文<theater>剧场</theater>', scripts)).toContain('剧场');
  });

  it('C2: sanitizeVisibleHtml 保留安全静态 SVG(含 viewBox/linearGradient)与 button[disabled],拒绝危险 SVG 标签', () => {
    const input =
      '<svg viewBox="0 0 24 24" width="24" height="24" xmlns="http://www.w3.org/2000/svg">' +
      '<defs><linearGradient id="g1"><stop offset="0%" stop-color="#fff"/></linearGradient></defs>' +
      '<path d="M0 0 L10 10" fill="url(#g1)" stroke="#000" stroke-width="2"/>' +
      '<use href="#ok-icon"/><use href="https://evil.test/x.svg#a"/>' +
      '<foreignObject><div>evil</div></foreignObject><script>alert(1)</script><animate attributeName="x"/>' +
      '</svg><button type="button" disabled value="v1">不可点</button>';
    const out = sanitizeVisibleHtml(input);
    expect(out).toContain('<svg ');
    expect(out).toContain('viewBox="0 0 24 24"');
    expect(out).toContain('<linearGradient id="g1">');
    expect(out).toContain('<path d="M0 0 L10 10"');
    expect(out).toContain('<use href="#ok-icon"');
    expect(out).not.toContain('evil.test');
    expect(out).not.toMatch(/<foreignObject|<script|<animate/i);
    expect(out).toContain('<button type="button" disabled value="v1">不可点</button>');
  });
});

const PAGE_DOC =
  '```html\n' +
  '<!DOCTYPE html>\n<html><head><style>.stage{max-width:940px}</style></head>\n' +
  '<body><div class="stage" id="st">档案</div>\n' +
  "<script>document.getElementById('st').classList.add('ready')</script></body></html>\n" +
  '```';

function pageScript(): RegexScript[] {
  return [
    {
      id: 'p1',
      script_name: '欢迎页面',
      find_regex: '<StartPage/>',
      replace_string: PAGE_DOC,
      markdown_only: false,
      enabled: true,
    },
  ];
}

describe('isScriptedPageDocument', () => {
  it('完整文档 + <script> 才算整页脚本卡(围栏先剥)', () => {
    expect(isScriptedPageDocument(PAGE_DOC)).toBe(true);
    expect(isScriptedPageDocument(PAGE_DOC.replace(/^```html\n/, ''))).toBe(true);
  });

  it('只有片段/没有脚本的替换串不命中(普通状态栏仍走内联作用域路径)', () => {
    expect(isScriptedPageDocument('<div class="sb"><script>1</script></div>')).toBe(false);
    expect(isScriptedPageDocument('<!DOCTYPE html><html><body><p>hi</p></body></html>')).toBe(false);
    expect(isScriptedPageDocument('')).toBe(false);
  });

  it('只有 <head> 片段的整页卡也命中(露出日记-0615)', () => {
    const frag = '```html\n<head><script type="module">const e=Vue;</script></head><body><div id="app"></div></body>\n```';
    expect(isScriptedPageDocument(frag)).toBe(true);
    expect(isScriptedPageDocument('<style>.a{}</style><div class="sb"><script>1</script></div>')).toBe(false);
  });

  it('文档壳标记只在开头一段里找(后面的 <head> 不算)', () => {
    const s = `<div class="sb"><script>const tpl = 1;</script></div>${'x'.repeat(4200)}<head></head>`;
    expect(isScriptedPageDocument(s)).toBe(false);
  });

  it('围栏前带作者分隔符时只取围栏内的文档(圣像之下 RE 的 `====`)', () => {
    const s = '====\n```html\n<!DOCTYPE html><html><body><p>x</p></body></html>\n```';
    expect(stripDocumentFence(s).startsWith('<!DOCTYPE html>')).toBe(true);
    expect(stripDocumentFence(s)).not.toContain('====');
    expect(isScriptedPageDocument(`====\n${PAGE_DOC}`)).toBe(true);
    expect(stripDocumentFence('说明如下\n```js\nlet a = 1;\n```')).toContain('说明如下');
  });
});

describe('buildInlineCardHtml', () => {
  it('产出隔离文档壳:同源 iframe + 稳定 nonce,且无第三方域名确认面', () => {
    const html = buildInlineCardHtml('m7-0');
    expect(html).toContain('sv-inline-card');
    expect(html).toContain('data-kd-resource="1"');
    expect(html).toContain('data-kd-inline-card="1"');
    expect(html).toContain('sandbox="allow-scripts allow-popups allow-forms allow-modals"');
    expect(html).toContain('src="/resource-frame.html#');
    expect(html).not.toContain('在新窗口打开');
    expect(html).toBe(buildInlineCardHtml('m7-0'));
    expect(inlineCardNonce('m7-0')).not.toBe(inlineCardNonce('m7-1'));
  });
});

describe('renderScopedScripts:整页脚本卡的隔离文档路径', () => {
  const remotePage = (code: string) => ['```', '<body>', '<script>', code, '</script>', '</body>', '```'].join('\r\n');
  const url = 'https://cdn.example.org/cards/status.html?v=2';
  const load = `$('body').load('${url}')`;
  const renderPage = (template: string, mode: boolean | 'passive' = true) =>
    renderScopedScripts('前言 <StartPage/> 后记', [{ ...pageScript()[0], replace_string: template }],
      'remote', 0, { placement: 2, charName: 'status' }, mode);

  it('已授权的正则只加载远程正文时，保留前后文并交给已有的域名确认流程', () => {
    resetInlineCards();
    for (const code of [load, `$("body") .load( "${url}" );`]) {
      const result = renderPage(remotePage(code));
      expect(result?.html).toContain('data-kd-resource-url="' + encodeURIComponent(url) + '"');
      expect(result?.html).not.toContain('data-kd-inline-frame');
      expect(result?.html).toContain('前言');
      expect(result?.html).toContain('后记');
      expect(result?.blocks).toHaveLength(0);
      expect(inlineCardPayload(inlineCardNonce('remote-0'))).toBeUndefined();
    }
  });

  it('未授权、已撤销及禁用的正则不能创建远程资源入口', () => {
    for (const mode of ['passive', false] as const) {
      expect(renderPage(remotePage(load), mode)?.html ?? '').not.toContain('data-kd-resource-url=');
    }
    expect(renderScopedScripts('<StartPage/>', [{
      ...pageScript()[0], enabled: false, replace_string: remotePage(load),
    }], 'remote', 0, { placement: 2 }, true)).toBeNull();
  });

  it('局部加载、混合页面、示例、动态地址和非 HTTPS 地址保留在内联文档中', () => {
    for (const template of [
      remotePage(load.replace('body', '#status')),
      remotePage(`// ${load}`),
      remotePage(`${load}; init()`),
      remotePage(load).replace('<body>', '<body><button>菜单</button>'),
      remotePage(load).replace('status', '{{char}}'),
      remotePage(load).replace('status', '$0'),
      remotePage(load).replace('https:', 'http:'),
    ]) {
      const html = renderPage(template)?.html;
      expect(html).not.toContain('data-kd-resource-url=');
      expect(html).toContain('data-kd-inline-frame');
    }
  });

  it('framePages 打开时产出 iframe 壳、文档登记待投递、不产生镜像脚本块', () => {
    resetInlineCards();
    const r = renderScopedScripts('正文 <StartPage/>', pageScript(), 'm7', 0, undefined, true);
    if (!r) throw new Error('framePages 路径不应返回 null');
    expect(r.html).toContain('sv-inline-card');
    expect(r.html).not.toContain('data-kd-scope');
    expect(r.blocks).toHaveLength(0);
    const payload = inlineCardPayload(inlineCardNonce('m7-0'));
    if (!payload) throw new Error('framePages 路径必须登记待投递文档');
    expect(payload.html).toContain('id="st"');
    expect(payload.html.startsWith('<!DOCTYPE html>')).toBe(true);
  });

  it('明确未授权或已撤销时整页脚本模板只显示静态预览，保留叙事和捕获内容', () => {
    const card = { ...pageScript()[0], find_regex: '<StartPage>([^<]+)</StartPage>',
      replace_string: PAGE_DOC.replace('档案', '<img src="https://images.invalid/fold.png" alt="封面">档案 $1') };
    const launch = (allowed: boolean) => renderScopedScripts('这是旁白。<StartPage>海风</StartPage>', [card], 'm72', 0,
      { placement: 2 }, allowed ? true : 'passive');
    resetInlineCards();
    for (const allowed of [false, true, false]) {
      const result = launch(allowed);
      if (!result) throw new Error('整页模板应匹配');
      expect(result.html).toContain('这是旁白');
      expect(result.blocks).toHaveLength(0);
      if (allowed) {
        expect(result.html).toContain('data-kd-inline-frame');
        expect(inlineCardPayload(inlineCardNonce('m72-0'))?.html).toContain('档案 海风');
      } else {
        expect(result.html).toContain('data-kd-static-body');
        expect(result.html).toContain('sandbox=""');
        expect(result.html).toContain('default-src');
        expect(result.html).not.toContain('allow-scripts');
        expect(result.html).not.toContain('<img src="https://images.invalid');
        expect(result.html).toContain('档案 海风');
      }
    }
  });

  it('普通插图仍按既有 HTML 兼容规则内联显示', () => {
    const picture = { ...pageScript()[0],
      replace_string: '<div><img src="https://images.invalid/plain.png" alt="普通图"></div>' };
    const result = renderScopedScripts('<StartPage/>', [picture], 'm73', 0, { placement: 2 }, 'passive');
    expect(result?.html).toContain('<img src="https://images.invalid/plain.png"');
    expect(result?.html).not.toContain('data-kd-static-body');
  });

  it('framePages 关闭时维持原内联渲染(未授权 = 不动作者脚本)', () => {
    resetInlineCards();
    const r = renderScopedScripts('正文 <StartPage/>', pageScript(), 'm7', 0);
    if (!r) throw new Error('内联路径不应返回 null');
    expect(r.html).toContain('data-kd-scope');
    expect(r.html).not.toContain('sv-inline-card');
    expect(r.blocks).toHaveLength(1);
    expect(r.blocks[0].scripts.length).toBeGreaterThan(0);
    expect(inlineCardPayload(inlineCardNonce('m7-0'))).toBeUndefined();
  });

  it('小猫之神预设正则链(思维链标签转义 + 思维链折叠 2.5)把 <think_nya> 折叠进隔离文档壳且不泄露原始标签', () => {
    resetInlineCards();
    const meowScripts = [
      {
        id: 'esc',
        script_name: '思维链标签转义',
        find_regex: '/<(?<tag>(?!\\/?(?:think_nya|report_nya)~?>)[^<>]+)>(?=(?:(?!<\\/?(?:think_nya|report_nya)~?>)[\\s\\S])*<\\/(?:think_nya|report_nya)~?>)/g',
        replace_string: '&lt;&#8203;$<tag>&gt;',
        trim_strings: [],
        placement: [2],
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        min_depth: null,
        max_depth: null,
        substitute_regex: 0,
      },
      {
        id: 'fold',
        script_name: '思维链折叠 2.5 by To: mato',
        find_regex: '/<(?:think_nya|report_nya)~?>([\\s\\S]*?)<\\/(?:think_nya|report_nya)~?>(?:\\s*<!--\\s*<\\/think>\\s*-->)?/g',
        replace_string: '```\n<!DOCTYPE html>\n<html lang="zh-CN"><head><style>.cat-content{max-height:0;overflow:hidden}</style></head><body><div class="cat-collapsible"><div class="cat-content-inner">$1</div></div><script>function toggleCollapsible(){}</script></body></html>\n```',
        trim_strings: [],
        placement: [2],
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        min_depth: null,
        max_depth: null,
        substitute_regex: 0,
      },
    ];
    const msg = '<think_nya>\n喵呜——检查 <inner> 细节\n</think_nya>\n\n正文开始：千夏抬起头。';
    const r = renderScopedScripts(msg, meowScripts, 'm9', 0, { charName: '矢车菊', userName: '千夏', placement: 2 }, true);
    if (!r) throw new Error('应命中思维链折叠脚本');
    expect(r.html).toContain('sv-inline-card');
    expect(r.html).toContain('正文开始：千夏抬起头。');
    expect(r.html).not.toContain('think_nya');
    expect(r.html).not.toContain('KDAI_PH');
    // 思维链标签转义为纯文本就地替换不占占位符，折叠脚本登记在索引 0
    const payload = inlineCardPayload(inlineCardNonce('m9-0'));
    if (!payload) throw new Error('折叠脚本应登记为隔离文档载荷');
    expect(payload.html).toContain('cat-collapsible');
    expect(payload.html).toContain('喵呜——检查');
    expect(payload.html).not.toContain('KDAI_PH');
  });

  it('小猫之神前端综合面板(<template id="raw-data">$1</template>)保留 <options>/<summary>/<comment> 标签并剥除危险脚本', () => {
    resetInlineCards();
    const panelScripts = [
      {
        id: 'oracle',
        script_name: '前端综合面板',
        find_regex: '/((?:<options\\b[^>]*>[\\s\\S]*?<\\/options>|<summary\\b[^>]*>[\\s\\S]*?<\\/summary>|<comment\\b[^>]*>[\\s\\S]*?<\\/comment>)(?:\\s*(?:<options\\b[^>]*>[\\s\\S]*?<\\/options>|<summary\\b[^>]*>[\\s\\S]*?<\\/summary>|<comment\\b[^>]*>[\\s\\S]*?<\\/comment>))*)/gi',
        replace_string: '```html\n<!DOCTYPE html>\n<html lang="zh-CN"><head></head><body><template id="raw-data">$1</template><script>const s=document.getElementById("raw-data").innerHTML;</script></body></html>\n```',
        trim_strings: [],
        placement: [2],
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        min_depth: null,
        max_depth: null,
        substitute_regex: 0,
      },
    ];
    const msg =
      '正文对话。\n\n<options>\n<option>🥰 选项一</option>\n<option onclick="evil()">🚿 选项二</option>\n</options>\n' +
      '<summary>【定格】：总结内容<script>alert(1)</script></summary>\n' +
      '<comment>喵呜点评</template>逃逸尝试</comment>';
    const r = renderScopedScripts(msg, panelScripts, 'm10', 0, { charName: '矢车菊', userName: '千夏', placement: 2 }, true);
    if (!r) throw new Error('应命中前端综合面板脚本');
    expect(r.html).toContain('sv-inline-card');
    expect(r.html).toContain('正文对话。');
    const payload = inlineCardPayload(inlineCardNonce('m10-0'));
    if (!payload) throw new Error('应登记隔离文档载荷');
    // <template id="raw-data"> 内的结构数据标签必须原样保留（不能被转义成 &lt;options&gt;）
    expect(payload.html).toContain('<options>');
    expect(payload.html).toContain('<option>🥰 选项一</option>');
    expect(payload.html).toContain('<summary>【定格】：总结内容</summary>');
    expect(payload.html).toContain('<comment>喵呜点评&lt;/template>逃逸尝试</comment>');
    // 危险脚本与内联事件必须被剥除
    expect(payload.html).not.toContain('alert(1)');
    expect(payload.html).not.toContain('onclick="evil()"');
  });

  it('命中正则脚本后,正文段包裹标签(<game>...</game>)与无脚本 HTML 路径一致被隐藏不裸露', () => {
    resetInlineCards();
    const scripts = [
      {
        id: 'fold',
        script_name: '思维链折叠',
        find_regex: '/<think_nya>([\\s\\S]*?)<\\/think_nya>/g',
        replace_string: '<details><summary>思考</summary>$1</details>',
        trim_strings: [],
        placement: [2],
        enabled: true,
        markdown_only: true,
        prompt_only: false,
      },
    ];
    const msg = '<think_nya>内部思考</think_nya>\n<game>连接在胸前的细银链被手指勾住。</game>';
    const r = renderScopedScripts(msg, scripts, 'm11', 0, { placement: 2 }, true);
    if (!r) throw new Error('应命中思维链脚本');
    expect(r.html).toContain('连接在胸前的细银链被手指勾住。');
    expect(r.html).not.toContain('game');
    expect(r.html).not.toContain('&lt;game&gt;');
  });
});

describe('Phase 4: 单遍顺序正则、原始 flags、run_on_edit 与 <script> 捕获安全', () => {
  it('单遍严格按输入顺序执行:排在渲染脚本后的隐藏脚本不再抢先删除待渲染标签', () => {
    const scripts: RegexScript[] = [
      {
        id: 'render-first',
        script_name: '渲染秘密块',
        find_regex: '/<secret>([\\s\\S]*?)<\\/secret>/g',
        replace_string: '<div class="secret-box">$1</div>',
        markdown_only: true,
        enabled: true,
      },
      {
        id: 'hide-after',
        script_name: '后置兜底清理',
        find_regex: '/<secret>[\\s\\S]*?<\\/secret>/g',
        replace_string: '',
        markdown_only: true,
        enabled: true,
      },
    ];
    const r = renderScopedScripts('<secret>真相</secret>', scripts, 'seq1');
    if (!r) throw new Error('expected render result');
    expect(r.html).toContain('class="secret-box"');
    expect(r.html).toContain('真相');
  });

  it('不强制追加 g flag:作者省略 g 时仅替换首个命中', () => {
    const firstOnly: RegexScript[] = [
      {
        id: 'once',
        script_name: '首项高亮',
        find_regex: '/apple/i',
        replace_string: '<span class="hit">$0</span>',
        markdown_only: true,
        enabled: true,
      },
    ];
    const r = renderScopedScripts('Apple and apple and APPLE', firstOnly, 'flag1');
    if (!r) throw new Error('expected render result');
    const hits = r.html.match(/class="hit"/g) ?? [];
    expect(hits).toHaveLength(1);
    expect(r.html).toContain('<span class="hit">Apple</span> and apple and APPLE');

    const hideOnce: RegexScript[] = [
      {
        id: 'hide-once',
        script_name: '仅隐藏首个标记',
        find_regex: '/\\[X\\]/',
        replace_string: '',
        markdown_only: true,
        enabled: true,
      },
    ];
    expect(stripHiddenPlaceholders('[X] middle [X]', hideOnce)).toBe(' middle [X]');
  });

  it('run_on_edit: isEdit=true 时仅执行标记 run_on_edit / runOnEdit 的脚本', () => {
    const scripts: RegexScript[] = [
      {
        id: 'no-edit',
        script_name: '编辑不触发',
        find_regex: '/AAA/g',
        replace_string: '<b>NO</b>',
        markdown_only: true,
        enabled: true,
        run_on_edit: false,
      },
      {
        id: 'yes-edit',
        script_name: '编辑触发',
        find_regex: '/BBB/g',
        replace_string: '<b>YES</b>',
        markdown_only: true,
        enabled: true,
        run_on_edit: true,
      },
    ];
    const editRes = renderScopedScripts('AAA BBB', scripts, 'ed1', 0, { isEdit: true });
    if (!editRes) throw new Error('expected editRes');
    expect(editRes.html).toContain('AAA');
    expect(editRes.html).toContain('<b>YES</b>');
    expect(editRes.html).not.toContain('<b>NO</b>');
  });

  it('<script> 内 $1 捕获保留 JSON/字符串引号并转义 </script,同时非脚本 HTML 严格保持 F-P0-4 转义', () => {
    resetInlineCards();
    const payloadJson = '{"hp":95,"who":"O\'Brien","xss":"</script><img onerror=alert(1)>"}';
    const script: RegexScript = {
      id: 'sc-cap',
      script_name: '脚本捕获卡',
      find_regex: '/<data>([\\s\\S]*?)<\\/data>/g',
      replace_string:
        '<!DOCTYPE html><html><body>' +
        '<div class="echo">$1</div>' +
        '<script>const obj = JSON.parse(\'$1\'); const raw = `$1`;</script>' +
        '</body></html>',
      markdown_only: true,
      enabled: true,
    };
    const msg = `<data>${payloadJson}</data>`;

    // 1) 内联沙箱模式(framePages=false):blocks[0].scripts[0] 保留可用 JSON/模板字符串且转义 </script
    const inlineRes = renderScopedScripts(msg, [script], 'sc1', 0, undefined, false);
    if (!inlineRes) throw new Error('expected inlineRes');
    const jsCode = inlineRes.blocks[0].scripts[0];
    expect(jsCode).not.toContain('&quot;');
    expect(jsCode).not.toContain('&#39;');
    expect(jsCode.toLowerCase()).not.toContain('</script');
    expect(jsCode).toContain('<\\/script');
    // 真实 V8 求值验证 JSON.parse 与模板字面量均可无错还原原数据
    const evalOut = new Function(`${jsCode}; return { obj, raw };`)() as {
      obj: Record<string, unknown>;
      raw: string;
    };
    expect(evalOut.obj).toEqual(JSON.parse(payloadJson));
    expect(evalOut.raw).toBe(payloadJson);
    // HTML 区域仍严格 HTML 转义(F-P0-4)
    expect(inlineRes.html).toContain('&lt;/script&gt;&lt;img');
    expect(inlineRes.html).not.toContain('<img onerror');

    // 2) 整页隔离文档模式(framePages=true):inlineCardPayload 同样保留 <script> 捕获并转义 </script
    const frameRes = renderScopedScripts(msg, [script], 'sc2', 0, undefined, true);
    expect(frameRes).not.toBeNull();
    const doc = inlineCardPayload(inlineCardNonce('sc2-0'))?.html ?? '';
    const scriptMatch = /<script>([\s\S]*?)<\/script>/i.exec(doc);
    expect(scriptMatch).not.toBeNull();
    expect(scriptMatch![1]).not.toContain('&quot;');
    expect(scriptMatch![1]).not.toContain('&#39;');
    expect(scriptMatch![1]).toContain('<\\/script');
    expect(doc).toContain('<div class="echo">{&quot;hp&quot;:95');
  });
});

describe('Phase 4: 扩展安全 HTML 标签、.custom-* CSS 兼容与安全 @font-face', () => {
  it('sanitizeVisibleHtml 与 sanitizeMessageHtml 均放行扩展安全标签并拦截危险媒体协议', () => {
    const sample =
      '<audio controls src="https://cdn.example/a.mp3"></audio>' +
      '<video controls width="320" height="180"><source src="blob:https://app.local/1" type="video/mp4"></video>' +
      '<source src="data:audio/mp3;base64,AA" type="audio/mpeg">' +
      '<progress value="60" max="100"></progress>' +
      '<meter value="0.7" min="0" max="1" low="0.2" high="0.8" optimum="0.5"></meter>' +
      '<canvas width="120" height="60"></canvas>' +
      '<center><font color="#c00" face="serif" size="3"><ruby>漢<rp>(</rp><rt>かん</rt><rp>)</rp></ruby></font></center>' +
      '<sub>2</sub><sup>3</sup><del>旧</del><ins>新</ins>' +
      '<table><caption>表题</caption><colgroup span="2"><col span="1" width="80"></colgroup><tr><td>值</td></tr></table>' +
      '<audio src="javascript:alert(1)"></audio><video poster="javascript:alert(1)" src="http://insecure.test/v.mp4"></video>';
    for (const fn of [sanitizeVisibleHtml, sanitizeMessageHtml]) {
      const out = fn(sample);
      expect(out).toContain('<audio controls src="https://cdn.example/a.mp3">');
      expect(out).toContain('<video controls width="320" height="180">');
      expect(out).toContain('src="blob:https://app.local/1"');
      expect(out).toContain('src="data:audio/mp3;base64,AA"');
      expect(out).toContain('<progress value="60" max="100">');
      expect(out).toContain('<meter value="0.7" min="0" max="1" low="0.2" high="0.8" optimum="0.5">');
      expect(out).toContain('<canvas width="120" height="60">');
      expect(out).toContain('<center><font color="#c00" face="serif" size="3"><ruby>漢<rp>(</rp><rt>かん</rt><rp>)</rp></ruby></font></center>');
      expect(out).toContain('<sub>2</sub><sup>3</sup><del>旧</del><ins>新</ins>');
      expect(out).toContain('<caption>表题</caption>');
      expect(out).toContain('<colgroup span="2"><col span="1" width="80" /></colgroup>');
      expect(out).not.toContain('javascript:');
      expect(out).not.toContain('http://insecure.test');
    }
  });

  it('scopeCss 为 ST DOMPurify .custom-* 选择器同时输出 .custom-* 与去前缀选择器,且保护 sv-*', () => {
    const { css } = scopeCss(
      '.custom-ag-opt:hover .custom-label { color: gold } .custom-sv-btn { color: red }',
      'sc-c',
    );
    expect(css).toContain('[data-kd-scope="sc-c"] .custom-ag-opt:hover .custom-label');
    expect(css).toContain('[data-kd-scope="sc-c"] .ag-opt:hover .label');
    expect(css).toContain('[data-kd-scope="sc-c"] .custom-sv-btn');
    expect(css).not.toContain('[data-kd-scope="sc-c"] .sv-btn');
  });

  it('sanitizeScopedCss 放行安全 @font-face 并拦截 http/javascript/expression', () => {
    const okHttps = sanitizeScopedCss(
      "@font-face { font-family: 'SerifX'; src: local('Noto Serif'), url('https://cdn.example/s.woff2') format('woff2'); font-weight: 400; font-style: normal; font-display: swap; unicode-range: U+000-5FF; }",
    );
    expect(okHttps).toContain('@font-face');
    expect(okHttps).toContain("font-family: 'SerifX'");
    expect(okHttps).toContain('https://cdn.example/s.woff2');
    expect(okHttps).toContain('font-display: swap');

    const okData = sanitizeScopedCss(
      "@font-face { font-family: 'DataF'; src: url('data:font/woff2;base64,AAA'); } @font-face { font-family: 'AppF'; src: url('data:application/font-woff;base64,BBB'); }",
    );
    expect(okData).toContain('data:font/woff2;base64,AAA');
    expect(okData).toContain('data:application/font-woff;base64,BBB');

    expect(sanitizeScopedCss("@font-face { font-family: 'Bad1'; src: url('javascript:alert(1)'); }")).toBe('');
    expect(sanitizeScopedCss("@font-face { font-family: 'Bad2'; src: url('http://evil.test/f.woff2'); }")).toBe('');
    expect(sanitizeScopedCss("@font-face { font-family: 'Bad3'; src: expression(alert(1)); }")).toBe('');
    expect(sanitizeScopedCss("@font-face { font-family: 'Bad4'; src: url('data:text/html;base64,AA'); }")).toBe('');
  });
});
