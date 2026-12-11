import { describe, expect, it } from 'vitest';
import {
  analyzeTavernScriptCapabilities,
  buildScriptPanelDocument,
  escapeInlineScriptTag,
  isStandaloneTavernScriptJson,
  summarizeStandaloneTavernScript,
} from './tavernScriptDetect';

describe('tavernScriptDetect', () => {
  it('区分独立酒馆助手脚本 JSON 与标准 ST 聊天预设 JSON', () => {
    const lukeLike = {
      type: 'script',
      enabled: true,
      name: '卢克之光 V11.1',
      content: 'var w = window; w.fetch = wrapped; "/api/backends/chat-completions/generate"; b.attachShadow({mode:"open"}); getPreset("in_use");',
      button: { enabled: false, buttons: [{ name: '🛡 防路由', visible: false }] },
      data: {},
    };
    const stPreset = {
      prompts: [{ identifier: 'main', name: 'Main', content: 'hi' }],
      prompt_order: [{ character_id: 100001, order: [{ identifier: 'main', enabled: true }] }],
      extensions: { tavern_helper: { scripts: [lukeLike] } },
    };

    expect(isStandaloneTavernScriptJson(lukeLike)).toBe(true);
    expect(isStandaloneTavernScriptJson([lukeLike])).toBe(true);
    expect(isStandaloneTavernScriptJson(stPreset)).toBe(false);
    expect(isStandaloneTavernScriptJson({ foo: 'bar' })).toBe(false);
  });

  it('准确识别控制面板 UI、预设读写与 ST fetch 劫持三类能力', () => {
    const cap = analyzeTavernScriptCapabilities(
      'function installFetchHook(){ w.fetch = x; } "/api/backends/chat-completions/generate"; el.attachShadow({mode:"open"}); updatePresetWith("in_use", fn);',
      1,
    );
    expect(cap.hasFetchHook).toBe(true);
    expect(cap.hasPanelUi).toBe(true);
    expect(cap.hasPresetApi).toBe(true);
    expect(cap.tags).toEqual(['含控制面板', '可读写预设', '含 ST 浏览器发包劫持']);

    const summary = summarizeStandaloneTavernScript({
      type: 'script',
      name: '光域调参面板',
      content: 'const d = document.createElement("div"); document.body.appendChild(d); updatePresetWith("in_use", p => p);',
    });
    expect(summary?.name).toBe('光域调参面板');
    expect(summary?.scriptCount).toBe(1);
    expect(summary?.capabilities.hasPanelUi).toBe(true);
    expect(summary?.capabilities.hasPresetApi).toBe(true);
    expect(summary?.capabilities.hasFetchHook).toBe(false);
  });

  it('buildScriptPanelDocument 安全转义 </script> 防止提前闭合，并将顶层代理指向自身可见视口', () => {
    expect(escapeInlineScriptTag('var s = "</script><SCRIPT>";')).toBe('var s = "<\\/script><SCRIPT>";');
    const doc = buildScriptPanelDocument({ name: '测试<面板>', content: 'console.log("</script>");' });
    expect(doc).toContain('<title>测试&lt;面板&gt;</title>');
    expect(doc).toContain('console.log("<\\/script>");');
    expect(doc).toContain('window.__kdParentProxy = window');
  });
});
