import vm from 'node:vm';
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


describe('脚本面板的模块加载', () => {
  async function runPanel(source: string) {
    const doc = buildScriptPanelDocument({ name: '测试面板', shortcut: true, content: source });
    const messages: Array<{ type: string; kind?: string; message?: string }> = [];
    const mounted: unknown[] = [];
    const win: Record<string, unknown> = {
      __kdPost: (m: typeof messages[number]) => messages.push(m),
      __kdImportShim: (name: string) => name === 'zod' ? { z: 42 } : undefined,
      addEventListener() {},
      setTimeout: (fn: () => void, ms: number) => {
        if (ms === 0) { mounted.push(win.ready); fn(); }
        return 1;
      },
      document: { getElementById: () => null, addEventListener() {} },
      MutationObserver: class {},
    };
    win.window = win;
    const ctx = vm.createContext(win);
    for (const script of doc.matchAll(/<script>([\s\S]*?)<\/script>/g)) {
      await new vm.Script(script[1]).runInContext(ctx);
    }
    return { messages, mounted, win, doc };
  }

  it('离线模块绑定和顶层异步初始化完成后，才报告按钮已挂载', async () => {
    const { mounted, messages } = await runPanel(
      "import { z as value } from 'zod'; export const x = await Promise.resolve(value); window.ready=x;",
    );
    expect(mounted).toEqual([42]);
    expect(messages.map(m => m.type)).toEqual(['panel-mounted']);
  });

  it.each([
    "import 'https://example.invalid/MagVarUpdate/main.js';",
    "import { z } from 'zod';import { x } from './unsupported.js';",
    "import {\n x\n} from 'unknown-lib';",
  ])('不支持的模块不请求外链、不执行残余代码，也不报告挂载成功（%#）', async source => {
    const { win, messages, doc } = await runPanel(source + '\nwindow.ready=true;');
    expect(win.ready).toBeUndefined();
    expect(doc).not.toContain('example.invalid');
    expect(messages).toEqual([{ type: 'kd-error', kind: 'panel-module', message: expect.any(String) }]);
  });

  it('模块初始化失败时只回传固定提示，不带脚本内容', async () => {
    const { messages } = await runPanel("export const p=await Promise.reject(new Error('作者内部信息'));");
    expect(messages).toEqual([{ type: 'kd-error', kind: 'panel-module', message: expect.any(String) }]);
    expect(messages[0].message).not.toContain('作者内部信息');
  });

  it('面板脚本可按当前脚本维护按钮，追加时去重，替换不串到别的脚本', async () => {
    const { win } = await runPanel(`
      replaceScriptButtons([{name: '甲'}]);
      appendInexistentScriptButtons([{name: '甲'}, {name: '乙', visible: false}]);
      window.ready = [getScriptButtons(), getScriptButtons('other')];`);
    expect(win.ready).toEqual([[{name: '甲', visible: true}, {name: '乙', visible: false}], []]);
  });

  it('经典脚本保留全局绑定、包含 import 的注释和文本', async () => {
    const { win, mounted } = await runPanel("/* import 'ignored'; */ var classic = 7; window.ready = 'import hello';");
    expect(win.classic).toBe(7);
    expect(mounted).toEqual(['import hello']);
  });
});
