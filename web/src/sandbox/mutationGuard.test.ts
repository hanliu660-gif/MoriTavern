// @vitest-environment happy-dom
// V1.0.png「大淫淫于世」卡死根因回归测试：
// 1. 验证 resource_frame_template.html / render_frame_template.html / runtime-compat.ts
//    均将 window.parent.document 隔离到独立离屏 HTMLDocument，不再与自身 document 混同；
// 2. 验证 MutationObserver 微任务风暴熔断器可截断自激死循环，同时放行正常 DOM 监听。
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it, vi } from 'vitest';
import { getRuntimeCompatScript } from './boot/runtime-compat';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const RESOURCE_TEMPLATE_PATH = path.resolve(
  HERE,
  '../../../server-rs/src/api/resource_frame_template.html',
);
const RENDER_TEMPLATE_PATH = path.resolve(
  HERE,
  '../../../server-rs/src/api/render_frame_template.html',
);

function extractGuardIife(src: string): string {
  const m = src.match(/\(function __kdInstallMutationGuard\(\)[\s\S]*?\}\)\(\);/);
  if (!m) throw new Error('未能提取 __kdInstallMutationGuard IIFE');
  return m[0];
}

function flushMicrotasksAndMacrotask(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 15));
}

describe('沙箱防卡死加固：虚拟宿主文档隔离 + MutationObserver 微任务风暴熔断', () => {
  it('resource_frame 与 render_frame 模板均包含离屏宿主文档与熔断器且不再直接代理 document', () => {
    for (const file of [RESOURCE_TEMPLATE_PATH, RENDER_TEMPLATE_PATH]) {
      const html = fs.readFileSync(file, 'utf8');
      expect(html).toContain("createHTMLDocument('kedai-host-mirror')");
      expect(html).not.toContain('new Proxy(document,');
      expect(html).toContain('__kdInstallMutationGuard');
      expect(html).toContain('observer.takeRecords()');
      expect(html).toContain('observer.disconnect()');
    }
  });

  it('离屏虚拟宿主文档使 parent.document.documentElement 与自身彻底隔离，复现 V1.0.png 模式零自激', async () => {
    const html = fs.readFileSync(RESOURCE_TEMPLATE_PATH, 'utf8');
    const virtualHostBlock = html.match(
      /var __kdVirtualHostDoc = null;[\s\S]*?function __kdMakeParentDocumentProxy[\s\S]*?\n\}/,
    );
    expect(virtualHostBlock).toBeTruthy();

    const fakeTa = document.createElement('textarea');
    fakeTa.id = 'send_textarea';
    const fakeBtn = document.createElement('button');
    fakeBtn.id = 'send_but';
    const fakeForm = document.createElement('form');
    fakeForm.id = 'send_form';

    const makeProxy = new Function(
      'document',
      'window',
      '__kdEnsureVirtualComposerNodes',
      '__kdVirtualTa',
      '__kdVirtualBtn',
      '__kdVirtualForm',
      `${virtualHostBlock![0]}\nreturn __kdMakeParentDocumentProxy;`,
    )(document, window, () => {}, fakeTa, fakeBtn, fakeForm) as (
      getParent?: () => unknown,
    ) => Document;

    const fakeParentWin = { __kdTag: 'parent-proxy' };
    const parentDoc = makeProxy(() => fakeParentWin);

    // 1. 宿主文档节点与 iframe 自身文档彻底隔离
    expect(parentDoc.documentElement).not.toBe(document.documentElement);
    expect(parentDoc.body).not.toBe(document.body);
    expect(parentDoc.head).not.toBe(document.head);
    expect(parentDoc.defaultView).toBe(fakeParentWin);
    const virtualChat = parentDoc.getElementById('chat');
    expect(virtualChat).toBeTruthy();
    expect(virtualChat).not.toBe(document.body);

    // 2. 虚拟输入框桥接（小猫之神 / 选项面板）保持兼容
    expect(parentDoc.getElementById('send_textarea')).toBe(fakeTa);
    expect(parentDoc.getElementById('send_but')).toBe(fakeBtn);
    expect(parentDoc.getElementById('send_form')).toBe(fakeForm);
    expect(parentDoc.querySelector('#send_textarea')).toBe(fakeTa);
    expect(parentDoc.querySelectorAll('#send_but')).toEqual([fakeBtn]);

    // 3. 吸血鬼卡式往 parent.document.head 注入 <style> 不污染 iframe 自身 head，且可按 id 查删
    const style = parentDoc.createElement('style');
    style.id = 'kd-wide-mode-test';
    style.textContent = '#chat { max-width: 100%; }';
    parentDoc.head.appendChild(style);
    expect(parentDoc.getElementById('kd-wide-mode-test')).toBe(style);
    expect(document.getElementById('kd-wide-mode-test')).toBeNull();
    style.remove();
    expect(parentDoc.getElementById('kd-wide-mode-test')).toBeNull();

    // 4. V1.0.png 精确模式：监听 parent.document.documentElement 后改自身 document.documentElement，零回调自激
    let observerCalls = 0;
    const obs = new MutationObserver(() => {
      observerCalls += 1;
      document.documentElement.setAttribute('data-ag-style', '皇廷金卷');
    });
    obs.observe(parentDoc.documentElement, {
      attributes: true,
      attributeFilter: ['data-ag-style'],
    });
    document.documentElement.setAttribute('data-ag-style', '皇廷金卷');
    await flushMicrotasksAndMacrotask();
    expect(observerCalls).toBe(0);

    // 5. 手动往 parent.document.documentElement 切换皮肤时，仅触发 1 次同步且立刻收敛
    parentDoc.documentElement.setAttribute('data-ag-style', '熔炉赤卷');
    await flushMicrotasksAndMacrotask();
    expect(observerCalls).toBe(1);
    obs.disconnect();
    document.documentElement.removeAttribute('data-ag-style');
  });

  it('MutationObserver 熔断器拦截自激死循环并在 3 轮风暴后自动断开，同时放行正常监听', async () => {
    const html = fs.readFileSync(RESOURCE_TEMPLATE_PATH, 'utf8');
    const guardCode = extractGuardIife(html);

    // 使用确定性 FakeMutationObserver 模拟 WHATWG 微任务队列，避免不同 DOM 引擎对同值 setAttribute 差异
    const nativeRecords = new Map<FakeMO, number>();
    class FakeMO {
      cb: MutationCallback;
      active = false;
      pending = 0;
      constructor(cb: MutationCallback) {
        this.cb = cb;
      }
      observe() {
        this.active = true;
      }
      disconnect() {
        this.active = false;
        this.pending = 0;
      }
      takeRecords() {
        const had = this.pending;
        this.pending = 0;
        nativeRecords.set(this, (nativeRecords.get(this) || 0) + had);
        return [];
      }
      trigger() {
        if (!this.active) return;
        this.pending += 1;
        queueMicrotask(() => {
          if (!this.active || this.pending <= 0) return;
          this.pending = 0;
          this.cb([], this as unknown as MutationObserver);
        });
      }
    }

    const warnSpy = vi.fn();
    const fakeWin = {
      MutationObserver: FakeMO as unknown as typeof MutationObserver,
      WebKitMutationObserver: FakeMO as unknown as typeof MutationObserver,
      setTimeout: globalThis.setTimeout.bind(globalThis),
    };
    new Function('window', 'console', guardCode)(fakeWin, { warn: warnSpy });

    const GuardedMO = fakeWin.MutationObserver;
    expect(GuardedMO).not.toBe(FakeMO);
    expect(fakeWin.WebKitMutationObserver).toBe(GuardedMO);

    // 场景 A：无限自激回调 — 第 1 轮在 32 次后被截断，3 轮风暴后自动 disconnect
    let loopHits = 0;
    const stormObs = new GuardedMO((_r, obs) => {
      loopHits += 1;
      (obs as unknown as FakeMO).trigger();
    }) as unknown as FakeMO;
    expect(stormObs instanceof GuardedMO).toBe(true);
    expect(stormObs instanceof FakeMO).toBe(true);
    stormObs.observe();

    // 第 1 轮风暴
    stormObs.trigger();
    await flushMicrotasksAndMacrotask();
    expect(loopHits).toBe(32);
    expect(stormObs.active).toBe(true);
    expect(warnSpy).toHaveBeenCalledTimes(1);

    // 第 2 轮风暴
    stormObs.trigger();
    await flushMicrotasksAndMacrotask();
    expect(loopHits).toBe(64);
    expect(stormObs.active).toBe(true);

    // 第 3 轮风暴 -> 自动永久断开
    stormObs.trigger();
    await flushMicrotasksAndMacrotask();
    expect(loopHits).toBe(96);
    expect(stormObs.active).toBe(false);

    // 断开后再触发不会继续回调
    stormObs.trigger();
    await flushMicrotasksAndMacrotask();
    expect(loopHits).toBe(96);

    // 场景 B：正常低频监听跨多个宏任务完全放行
    let normalHits = 0;
    const normalObs = new GuardedMO(() => {
      normalHits += 1;
    }) as unknown as FakeMO;
    normalObs.observe();
    for (let i = 0; i < 5; i += 1) {
      normalObs.trigger();
      await flushMicrotasksAndMacrotask();
    }
    expect(normalHits).toBe(5);
    expect(normalObs.active).toBe(true);
  });

  it('runtime-compat.ts 注入离屏宿主文档隔离与 MutationObserver 熔断器', () => {
    const compat = getRuntimeCompatScript(JSON.stringify({ height: 720, width: 1280 }));
    expect(compat).toContain('__kdInstallMutationGuard');
    expect(compat).toContain("createHTMLDocument('kedai-host-mirror')");
    expect(compat).toContain("if(k==='document'&&__kdVirtualHostDoc)return __kdVirtualHostDoc;");
  });
});
