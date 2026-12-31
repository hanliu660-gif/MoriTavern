// scriptRunner.ts — 消息脚本受控执行器(从 ChatWindow 抽离)
// 职责:对 v-html 渲染出的 scoped 容器执行角色卡脚本(先 setMvuHostContext,再逐块执行)。
// 设计要点:
// - 每个容器(scopeId)绑定一份独立变量上下文,执行完 flushJqReady 后清空,避免串扰
// - [InitVar] 初始变量解析带缓存(角色 + 条目指纹失效),避免每消息重复解析
// - 跳过负 id 临时消息:流式结束(负 id)与 loadHistory 载入真实 id 各触发一次渲染,
//   若对临时消息也执行脚本,同一内容会执行两遍(非幂等脚本产生重复副作用);
//   临时消息不执行,等真实消息落库后统一执行一遍。

import type { MvuVariables } from './mvu/variables';
import { collectInitVars, deepMerge } from './mvu/initvar';
import { expandDisplayMacros } from './render';
import { getActiveVariables, setMvuHostContext, flushJqReady } from './mvu/host';
import { executeSandboxedCharacterScript, readCardGlobals, type SandboxCleanup } from './characterScriptSandbox';
import type { TavernRuntimeHub } from './composables/useTavernRuntimeHub';
import type { SandboxExecutionContext } from './sandbox/protocol';

/** 消息级沙箱 RPC 扩展点类型(= 沙箱协议里的定义,供调用方构造只读实现) */
export type SandboxRpcExtensions = NonNullable<SandboxExecutionContext['rpcExtensions']>;

export interface ScriptBlock {
  scopeId: string;
  scripts: string[];
}

/** 脚本执行所需外部状态(由调用方每次传入当前值) */
export interface ScriptRunContext {
  characterId: string;
  /** 当前角色全部脚本内容的稳定 SHA-256 */
  scriptHash: string;
  /** 执行入口必须调用的授权检查，不能只依赖 UI 状态 */
  isAuthorized: (characterId: string, scriptHash: string) => boolean;
  /** [InitVar] 初始变量条目(comment → content) */
  initVarEntries: Record<string, string>;
  /** 当前会话变量树(消息快照回放值) */
  mvuVariables: MvuVariables;
  /** 角色名(initvar 内容 {{char}} 宏展开用;缺省不展开 char) */
  charName?: string;
  /** 用户称呼(initvar 内容 {{user}}/{{user_name}} 展开用;缺省「用户」) */
  userName?: string;
  /**
   * 消息级沙箱的 RPC 扩展点(世界书读取 / 聊天消息读取,只读)。
   * 实跑问题 7 主因:此前消息级沙箱不注入扩展点,TavernHelper.getChatMessages /
   * getLorebookEntries 发出的数据 RPC 落到 DOM 白名单分发,首参被当 CSS 选择器而
   * 抛错;脚本 async 链尾 reject → 沙箱上送 error → 宿主 cleanup 摘除容器内全部
   * 注入节点与监听,表现为「首楼界面渲染后按钮/弹窗/输入框全失效」。
   */
  rpcExtensions?: SandboxRpcExtensions;
  /** 统一宿主运行时中枢（可选） */
  runtimeHub?: TavernRuntimeHub;
}

/** 深拷贝(avoid structuredClone on Vue reactive Proxy) */
function deepCopy<T>(v: T): T {
  return JSON.parse(JSON.stringify(v)) as T;
}

// 执行上下文与沙箱 SandboxExecutionContext 对齐(其子集):characterId/globals 为可选,
// 真实实现(executeSandboxedCharacterScript)消费二者做角色级全局变量持久化与同步下发。
// lorebookName 只有卡脚本宿主(cardScriptHost 的 options)会提供;消息级脚本执行链当前
// 不下发该值,脚本内 lorebook get/set 在消息级恒返回 null/false——链路保留,按实现注释
// 对齐,不改行为(WBCONC 提交 3 核对)。
export type CharacterScriptExecutor = (
  code: string,
  context: {
    container: HTMLElement;
    signal?: AbortSignal;
    variables: MvuVariables;
    characterId?: string;
    globals?: Record<string, unknown>;
    rpcExtensions?: SandboxRpcExtensions;
    lorebookName?: string;
    runtimeHub?: TavernRuntimeHub;
  },
) => Promise<unknown>;

interface ActiveExecution {
  promise: Promise<void>;
  containers: HTMLElement[];
}

interface ScriptScope {
  root: HTMLElement;
  messageId: number;
  key: string;
  controller: AbortController;
  disposers: SandboxCleanup[];
  starting?: MvuVariables;
}

function runCleanup(dispose: SandboxCleanup) {
  try { dispose(); } catch { /* 一条脚本退出失败不能阻塞其他脚本或授权撤回。 */ }
}

export class ScriptRunner {
  private initVarCacheKey = '';
  private initVarCache: MvuVariables | null = null;
  // 从启动前登记到容器销毁，保留同一容器一次执行的约束。不能等所有脚本都启动后才登记。
  private readonly scopes = new Map<HTMLElement, ScriptScope>();
  private readonly observers = new Map<HTMLElement, MutationObserver>();
  /** 同一消息渲染实例的执行中任务,用于合并并发/重复调度。 */
  private readonly inFlight = new Map<string, ActiveExecution>();

  constructor(private readonly execute: CharacterScriptExecutor = executeSandboxedCharacterScript) {}

  // Vue 卸载整行时走 releaseMessage。编辑、切版本和深度变化也可能仅替换 v-html 内部容器。
  private watchContainers(root: HTMLElement) {
    if (this.observers.has(root)) return;
    const Observer = root.ownerDocument?.defaultView?.MutationObserver;
    if (!Observer) return;
    const observer = new Observer(records => {
      if (!records.some(record => record.removedNodes.length)) return;
      for (const [container, scope] of this.scopes) {
        if (scope.root === root && !root.contains(container)) this.releaseScope(container, scope);
      }
    });
    observer.observe(root, { childList: true, subtree: true });
    this.observers.set(root, observer);
  }

  private clearStartup(scope: ScriptScope) {
    if (scope.starting && getActiveVariables() === scope.starting) setMvuHostContext(null);
    scope.starting = undefined;
  }

  private releaseScope(container: HTMLElement, scope: ScriptScope): number {
    if (this.scopes.get(container) !== scope) return 0;
    this.scopes.delete(container);
    if (this.inFlight.get(scope.key)?.containers.includes(container)) this.inFlight.delete(scope.key);
    this.clearStartup(scope);
    const disposers = scope.disposers.splice(0);
    for (const dispose of disposers) runCleanup(dispose);
    scope.controller.abort();
    const root = scope.root;
    if (this.observers.has(root) && !Array.from(this.scopes.values()).some(item => item.root === root)) {
      this.observers.get(root)?.disconnect();
      this.observers.delete(root);
    }
    return disposers.length;
  }

  /** 只释放即将卸载的楼层，不影响其他楼与角色常驻沙箱。 */
  releaseMessage(messageId: number) {
    for (const [container, scope] of this.scopes) {
      if (scope.messageId === messageId) this.releaseScope(container, scope);
    }
  }

  /** [InitVar] 解析结果缓存:key = 角色 id + 条目内容指纹;角色切换/条目变化时自动失效 */
  private cachedInitVars(ctx: ScriptRunContext): MvuVariables {
    const key = `${ctx.characterId}:${JSON.stringify(ctx.initVarEntries)}:${ctx.charName ?? ''}:${ctx.userName ?? ''}`;
    if (this.initVarCacheKey === key && this.initVarCache) return this.initVarCache;
    // 宏展开:initvar 值里的 {{user}}/{{char}}(如碧蓝卡 `name: "{{user}}"`)
    // 在解析前展开,否则变量树里存字面量、状态栏直接显示 {{user}}
    const macroCtx = { charName: ctx.charName ?? '', userName: ctx.userName ?? '用户' };
    const vars = collectInitVars(
      Object.entries(ctx.initVarEntries).map(([comment, content]) => ({
        comment,
        content: expandDisplayMacros(content, macroCtx),
      })),
    );
    this.initVarCache = { stat_data: vars.stat_data, display_data: vars.display_data };
    this.initVarCacheKey = key;
    return this.initVarCache;
  }

  /** 脚本可用变量树:[InitVar] 初始值打底(缓存解析),再叠加消息快照回放值 */
  private scriptVariables(ctx: ScriptRunContext): MvuVariables {
    const init = this.cachedInitVars(ctx);
    const stat = deepCopy(init.stat_data);
    const disp = deepCopy(init.display_data);
    deepMerge(stat, deepCopy(ctx.mvuVariables.stat_data));
    deepMerge(disp, deepCopy(ctx.mvuVariables.display_data));
    return { stat_data: stat, display_data: disp };
  }

  /**
   * 执行某消息的全部脚本块。
   * @param root 消息列表滚动容器(在其中按 scopeId 定位块容器)
   * @param msgId 消息 id;负 id(流式临时消息)跳过执行
   * @param blocks 该消息渲染出的脚本块
   * @param ctx 外部状态快照
   */
  async runMessageScripts(
    root: HTMLElement,
    msgId: number,
    blocks: ScriptBlock[],
    ctx: ScriptRunContext,
  ): Promise<void> {
    if (msgId < 0 || blocks.length === 0) return; // 临时消息不执行,避免真实消息落库后双执行
    // 强制门禁:角色 ID 与当前脚本哈希必须同时匹配持久授权。
    if (!ctx.characterId || !ctx.scriptHash || !ctx.isAuthorized(ctx.characterId, ctx.scriptHash)) return;
    const executionKey = `${ctx.characterId}:${ctx.scriptHash}:${msgId}`;
    const containers = blocks.map((block) => {
      const container = root.querySelector<HTMLElement>(`[data-kd-scope="${block.scopeId}"]`);
      if (!container) throw new Error(`未找到状态栏脚本容器: ${block.scopeId}`);
      return container;
    });
    const current = this.inFlight.get(executionKey);
    if (current && current.containers.length === containers.length
      && current.containers.every((container, index) => container === containers[index])) {
      return current.promise;
    }

    const execution = (async (): Promise<void> => {
      const vars = this.scriptVariables(ctx);
      const globals = readCardGlobals(ctx.characterId);
      for (let index = 0; index < blocks.length; index += 1) {
        const block = blocks[index];
        const container = containers[index];
        const live = () => ctx.isAuthorized(ctx.characterId, ctx.scriptHash) &&
          (typeof root.contains !== 'function' || root.contains(container));
        if (!live()) return;
        const previous = this.scopes.get(container);
        if (previous?.key === executionKey) continue;
        if (previous) this.releaseScope(container, previous);
        const scope: ScriptScope = {
          root, messageId: msgId, key: executionKey, controller: new AbortController(), disposers: [], starting: vars,
        };
        const { signal } = scope.controller;
        this.scopes.set(container, scope);
        this.watchContainers(root);
        setMvuHostContext({ container, variables: vars });
        let completed = false;
        try {
          for (const code of block.scripts) {
            const result = await this.execute(code, {
              container, signal,
              variables: deepCopy(vars),
              characterId: ctx.characterId,
              globals,
              rpcExtensions: ctx.rpcExtensions,
              ...(ctx.runtimeHub ? { runtimeHub: ctx.runtimeHub } : {}),
            });
            if (typeof result === 'function') {
              if (signal.aborted) runCleanup(result as SandboxCleanup);
              else scope.disposers.push(result as SandboxCleanup);
            }
            if (signal.aborted || !live()) return;
          }
          await flushJqReady();
          if (signal.aborted || !live()) return;
          completed = true;
        } catch (error) {
          if (signal.aborted) return;
          throw error;
        } finally {
          this.clearStartup(scope);
          if (!completed) this.releaseScope(container, scope);
        }
      }
    })();
    this.inFlight.set(executionKey, { promise: execution, containers });
    try {
      await execution;
    } finally {
      if (this.inFlight.get(executionKey)?.promise === execution) this.inFlight.delete(executionKey);
    }
  }

  /** 释放长期沙箱及其宿主 DOM 事件监听器;组件卸载或会话切换时调用。 */
  cleanup(): number {
    let count = 0;
    for (const [container, scope] of this.scopes) count += this.releaseScope(container, scope);
    this.inFlight.clear();
    return count;
  }
}
