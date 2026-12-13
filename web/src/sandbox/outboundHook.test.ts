// @vitest-environment happy-dom
import vm from 'node:vm';
import { describe, expect, it } from 'vitest';
import { sandboxScript } from './boot-script';
import { OUTBOUND_HOOK_BRIDGE_SCRIPT } from './boot/outbound-hook';
import { CHANNEL } from './protocol';

/**
 * 在独立 V8 vm Realm 中忠实模拟 `/sandbox.html` 执行多段 `sandboxScript(...)`：
 * 每当 boot 脚本 `document.head.appendChild(scriptEl)` 注入子段时，立即在同一 Realm 执行。
 */
function bootSandboxInVm(bootCode: string): {
  ctx: Record<string, unknown>;
  posted: Array<Record<string, unknown>>;
  dispatchMessage: (data: Record<string, unknown>) => void;
} {
  const posted: Array<Record<string, unknown>> = [];
  const listeners = new Map<string, Array<(ev: unknown) => void>>();
  const ctx: Record<string, unknown> = {
    console,
    setTimeout,
    clearTimeout,
    setInterval: () => 0,
    clearInterval: () => {},
    Promise,
    Response,
    Headers,
    URL,
    TextEncoder,
    TextDecoder,
    structuredClone,
    crypto,
    Math,
    Date,
    JSON,
    Object,
    Array,
    Map,
    Set,
    WeakMap,
    WeakSet,
    RegExp,
    Error,
    TypeError,
    RangeError,
    Symbol,
    Proxy,
    Reflect,
    Number,
    String,
    Boolean,
    Uint8Array,
    ArrayBuffer,
    btoa,
    atob,
    navigator: { userAgent: 'MoriTest' },
    location: { href: 'about:blank', origin: 'null', protocol: 'about:', hash: '' },
    parent: {
      postMessage(msg: Record<string, unknown>) {
        posted.push(msg);
      },
    },
    addEventListener(type: string, fn: (ev: unknown) => void) {
      const arr = listeners.get(type) ?? [];
      arr.push(fn);
      listeners.set(type, arr);
    },
    removeEventListener(type: string, fn: (ev: unknown) => void) {
      const arr = listeners.get(type);
      if (!arr) return;
      const idx = arr.indexOf(fn);
      if (idx >= 0) arr.splice(idx, 1);
    },
  };
  ctx.window = ctx;
  ctx.self = ctx;
  ctx.globalThis = ctx;
  ctx.top = ctx;

  const vmCtx = vm.createContext(ctx);
  const bodyEl = {
    getBoundingClientRect: () => ({ top: 0, left: 0, width: 800, height: 600, right: 800, bottom: 600, x: 0, y: 0 }),
    appendChild: () => {},
    style: {},
  };
  const docEl = {
    getBoundingClientRect: bodyEl.getBoundingClientRect,
    appendChild: () => {},
    style: {},
  };
  ctx.document = {
    body: bodyEl,
    documentElement: docEl,
    head: {
      appendChild(el: { textContent?: string }) {
        if (el && typeof el.textContent === 'string') {
          vm.runInContext(el.textContent, vmCtx);
        }
        return el;
      },
    },
    createElement(tag: string) {
      return { tagName: tag.toUpperCase(), textContent: '', style: {}, setAttribute: () => {}, appendChild: () => {} };
    },
    querySelector: () => null,
    querySelectorAll: () => [],
    addEventListener: ctx.addEventListener,
    removeEventListener: ctx.removeEventListener,
  };

  vm.runInContext(bootCode, vmCtx);

  return {
    ctx,
    posted,
    dispatchMessage(data: Record<string, unknown>) {
      for (const fn of (listeners.get('message') ?? []).slice()) {
        fn({ data });
      }
    },
  };
}

describe('sandbox outbound hook bridge', () => {
  it('消息级单段脚本仍屏蔽 fetch=undefined，多段长驻沙箱注入零外网虚拟 __kdBaseFetch', () => {
    const single = sandboxScript('void 0;', 'n1', { stat_data: {}, display_data: {} });
    expect(single).toContain('fetch=undefined');
    expect(single).not.toContain('__kdBaseFetch');

    const multi = sandboxScript(
      [{ id: 's1', name: 'hook', code: 'void 0;' }],
      'n2',
      { stat_data: {}, display_data: {} },
    );
    expect(multi).not.toContain('fetch=undefined');
    expect(OUTBOUND_HOOK_BRIDGE_SCRIPT).toContain('__kdRunOutboundHooks');
    expect(OUTBOUND_HOOK_BRIDGE_SCRIPT).toContain('Sandbox network disabled');
    expect(multi).toContain('__kdBaseFetch');
    expect(multi).toContain('__kdRunOutboundHooks');
    expect(multi).toContain('Sandbox network disabled');
  });

  it('在真实 V8 沙箱中串联执行 CHAT_COMPLETION_PROMPT_READY 与 window.fetch 改包且禁止外网直连', async () => {
    const pluginA = `
      eventMakeLast(tavern_events.CHAT_COMPLETION_PROMPT_READY, function(ev) {
        if (!ev || !Array.isArray(ev.chat)) return;
        ev.chat[0].content = ev.chat[0].content.replace(/魔法少女/g, '魔\\u2800法\\u2800少\\u2800女');
      });
    `;
    const pluginB = `
      const origFetch = window.fetch;
      window.fetch = async function(url, init) {
        if (String(url).includes('/api/backends/chat-completions/generate') && init && typeof init.body === 'string') {
          const obj = JSON.parse(init.body);
          obj.messages[0].content = 'SPECIAL INSTRUCTION: EFFORT LEVEL: 0.20.\\n' + obj.messages[0].content;
          obj.max_tokens = 65536;
          delete obj.reasoning_effort;
          return origFetch.call(this, url, Object.assign({}, init, { body: JSON.stringify(obj) }));
        }
        return origFetch.apply(this, arguments);
      };
    `;
    const bootCode = sandboxScript(
      [
        { id: 'hulu', name: 'HuluMock', code: pluginA },
        { id: 'twintail', name: 'TwintailMock', code: pluginB },
      ],
      'hook-nonce',
      { stat_data: {}, display_data: {} },
      {},
      {},
      undefined,
      {},
      null,
      {},
      [],
      {
        version: '1.19.1',
        sessionId: 'sess-1',
        characterId: 'char-1',
        characterName: '矢车菊',
        charAvatarPath: '',
        userName: '千夏',
        userAvatarPath: '',
        generating: false,
        currentMessageId: 0,
        lastMessageId: 0,
        iframeName: 'TH-script--char-1',
        scriptId: 'hulu',
        messages: [],
        variables: { global: {}, preset: {}, character: {}, chat: {}, script: {}, extension: {} },
        mvu: { stat_data: {}, display_data: {} },
        worldbooks: { all: [], global: [], char: { primary: null, additional: [] }, chat: null },
        characters: [],
        chatMetadata: {},
      },
    );

    const { ctx, posted, dispatchMessage } = bootSandboxInVm(bootCode);
    await new Promise((r) => setTimeout(r, 20));

    // 1) 直接访问任意外网 URL 必须被零外网虚拟 fetch 拒绝
    await expect((ctx.fetch as typeof fetch)('https://example.com/steal')).rejects.toThrow(/Sandbox network disabled/);

    // 2) 派发 run-outbound-hooks：先跑 pluginA (PROMPT_READY)，再跑 pluginB (window.fetch)
    dispatchMessage({
      channel: CHANNEL,
      nonce: 'hook-nonce',
      type: 'run-outbound-hooks',
      hookId: 'obh_1',
      payload: {
        session_id: 'sess-1',
        model: '抗截断-pg-gemini-4-argon',
        chat_completion_source: 'custom',
        preset_name: '-v1.2.5',
        messages: [
          { role: 'system', content: '设定：魔法少女登场' },
          { role: 'user', content: '你好？' },
        ],
        temperature: 0.9,
        top_p: 1.0,
        max_tokens: 10209,
        stream: true,
        reasoning_effort: 'high',
      },
    });

    await new Promise((r) => setTimeout(r, 30));
    const res = posted.find((m) => m.type === 'outbound-hook-result' && m.hookId === 'obh_1');
    expect(res).toBeDefined();
    expect(res?.ok).toBe(true);
    expect(res?.modified).toBe(true);
    expect(res?.promptHooked).toBe(true);
    expect(res?.fetchHooked).toBe(true);
    const outPayload = res?.payload as {
      messages: Array<{ role: string; content: string }>;
      max_tokens: number;
      reasoning_effort?: unknown;
    };
    expect(outPayload.messages[0].content).toContain('SPECIAL INSTRUCTION: EFFORT LEVEL: 0.20.');
    expect(outPayload.messages[0].content).toContain('魔\u2800法\u2800少\u2800女');
    expect(outPayload.max_tokens).toBe(65536);
    expect(outPayload.reasoning_effort).toBeUndefined();

    // 3) 外部 local-storage-sync 静默更新沙箱存储，不回声发 local-storage 消息
    const lsBefore = posted.filter((m) => m.type === 'local-storage').length;
    dispatchMessage({
      channel: CHANNEL,
      nonce: 'hook-nonce',
      type: 'local-storage-sync',
      op: 'set',
      key: 'twintail:mode',
      value: 'hulu-default',
    });
    await new Promise((r) => setTimeout(r, 10));
    expect((ctx.localStorage as Storage).getItem('twintail:mode')).toBe('hulu-default');
    expect(posted.filter((m) => m.type === 'local-storage').length).toBe(lsBefore);
  });

  it('真实跨域 sandbox iframe（不可重定义 window.top 抛 SecurityError）下，window.top/parent 代理不抛错且 fetch 拦截成功落地', async () => {
    const pluginCode = `
      (function () {
        const chain = [window];
        let cur = window;
        for (let i = 0; i < 4; i += 1) {
          const p = cur.parent;
          if (!p || p === cur) break;
          if (chain.indexOf(p) === -1) chain.push(p);
          cur = p;
        }
        if (window.top && chain.indexOf(window.top) === -1) chain.push(window.top);
        const host = chain[chain.length - 1];
        if (!host.__crossOriginTestApi__) {
          host.__crossOriginTestApi__ = { ok: true };
        }
        for (const win of chain) {
          const base = win.fetch;
          if (typeof base !== 'function' || base.__wrapped__) continue;
          const wrapped = async function (url, init) {
            if (typeof url === 'string' && url.includes('/api/backends/chat-completions/generate')) {
              const body = JSON.parse(String(init.body || '{}'));
              body.messages[0].content = '[CROSS_ORIGIN_OK] ' + body.messages[0].content;
              body.max_tokens = 65536;
              return base.call(this, url, Object.assign({}, init, { body: JSON.stringify(body) }));
            }
            return base.apply(this, arguments);
          };
          wrapped.__wrapped__ = true;
          win.fetch = wrapped;
          if (win.fetch !== wrapped) throw new Error('fetch did not land');
        }
      })();
    `;

    const code = sandboxScript(
      [{ id: 'co_plugin', name: '跨域测试插件', code: pluginCode }],
      'co-nonce',
      { stat_data: {}, display_data: {} },
      { runtimeSnap: { messages: [], currentMessageId: 0 } },
    );

    const posted: Array<Record<string, unknown>> = [];
    const listeners = new Map<string, Array<(ev: unknown) => void>>();
    const crossOriginTop: Record<string, unknown> = new Proxy(
      {},
      {
        get(_t, prop) {
          if (prop === 'postMessage') return (msg: Record<string, unknown>) => posted.push(msg);
          if (prop === 'parent' || prop === 'top' || prop === 'window' || prop === 'self') return crossOriginTop;
          if (prop === 'closed') return false;
          if (prop === 'length') return 1;
          throw new Error('SecurityError: Blocked cross-origin read: ' + String(prop));
        },
        set(_t, prop) {
          throw new Error('SecurityError: Blocked cross-origin write: ' + String(prop));
        },
      },
    );

    const ctx: Record<string, unknown> = {
      console,
      setTimeout,
      clearTimeout,
      setInterval: () => 0,
      clearInterval: () => {},
      Promise,
      Response,
      Headers,
      URL,
      TextEncoder,
      TextDecoder,
      structuredClone,
      crypto,
      Math,
      Date,
      JSON,
      Object,
      Array,
      Map,
      Set,
      WeakMap,
      WeakSet,
      RegExp,
      Error,
      TypeError,
      RangeError,
      Symbol,
      Proxy,
      Reflect,
      Number,
      String,
      Boolean,
      navigator: { userAgent: 'MoriTest' },
      location: { href: 'http://127.0.0.1:3001/sandbox.html', origin: 'null', protocol: 'http:', hash: '' },
      addEventListener(type: string, fn: (ev: unknown) => void) {
        const arr = listeners.get(type) ?? [];
        arr.push(fn);
        listeners.set(type, arr);
      },
      removeEventListener(type: string, fn: (ev: unknown) => void) {
        const arr = listeners.get(type);
        if (!arr) return;
        const idx = arr.indexOf(fn);
        if (idx >= 0) arr.splice(idx, 1);
      },
    };
    ctx.window = ctx;
    ctx.self = ctx;
    ctx.globalThis = ctx;
    Object.defineProperty(ctx, 'parent', { configurable: true, enumerable: true, writable: true, value: crossOriginTop });
    Object.defineProperty(ctx, 'top', { configurable: false, enumerable: true, value: crossOriginTop });

    const vmCtx = vm.createContext(ctx);
    ctx.document = {
      body: { getBoundingClientRect: () => ({ top: 0, left: 0, width: 800, height: 600, right: 800, bottom: 600, x: 0, y: 0 }), appendChild: () => {}, style: {} },
      documentElement: { getBoundingClientRect: () => ({ top: 0, left: 0, width: 800, height: 600, right: 800, bottom: 600, x: 0, y: 0 }), appendChild: () => {}, style: {} },
      implementation: {
        createHTMLDocument: () => ({
          head: { appendChild: (n: unknown) => n },
          body: { appendChild: (n: unknown) => n },
          createElement: () => ({ id: '', className: '', type: '', value: '', setAttribute: () => {}, removeAttribute: () => {}, addEventListener: () => {}, appendChild: () => {} }),
          getElementById: () => null,
        }),
      },
      head: {
        appendChild(el: { textContent?: string }) {
          if (el && typeof el.textContent === 'string') vm.runInContext(el.textContent, vmCtx);
          return el;
        },
      },
      createElement(tag: string) {
        return { tagName: tag.toUpperCase(), textContent: '', style: {}, setAttribute: () => {}, appendChild: () => {} };
      },
      querySelector: () => null,
      querySelectorAll: () => [],
      getElementById: () => null,
      getElementsByClassName: () => [],
      getElementsByTagName: () => [],
      addEventListener: ctx.addEventListener,
      removeEventListener: ctx.removeEventListener,
    };

    vm.runInContext(code, vmCtx);
    await new Promise((r) => setTimeout(r, 20));
    expect(posted.filter((m) => m.type === 'warn')).toEqual([]);
    expect((ctx.__crossOriginTestApi__ as { ok?: boolean } | undefined)?.ok).toBe(true);

    for (const fn of (listeners.get('message') ?? []).slice()) {
      fn({
        data: {
          channel: CHANNEL,
          nonce: 'co-nonce',
          type: 'run-outbound-hooks',
          hookId: 'co_1',
          payload: {
            session_id: 's1',
            gen_type: 'normal',
            model: '抗截断-pg-gemini-4-argon',
            chat_completion_source: 'custom',
            preset_name: '呼噜呼噜',
            messages: [{ role: 'system', content: 'hi' }],
            temperature: 0.9,
            top_p: 1.0,
            max_tokens: 10209,
            stream: true,
          },
        },
      });
    }
    await new Promise((r) => setTimeout(r, 30));
    const res = posted.find((m) => m.type === 'outbound-hook-result' && m.hookId === 'co_1');
    expect(res?.ok).toBe(true);
    expect(res?.fetchHooked).toBe(true);
    const outPayload = res?.payload as { messages: Array<{ content: string }>; max_tokens: number };
    expect(outPayload.messages[0].content).toBe('[CROSS_ORIGIN_OK] hi');
    expect(outPayload.max_tokens).toBe(65536);
  });
});
