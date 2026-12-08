// 渲染面板纯函数测试(阶段五 5b)
import { describe, expect, it } from 'vitest';
import {
  buildRenderDocument,
  isFrontend,
  isRenderCodeBlock,
  RENDER_PANEL_CHANNEL,
  replaceFrontendPreBlocks,
  rewriteViewportHeightUnits,
} from './renderPanel';
import { renderAssistantMessageHtml } from './composables/useMessageItemRender';
import type { UiMessage } from './sseReducer';

describe('isRenderCodeBlock', () => {
  it('含 <html 与 <head/<body 的整页代码块命中', () => {
    expect(isRenderCodeBlock('<!doctype html><html><head>…</head><body>x</body></html>')).toBe(true);
    expect(isRenderCodeBlock('<html>\n<head><title>t</title></head>\n<body>你好</body>\n</html>')).toBe(true);
    expect(isRenderCodeBlock('<html lang="zh"><body>仅 body</body></html>')).toBe(true);
    expect(isRenderCodeBlock('<html><head></head></html>')).toBe(true);
  });

  it('对齐 JSR isFrontend: 含 html> / <head> / <body 任一标记(含裸 body/head 卡)即命中', () => {
    expect(isFrontend('<html></html>')).toBe(true);
    expect(isRenderCodeBlock('<html></html>')).toBe(true);
    expect(isFrontend('<body>状态栏</body>')).toBe(true);
    expect(isRenderCodeBlock('<BODY class="x">状态栏</BODY>')).toBe(true);
    expect(isFrontend('<head><style>a{}</style></head>')).toBe(true);
    expect(isRenderCodeBlock('<head><style>a{}</style></head>')).toBe(true);
    expect(isFrontend('<div>普通片段</div>')).toBe(false);
  });

  it('非 HTML 代码块与空文本不命中', () => {
    expect(isRenderCodeBlock('')).toBe(false);
    expect(isRenderCodeBlock('const x = 1;')).toBe(false);
    expect(isRenderCodeBlock('markdown 普通段落')).toBe(false);
  });
});

describe('buildRenderDocument', () => {
  it('代码块是半截文档时补齐完整 HTML 骨架', () => {
    const doc = buildRenderDocument('<div>面板内容</div>', RENDER_PANEL_CHANNEL, 'n1');
    expect(doc).toContain('<!doctype html>');
    expect(doc).toContain('<html>');
    expect(doc).toContain('<head>');
    expect(doc).toContain('<body');
    expect(doc).toContain('面板内容');
    expect(doc).toContain(`data-kd-render-panel="${RENDER_PANEL_CHANNEL}#n1"`);
  });

  it('已含 <html 的代码块原样保留(含 doctype 时剥离避免重复)', () => {
    const src = '<!doctype html><html><head><title>t</title></head><body>x</body></html>';
    expect(buildRenderDocument(src, RENDER_PANEL_CHANNEL, 'n2')).not.toContain('<!doctype');
    expect(buildRenderDocument('<html><body>x</body></html>', RENDER_PANEL_CHANNEL, 'n2')).toBe('<html><body>x</body></html>');
  });

  it('含 100vh / dvh 高度时改写为 --TH-viewport-height 并注入视口消息桥', () => {
    const src = '<html><head><style>.app{min-height:100vh;max-height:80dvh;line-height:1.5;}</style></head><body style="height: 50vh">hi</body></html>';
    const doc = buildRenderDocument(src, RENDER_PANEL_CHANNEL, 'n-vh');
    expect(doc).toContain('min-height:var(--TH-viewport-height)');
    expect(doc).toContain('max-height:calc(var(--TH-viewport-height) * 0.8)');
    expect(doc).toContain('style="height: calc(var(--TH-viewport-height) * 0.5)"');
    expect(doc).toContain('--TH-viewport-height');
    expect(doc).toContain("d.type==='viewport'");
  });
});

describe('rewriteViewportHeightUnits', () => {
  it('改写 CSS/行内/JS 动态 vh 高度并忽略 line-height 与自定义变量名', () => {
    const input = [
      '<style>',
      '.hero { min-height: 100vh; height: calc(100vh - 40px); max-height: 75svh; }',
      '.keep { line-height: 2vh; --my-height: 100vh; }',
      '</style>',
      '<div style="min-height: 100vh"></div>',
      "<script>el.style.minHeight = '90vh'; el.style.setProperty('height', '100vh');</script>",
    ].join('\n');
    const out = rewriteViewportHeightUnits(input);
    expect(out).toContain('min-height: var(--TH-viewport-height);');
    expect(out).toContain('height: calc(var(--TH-viewport-height) - 40px);');
    expect(out).toContain('max-height: calc(var(--TH-viewport-height) * 0.75);');
    expect(out).toContain('line-height: 2vh;');
    expect(out).toContain('--my-height: 100vh;');
    expect(out).toContain('style="min-height: var(--TH-viewport-height)"');
    expect(out).toContain("el.style.minHeight = 'calc(var(--TH-viewport-height) * 0.9)'");
    expect(out).toContain("el.style.setProperty('height', 'var(--TH-viewport-height)')");
  });
});

describe('Phase 4 (P1-6): 裸 <body> 骨架补齐与多 <pre> 前端面板交错渲染', () => {
  it('buildRenderDocument 包装裸 <body> 与 <head> 不产生嵌套双 body', () => {
    const bareBody = buildRenderDocument('<body><div>裸body卡</div></body>', RENDER_PANEL_CHANNEL, 'nb');
    expect(bareBody).toContain('<!doctype html>');
    expect(bareBody).toContain('<html>');
    expect((bareBody.match(/<body\b/gi) ?? []).length).toBe(1);
    expect(bareBody).toContain('裸body卡');

    const headAndBody = buildRenderDocument('<head><style>.a{height:100vh}</style></head><body>ok</body>', RENDER_PANEL_CHANNEL, 'nh');
    expect((headAndBody.match(/<head\b/gi) ?? []).length).toBe(1);
    expect((headAndBody.match(/<body\b/gi) ?? []).length).toBe(1);
    expect(headAndBody).toContain('var(--TH-viewport-height)');
  });

  it('单条消息多 <pre> 前端代码块与叙事正文交错渲染,非前端代码块保持 <pre>', () => {
    const text = [
      '她推开木门，雨水顺着檐角滴落。',
      '',
      '```html',
      '<body><div class="card-a">状态面板A</div></body>',
      '```',
      '',
      '中间的普通代码示例：',
      '',
      '```js',
      'const keepAsCode = 42;',
      '```',
      '',
      '接着她递过一封信。',
      '',
      '```html',
      '<head><style>.b{color:gold}</style></head><body><button>选项B</button></body>',
      '```',
    ].join('\n');

    const m: UiMessage = { id: 77, role: 'assistant', content: text, extra: {}, streaming: false };
    const html = renderAssistantMessageHtml({
      m,
      text,
      scopeId: 'm77',
      depth: 0,
      scripts: [],
      renderHtml: true,
      scriptAuthorized: false,
      deferHeavyHtml: false,
      charName: '林晚',
      userName: '旅人',
    });

    // 周围叙事正文保留
    expect(html).toContain('她推开木门，雨水顺着檐角滴落。');
    expect(html).toContain('接着她递过一封信。');
    // 两个前端 <pre> 均渲染为 TH-render sv-render-panel
    const panelMatches = html.match(/class="TH-render sv-render-panel"[^>]*data-kd-render-panel="1"/g) ?? [];
    expect(panelMatches).toHaveLength(2);
    expect(html).toContain('id="sv-rp-m77-p0"');
    expect(html).toContain('id="sv-rp-m77-p1"');
    expect(html).toContain('状态面板A');
    expect(html).toContain('选项B');
    // 普通 JS 代码块仍为 <pre><code>
    expect(html).toContain('<pre><code class="language-js">const keepAsCode = 42;');
    // 纯函数 replaceFrontendPreBlocks 直接调用验证
    const direct = replaceFrontendPreBlocks('<p>前</p><pre><code>&lt;body&gt;hi&lt;/body&gt;</code></pre><p>后</p>', (c, i) => `[P${i}:${c}]`);
    expect(direct).toBe('<p>前</p>[P0:<body>hi</body>]<p>后</p>');
  });
});
