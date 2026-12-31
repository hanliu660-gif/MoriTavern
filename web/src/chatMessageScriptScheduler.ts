import type { MvuVariables } from './mvu/variables';
import type { ScriptBlock, ScriptRunContext } from './scriptRunner';

export interface SchedulableMessage {
  id: number;
  role: 'user' | 'assistant' | 'system';
  streaming?: boolean;
}

export interface MessageScriptSchedulerOptions<TMessage extends SchedulableMessage, TScript> {
  renderHtml: boolean;
  authorized: boolean;
  scripts: TScript[];
  messages: TMessage[];
  characterId: string;
  scriptHash: string;
  initVarEntries: Record<string, string>;
  mvuVariables: MvuVariables;
  /** 角色名(initvar 内容 {{char}} 宏展开用,透传 ScriptRunContext) */
  charName?: string;
  /** 用户称呼(initvar / 消息宏 {{user}} 展开用;USERPERSONA-1) */
  userName?: string;
  /** 消息级沙箱只读 RPC 扩展点(世界书/聊天消息读取;实跑问题 7) */
  rpcExtensions?: ScriptRunContext['rpcExtensions'];
  runtimeHub?: ScriptRunContext['runtimeHub'];
  isAuthorized: ScriptRunContext['isAuthorized'];
  getScrollArea: () => HTMLElement | null;
  /** 仅长历史提供实际挂载的行，保留完整消息数组中的位置。 */
  mountedRows?: () => readonly { id: number | string; index: number; element: HTMLElement }[] | undefined;
  afterRender: () => Promise<unknown>;
  renderText: (message: TMessage) => string;
  /** 该消息的楼层深度(0=最新);渲染与调度必须同口径,否则带 min_depth 的脚本
   *  会「渲染了却不执行」(实跑问题 7 R2)。 */
  depthOf: (message: TMessage, index: number, total: number) => number;
  renderScripts: (
    text: string,
    scripts: TScript[],
    scopeId: string,
    depth: number,
    framePages?: boolean,
  ) => { blocks: ScriptBlock[] } | null;
  runMessageScripts: (
    root: HTMLElement,
    messageId: number,
    blocks: ScriptBlock[],
    context: ScriptRunContext,
  ) => Promise<void>;
}

/** 执行当前已渲染消息的角色脚本,供首次挂载与后续响应式更新共用。 */
export async function executeCurrentMessageScripts<TMessage extends SchedulableMessage, TScript>(
  options: MessageScriptSchedulerOptions<TMessage, TScript>,
): Promise<void> {
  if (!options.renderHtml || !options.authorized || options.scripts.length === 0) return;
  await options.afterRender();
  const root = options.getScrollArea();
  if (!root) return;

  const total = options.messages.length;
  const targets = options.mountedRows?.();
  for (let i = 0; i < (targets?.length ?? total); i++) {
    const row = targets?.[i];
    const index = row?.index ?? i;
    const message = options.messages[index];
    if (!message || message.role !== 'assistant' || message.streaming || message.id < 0) continue;
    // 先等 Vue 挂载。已卸载的楼、折叠的卡和被替换的消息没有可供 ScriptRunner 使用的容器。
    if (row && (row.id !== message.id || !root.contains(row.element) || !row.element.querySelector('[data-kd-scope]'))) continue;
    if (options.getScrollArea() !== root || !options.isAuthorized(options.characterId, options.scriptHash)) return;
    // 与实际渲染共用原始楼层深度，不能只统计屏内消息。
    // (实跑问题 7 R2:旧实现写死 0,带 min_depth 的脚本在首楼不执行)
    const depth = options.depthOf(message, index, total);
    const scoped = options.renderScripts(
      options.renderText(message),
      options.scripts,
      `msg-${message.id}`,
      depth,
      true,
    );
    if (!scoped || scoped.blocks.length === 0) continue;
    try {
      await options.runMessageScripts(root, message.id, scoped.blocks, {
        characterId: options.characterId,
        scriptHash: options.scriptHash,
        isAuthorized: options.isAuthorized,
        initVarEntries: options.initVarEntries,
        mvuVariables: { ...options.mvuVariables },
        charName: options.charName,
        userName: options.userName,
        rpcExtensions: options.rpcExtensions,
        ...(options.runtimeHub ? { runtimeHub: options.runtimeHub } : {}),
      });
    } catch (err) {
      console.warn('[kedai-mvu] 脚本执行异常', err);
    }
  }
}
