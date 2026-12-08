// 渲染面板纯函数测试(阶段五 5b)
import { describe, expect, it } from 'vitest';
import {
  buildRenderDocument,
  isRenderCodeBlock,
  RENDER_PANEL_CHANNEL,
  rewriteViewportHeightUnits,
} from './renderPanel';

describe('isRenderCodeBlock', () => {
  it('含 <html 与 <head/<body 的整页代码块命中', () => {
    expect(isRenderCodeBlock('<!doctype html><html><head>…</head><body>x</body></html>')).toBe(true);
    expect(isRenderCodeBlock('<html>\n<head><title>t</title></head>\n<body>你好</body>\n</html>')).toBe(true);
    expect(isRenderCodeBlock('<html lang="zh"><body>仅 body</body></html>')).toBe(true);
    expect(isRenderCodeBlock('<html><head></head></html>')).toBe(true);
  });

  it('只有 <html 无 <head/<body 不命中', () => {
    expect(isRenderCodeBlock('<html></html>')).toBe(false);
  });

  it('只有 <head 或 <body 无 <html 不命中(普通片段,走 scoped 注入)', () => {
    expect(isRenderCodeBlock('<body>状态栏</body>')).toBe(false);
    expect(isRenderCodeBlock('<head><style>a{}</style></head>')).toBe(false);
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
