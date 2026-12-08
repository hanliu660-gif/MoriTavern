// cardScriptHost.ts — 卡级脚本(角色卡内嵌酒馆助手脚本)长驻沙箱宿主
//
// 与消息级脚本(scriptRunner:随每条消息渲染一次性执行)不同,卡级脚本随角色选中常驻:
// 监听事件流(message_swiped 等)、轮询聊天消息、经宿主 RPC 读写角色内嵌世界书。
// 首个用例:舰娘卡「随着开场白切换自动开启关闭世界书」(tavern_events.MESSAGE_SWIPED +
// 500ms 轮询兜底,按 swipe 索引批量开关世界书条目 enabled)。
//
// 安全边界(与消息级脚本同一模型):
// - 逐卡主动授权、哈希绑定内容(哈希含卡级脚本正文,卡更新脚本→授权自动失效);
// - 沙箱无 token:世界书读写经宿主 rpcExtensions 由带 token 的宿主页面转发;
// - lorebook-set 只放行 {uid, enabled} 白名单字段,防卡脚本借道改写世界书提示词。

import {
  executeSandboxedCharacterScript,
  type SandboxCleanup,
  type SandboxExecutionContext,
  type SandboxScriptButton,
} from './characterScriptSandbox';
import { emptyVariables, type MvuVariables } from './mvu/variables';
import { getCharacterWorldEntries, saveCharacterWorldEntries } from './api/worldbooks';
import { getPromptInject, savePromptInject } from './api/settings';
import type { WorldBookEntry } from './api/types';
import { visibleCardScriptButtonsOf, type CardScript } from './cardScripts';
import { cleanupHostScriptAttrs } from './sandbox/dom-rpc';
import { clearCardScriptButtons, setStaticCardScriptButtons } from './utils/cardScriptButtons';
import { isHighPrivilegeScriptsEnabled } from './utils/scriptPrivilege';

/** 聊天消息视图(getChatMessages 的数据源;由调用方注入以便测试与解耦 store) */
export interface CardChatMessage {
  role: string;
  content: string;
  extra?: Record<string, unknown>;
}

export interface CardScriptHostOptions {
  characterId: string;
  /** 当前角色名(供 SillyTavern.getContext().name2 / characters) */
  characterName?: string;
  /** 当前用户称呼(供 SillyTavern.getContext().name1) */
  readUserName?: () => string;
  /** 授权哈希(含卡级脚本正文):沙箱键的一部分,内容变化→旧沙箱销毁重建 */
  scriptHash: string;
  /** 已启用的卡级脚本(enabledCardScriptsOf 输出;空数组调用方应直接清理) */
  scripts: CardScript[];
  /** 沙箱容器(聊天滚动区;DOM 白名单作用域,卡级脚本一般只读数据不操作 DOM) */
  container: HTMLElement;
  /** 主世界书名(角色卡内嵌 character_book.name;无内嵌世界书为 null) */
  lorebookName: string | null;
  /** 当前会话消息(按楼层 0-based 正序),供 TavernHelper.getChatMessages */
  readMessages: () => CardChatMessage[];
  /**
   * 强制重建(实跑问题 7 R5):卡级脚本常在 boot 时用 getChatMessages(0) 扫描首楼
   * 注入界面;若启动早于历史加载完成,读到空列表后不会再跑。调用方在历史首次就绪
   * 时置 true 重建一次,避免「首屏空、之后不补跑」。
   */
  force?: boolean;
  /**
   * 启动时的 MVU 变量快照(可选)。卡内脚本普遍一上来就 `Mvu.getMvuData({type:'message',message_id:'latest'})`
   * 读状态(悬浮球-0613 的衣柜/商店数据全走这条),只给空树会让脚本读到空对象后自行降级。
   * 之后的增量更新仍走 chat store 的 broadcastMvuUpdate(宿主→沙箱 mvu-event)。
   */
  mvuVariables?: MvuVariables;
  /**
   * 卡脚本按钮变化回调(可选):脚本 `appendInexistentScriptButtons` 登记按钮后上送全量列表,
   * 宿主据此渲染按钮栏(酒馆「脚本按钮」区)。悬浮窗类卡「关闭后靠按钮重开」全依赖这条链路,
   * 没有它关掉悬浮窗就只能刷新页面。点击经 `clickCardScriptButton(name)` 回投沙箱。
   */
  onScriptButtons?: (buttons: SandboxScriptButton[]) => void;
  /**
   * 卡级脚本写回消息级变量(可选,2026-10-30 变量落库批):脚本调
   * `replaceVariables` / `insertOrAssignVariables` / `Mvu.replaceMvuData` 后,
   * 沙箱经 `mvu-replace` 上送**裸值树**,这里把它交给 chat store 落库。
   * 不传时保持旧行为(改动只留沙箱内存,刷新即丢)。
   */
  onMvuReplace?: (data: { stat_data?: unknown; display_data?: unknown }) => void;
}

// ---- 世界书条目形态映射:kedai WorldBookEntry → 酒馆助手条目 ----
// 酒馆助手脚本按 uid/comment/enabled/key/content 读条目;kedai 侧主键是 id、
// 关键词是 keys/keys_secondary,此处双写字段名兼容两种读法。
function toHelperEntry(e: WorldBookEntry): Record<string, unknown> {
  const keys = Array.isArray(e.keys) ? e.keys : [];
  const keysSecondary = Array.isArray(e.keys_secondary) ? e.keys_secondary : [];
  return {
    uid: e.id,
    comment: e.comment ?? '',
    enabled: e.enabled !== false,
    content: e.content ?? '',
    key: keys,
    keys,
    keysecondary: keysSecondary,
    keys_secondary: keysSecondary,
    constant: e.constant === true,
    position: e.position ?? 0,
    depth: e.depth ?? 0,
    order: e.order ?? 100,
    probability: e.probability ?? null,
  };
}

/**
 * lorebook-set:
 * - 默认模式:只应用 {uid, enabled} 白名单(防卡脚本借道改写世界书提示词)
 * - 高权限模式(用户显式开启高权限脚本写入):允许同时更新 comment/content/keys/position/depth/order/constant/probability
 */
async function applyLorebookSet(
  characterId: string,
  list: unknown[],
  highPrivilege: boolean,
): Promise<{ updated: number; entries: Array<Record<string, unknown>> }> {
  const patches = new Map<number, Record<string, unknown>>();
  for (const item of list) {
    if (!item || typeof item !== 'object') continue;
    const o = item as Record<string, unknown>;
    const uid = Number(o.uid);
    if (!Number.isInteger(uid)) continue;
    if (!highPrivilege && typeof o.enabled !== 'boolean') continue;
    patches.set(uid, o);
  }
  const current = await getCharacterWorldEntries(characterId);
  let updated = 0;
  const next = current.map((e) => {
    const patch = patches.get(e.id);
    if (!patch) return e;
    if (!highPrivilege) {
      const state = Boolean(patch.enabled);
      if ((e.enabled !== false) === state) return e;
      updated += 1;
      return { ...e, enabled: state };
    }
    const merged: WorldBookEntry = { ...e };
    let changed = false;
    if (typeof patch.enabled === 'boolean' && (e.enabled !== false) !== patch.enabled) {
      merged.enabled = patch.enabled;
      changed = true;
    }
    if (typeof patch.comment === 'string' && patch.comment !== (e.comment ?? '')) {
      merged.comment = patch.comment;
      changed = true;
    }
    if (typeof patch.content === 'string' && patch.content !== (e.content ?? '')) {
      merged.content = patch.content;
      changed = true;
    }
    const rawKeys = Array.isArray(patch.keys) ? patch.keys : Array.isArray(patch.key) ? patch.key : null;
    if (rawKeys) {
      merged.keys = rawKeys.map((k) => String(k));
      changed = true;
    }
    if (typeof patch.constant === 'boolean' && (e.constant === true) !== patch.constant) {
      merged.constant = patch.constant;
      changed = true;
    }
    if (typeof patch.position === 'number' && Number.isInteger(patch.position)) {
      merged.position = patch.position;
      changed = true;
    }
    if (typeof patch.depth === 'number' && Number.isInteger(patch.depth)) {
      merged.depth = patch.depth;
      changed = true;
    }
    if (typeof patch.order === 'number' && Number.isInteger(patch.order)) {
      merged.order = patch.order;
      changed = true;
    }
    if (changed) updated += 1;
    return merged;
  });
  const saved = updated > 0 ? await saveCharacterWorldEntries(characterId, next) : current;
  return { updated, entries: saved.map(toHelperEntry) };
}

/** lorebook-create(需高权限脚本开关):向角色内嵌世界书追加新条目并落盘 */
async function applyLorebookCreate(
  characterId: string,
  list: unknown[],
): Promise<{ created: number; entries: Array<Record<string, unknown>> }> {
  const current = await getCharacterWorldEntries(characterId);
  let nextId = current.reduce((m, e) => Math.max(m, e.id ?? 0), -1) + 1;
  const added: WorldBookEntry[] = [];
  for (const raw of list) {
    if (!raw || typeof raw !== 'object') continue;
    const o = raw as Record<string, unknown>;
    const rawKeys = Array.isArray(o.keys) ? o.keys : Array.isArray(o.key) ? o.key : [];
    const rawSec = Array.isArray(o.keys_secondary)
      ? o.keys_secondary
      : Array.isArray(o.keysecondary)
        ? o.keysecondary
        : [];
    added.push({
      id: nextId++,
      comment: typeof o.comment === 'string' ? o.comment : '',
      content: typeof o.content === 'string' ? o.content : '',
      keys: rawKeys.map((k) => String(k)),
      keys_secondary: rawSec.map((k) => String(k)),
      enabled: o.enabled !== false,
      constant: o.constant === true,
      position: typeof o.position === 'number' ? o.position : 0,
      depth: typeof o.depth === 'number' ? o.depth : 4,
      order: typeof o.order === 'number' ? o.order : 100,
    });
  }
  const saved = added.length > 0 ? await saveCharacterWorldEntries(characterId, [...current, ...added]) : current;
  return { created: added.length, entries: saved.map(toHelperEntry) };
}

/**
 * ST / 酒馆助手聊天消息 range 解析:
 * - 先展开 {{lastMessageId}} 宏
 * - 支持 "all"、单个整数(负数=1-based 深度,-1=最后一楼)、"a-b" 区间(自动排序)
 * - 越界夹紧到 [0, len-1];非法格式返回空数组
 */
export function parseChatMessageRange(range: unknown, total: number): number[] {
  if (total <= 0) return [];
  const lastId = total - 1;
  const clamp = (n: number): number => Math.max(0, Math.min(lastId, n));
  const resolveIndex = (n: number): number => clamp(n < 0 ? total + n : n);

  if (typeof range === 'number') {
    if (!Number.isInteger(range)) return [];
    return [resolveIndex(range)];
  }
  const raw = String(range ?? '').trim();
  if (!raw) return [];
  const expanded = raw.replace(/\{\{\s*lastMessageId\s*\}\}/gi, String(lastId)).trim();
  if (expanded.toLowerCase() === 'all') {
    return Array.from({ length: total }, (_, i) => i);
  }
  const single = /^-?\d+$/.exec(expanded);
  if (single) {
    return [resolveIndex(Number(single[0]))];
  }
  const span = /^(-?\d+)\s*-\s*(-?\d+)$/.exec(expanded);
  if (span) {
    const a = resolveIndex(Number(span[1]));
    const b = resolveIndex(Number(span[2]));
    const [lo, hi] = a <= b ? [a, b] : [b, a];
    const out: number[] = [];
    for (let i = lo; i <= hi; i += 1) out.push(i);
    return out;
  }
  return [];
}

/** kedai 消息 → 酒馆助手 getChatMessages 条目形态(支持 include_swipes 不对称双形状) */
function toHelperChatMessage(
  m: CardChatMessage,
  messageId: number,
  includeSwipes = false,
): Record<string, unknown> {
  const extra = m.extra ?? {};
  const rawSwipes = Array.isArray(extra.swipes) ? extra.swipes : [];
  const texts = rawSwipes.map((s) => {
    if (s && typeof s === 'object' && typeof (s as { content?: unknown }).content === 'string') {
      return (s as { content: string }).content;
    }
    return typeof s === 'string' ? s : '';
  });
  const swipes = texts.length > 0 ? texts : [m.content];
  const swipeId =
    typeof extra.swipe_id === 'number' && Number.isInteger(extra.swipe_id) && extra.swipe_id >= 0 && extra.swipe_id < swipes.length
      ? extra.swipe_id
      : 0;
  const swipesData = swipes.map(() => ({}));
  const swipesInfo = swipes.map(() => ({}));
  const isHidden = m.role === 'system';

  if (includeSwipes) {
    // ST 多页形状:带 swipes_info,不含 message/data/extra
    return {
      message_id: messageId,
      role: m.role,
      is_hidden: isHidden,
      swipe_id: swipeId,
      swipes,
      swipes_data: swipesData,
      swipes_info: swipesInfo,
    };
  }
  return {
    message_id: messageId,
    role: m.role,
    is_hidden: isHidden,
    message: m.content,
    content: m.content,
    data: {},
    extra: { ...extra },
    swipe_id: swipeId,
    swipes,
    swipes_data: swipesData,
  };
}

/** 给卡脚本的楼层摘要(保守视图:不含正文,只给字数;顺序与配置一致) */
export interface FloorSummary {
  id: string;
  name: string;
  role: string;
  enabled: boolean;
  order: number;
  chars: number;
}

function toFloorSummary(f: {
  id: string;
  name: string;
  role: string;
  enabled: boolean;
  order: number;
  content: string;
}): FloorSummary {
  return {
    id: f.id,
    name: f.name,
    role: f.role,
    enabled: f.enabled,
    order: f.order,
    chars: f.content.length,
  };
}

/** 读楼层摘要(GET /api/prompt-inject) */
export async function readFloorSummaries(): Promise<FloorSummary[]> {
  const cfg = await getPromptInject();
  return cfg.floors.map(toFloorSummary);
}

/**
 * 单条楼层启停(PUT /api/prompt-inject;未变化不写,省一次全量落盘)。
 * 找不到 id 时返回 ok:false + 原列表(脚本可据此提示,而不是静默失败)。
 */
export async function setFloorEnabled(
  id: string,
  enabled: boolean,
): Promise<{ ok: boolean; floors: FloorSummary[]; error?: string }> {
  const cfg = await getPromptInject();
  const hit = cfg.floors.find((f) => f.id === id);
  if (!hit) {
    return { ok: false, error: `未找到楼层: ${id}`, floors: cfg.floors.map(toFloorSummary) };
  }
  if (hit.enabled !== enabled) {
    cfg.floors = cfg.floors.map((f) => (f.id === id ? { ...f, enabled } : f));
    await savePromptInject(cfg);
  }
  return { ok: true, floors: cfg.floors.map(toFloorSummary) };
}

/**
 * 沙箱 RPC 扩展:世界书读写 / 聊天消息读取 / 楼层读写(纯数据 op,不过 DOM 白名单)。
 * name 与 boot 下发的主世界书名不符时返回 null/false(对齐资源帧 shim 语义,
 * 防脚本读写其他角色的世界书——kedai 一角色一内嵌世界书)。
 */
export function makeCardScriptRpcExtensions(
  opts: Pick<
    CardScriptHostOptions,
    'characterId' | 'characterName' | 'readUserName' | 'lorebookName' | 'readMessages'
  >,
): NonNullable<SandboxExecutionContext['rpcExtensions']> {
  return async (op, args) => {
    switch (op) {
      case 'lorebook-entries': {
        const name = String(args[0] ?? '');
        if (!opts.lorebookName || name !== opts.lorebookName) return { handled: true, value: null };
        const entries = await getCharacterWorldEntries(opts.characterId);
        return { handled: true, value: entries.map(toHelperEntry) };
      }
      case 'lorebook-set': {
        const name = String(args[0] ?? '');
        if (!opts.lorebookName || name !== opts.lorebookName) return { handled: true, value: false };
        const list = Array.isArray(args[1]) ? args[1] : [];
        return {
          handled: true,
          value: await applyLorebookSet(opts.characterId, list, isHighPrivilegeScriptsEnabled()),
        };
      }
      case 'lorebook-create': {
        if (!isHighPrivilegeScriptsEnabled()) {
          return {
            handled: true,
            value: { ok: false, created: 0, reason: '未开启「高权限脚本写入」安全开关，已拒绝创建世界书条目' },
          };
        }
        const name = String(args[0] ?? '');
        if (!opts.lorebookName || name !== opts.lorebookName) {
          return { handled: true, value: { ok: false, created: 0, entries: [] } };
        }
        const list = Array.isArray(args[1]) ? args[1] : [];
        return { handled: true, value: await applyLorebookCreate(opts.characterId, list) };
      }
      case 'chat-messages': {
        const msgs = opts.readMessages();
        const rangeArg = args[0];
        const queryOpts = (args[1] && typeof args[1] === 'object' ? args[1] : {}) as {
          include_swipes?: boolean;
          role?: string;
          hide_state?: string;
        };
        const includeSwipes = queryOpts.include_swipes === true;
        const roleFilter = typeof queryOpts.role === 'string' ? queryOpts.role : 'all';
        const hideFilter = typeof queryOpts.hide_state === 'string' ? queryOpts.hide_state : 'all';
        // 兼容旧单值越界行为:数字越界时若是单数字且不在 [ -len, len-1 ],按 ST 规则夹紧
        const indices = parseChatMessageRange(rangeArg, msgs.length);
        const out: Array<Record<string, unknown>> = [];
        for (const idx of indices) {
          const m = msgs[idx];
          if (!m) continue;
          if (roleFilter !== 'all' && m.role !== roleFilter) continue;
          const isHidden = m.role === 'system';
          if (hideFilter === 'hidden' && !isHidden) continue;
          if (hideFilter === 'unhidden' && isHidden) continue;
          out.push(toHelperChatMessage(m, idx, includeSwipes));
        }
        return { handled: true, value: out };
      }
      case 'chat-last-id': {
        const msgs = opts.readMessages();
        return { handled: true, value: msgs.length - 1 };
      }
      case 'chat-messages-set':
      case 'chat-messages-create':
      case 'chat-messages-delete': {
        if (!isHighPrivilegeScriptsEnabled()) {
          return {
            handled: true,
            value: {
              ok: false,
              reason: '未开启「高权限脚本写入」安全开关（可在脚本管理顶部显式开启）',
            },
          };
        }
        return {
          handled: true,
          value: {
            ok: false,
            reason: '高权限开关已启用，当前沙箱上下文未绑定写聊天回调',
          },
        };
      }
      case 'generate-raw': {
        if (!isHighPrivilegeScriptsEnabled()) {
          return {
            handled: true,
            value: {
              ok: false,
              error: '未开启「高权限脚本写入」安全开关，已拒绝 generateRaw 调用',
            },
          };
        }
        return {
          handled: true,
          value: {
            ok: false,
            error: '当前隔离沙箱未绑定宿主代理生成通道（密钥绝不下发给沙箱）',
          },
        };
      }
      case 'floors-get': {
        return { handled: true, value: await readFloorSummaries() };
      }
      case 'st-context': {
        // 卡里的 SillyTavern.getContext() 数据面:只给「卡作者可感知」的只读字段,
        // 不含宿主私有状态或密钥。chat 取最近 8 条摘要(正文截断 200 字),
        // 与 getChatMessages 同源,保证两条通道数据一致。
        const msgs = opts.readMessages();
        const name1 = opts.readUserName?.().trim() || '用户';
        const name2 = (opts.characterName ?? '').trim();
        const recent = msgs.slice(-8).map((m) => {
          const role = String((m as { role?: string }).role ?? '');
          const text = String((m as { content?: string }).content ?? '').slice(0, 200);
          return {
            name: role === 'user' ? name1 : (name2 || role),
            role,
            is_user: role === 'user',
            is_system: role === 'system',
            mes: text,
            message: text,
          };
        });
        return {
          handled: true as const,
          value: {
            characterId: opts.characterId,
            name1,
            name2,
            characters: name2 ? [{ id: opts.characterId, name: name2 }] : [],
            chat: recent,
            extensionSettings: {},
            chatMetadata: {},
          },
        };
      }
      case 'floors-set-enabled': {
        const id = String(args[0] ?? '');
        if (!id) {
          return { handled: true, value: { ok: false, error: '缺少楼层 id', floors: [] } };
        }
        return { handled: true, value: await setFloorEnabled(id, Boolean(args[1])) };
      }
      default:
        return { handled: false };
    }
  };
}

// ---- ESM 脚本跳过 ----
// 沙箱模板以经典脚本执行(内联 <script>,CSP 仅 'unsafe-inline'):含顶层
// import/export 的脚本会整体语法错误、沙箱空转到超时。酒馆助手生态里这类脚本
// (如 MVU Zod schema)依赖外部 URL 模块,CSP 同样不会放行,跳过是最诚实的行为。
// 注意别漏空格变体:`import{registerMvuSchema as r}from'…'`(MVU-zod验证-0613 的写法)
// 在旧正则下不匹配 → 漏进沙箱后整段 SyntaxError;动态 import(...) 则合法,不算 ESM。
const ESM_SYNTAX =
  /^[ \t]*(?:import(?=[ \t]*['"*{])|import[ \t]+[A-Za-z_$]|import\.meta|export[ \t]*(?:default\b|const\b|let\b|var\b|function\b|class\b|async\b|\{|\*))/m;
export function isEsmScript(content: string): boolean {
  return ESM_SYNTAX.test(content);
}

// ---- 长驻沙箱生命周期:一角色一键( characterId:scriptHash )一组沙箱 ----
interface ActiveCardSandboxes {
  key: string;
  cleanups: SandboxCleanup[];
  /** 本次沙箱的容器:cleanup 时移除覆层根与 data-kd-scope 锚点 */
  container?: HTMLElement;
  /** 沙箱执行上下文:iframe-lifecycle 会写入 sendToSandbox(宿主→沙箱投递入口) */
  context?: SandboxExecutionContext;
}

let active: ActiveCardSandboxes | null = null;
// 启动串行化:角色快速切换时 ensure/cleanup 不交错(旧沙箱先毁,新沙箱后建)
let queue: Promise<unknown> = Promise.resolve();

/** 销毁当前卡级脚本沙箱(切角色/撤授权/组件卸载时调用);幂等 */
export function cleanupCardScriptSandbox(): void {
  const prev = active;
  active = null;
  clearCardScriptButtons();
  for (const cleanup of prev?.cleanups ?? []) {
    try {
      cleanup();
    } catch {
      /* 单个沙箱清理失败不阻断其余 */
    }
  }
  // 脚本注入的覆层根与容器作用域锚点一并摘除(防切卡后幽灵悬浮窗/样式残留)
  const container = prev?.container;
  if (container) {
    try {
      if (typeof container.querySelector === 'function') {
        const root = container.querySelector<HTMLElement>('[data-kd-overlay-root]');
        if (root && typeof root.remove === 'function') root.remove();
      }
      if (typeof container.removeAttribute === 'function') container.removeAttribute('data-kd-scope');
      cleanupHostScriptAttrs(container);
    } catch {
      /* 容器已被 Vue 重渲染移除:忽略 */
    }
  }
}

/** 卡级沙箱容器的作用域 id(data-kd-scope):运行期 <style> 通道的作用域锚点;
 *  characterId 净化为合法 CSS 标识符字符(scopeId 同时用于 keyframes 重命名前缀) */
export function cardScopeId(characterId: string): string {
  return `card-${characterId.replace(/[^A-Za-z0-9_-]/g, '-')}`;
}

/**
 * 卡级覆层根:悬浮窗脚本的 $('body')/$('html')/$('head') 映射目标(见 dom-rpc queryScoped)。
 * 覆层脱离消息流,不随聊天区自动吸底滚动;根自身 pointer-events:none 不拦截聊天交互,
 * 注入的顶层节点由 dom-rpc 打 data-kd-injected 时补 pointer-events:auto。幂等:已存在则复用。
 */
export function ensureOverlayRoot(container: HTMLElement, scopeId: string): HTMLElement | null {
  if (typeof container.querySelector !== 'function' || typeof container.appendChild !== 'function') return null;
  const existing = container.querySelector<HTMLElement>('[data-kd-overlay-root]');
  if (existing) {
    if (typeof existing.setAttribute === 'function') existing.setAttribute('data-kd-scope', scopeId);
    return existing;
  }
  const doc = container.ownerDocument ?? (typeof document !== 'undefined' ? document : null);
  if (!doc || typeof doc.createElement !== 'function') return null;
  const root = doc.createElement('div');
  root.setAttribute('data-kd-overlay-root', '');
  root.setAttribute('data-kd-scope', scopeId);
  root.style.cssText = 'position:fixed;top:0;left:0;width:0;height:0;overflow:visible;pointer-events:none';
  container.appendChild(root);
  return root;
}

async function ensureInner(opts: CardScriptHostOptions): Promise<void> {
  const key = `${opts.characterId}:${opts.scriptHash}`;
  // force:历史就绪后的补跑——同键也重建,让读到空消息的 boot 重新执行一次
  if (active?.key === key && !opts.force) return;
  cleanupCardScriptSandbox();
  const runnable = opts.scripts.filter((s) => {
    if (isEsmScript(s.content)) {
      console.warn(`[kedai-card-script] 跳过 ES 模块卡级脚本(沙箱不支持 import/export): ${s.name || s.id}`);
      return false;
    }
    return true;
  });
  if (runnable.length === 0) return;
  setStaticCardScriptButtons(visibleCardScriptButtonsOf(runnable));
  // 运行期 <style> 通道的作用域锚点:容器带上 data-kd-scope 后,脚本注入的样式段
  // 经声明级清洗 + 容器作用域化落 DOM(dom-rpc sanitizeForContainer;测试 mock 容器
  // 未必实现 setAttribute,缺失时跳过作用域化只清洗)
  const scopeId = cardScopeId(opts.characterId);
  if (typeof opts.container.setAttribute === 'function') {
    opts.container.setAttribute('data-kd-scope', scopeId);
  }
  // 卡级覆层根:$('body')/$('html')/$('head') 的映射目标(悬浮窗脱离消息流)
  ensureOverlayRoot(opts.container, scopeId);
  const rpcExtensions = makeCardScriptRpcExtensions(opts);
  const cleanups: SandboxCleanup[] = [];
  // 上下文先建好再交给执行器:iframe 就绪后执行器会往同一个对象上写 sendToSandbox,
  // 因此按钮点击能直接经 active.context 回投(见 clickCardScriptButton)
  const context: SandboxExecutionContext = {
    container: opts.container,
    variables: opts.mvuVariables ?? emptyVariables(),
    characterId: opts.characterId,
    lorebookName: opts.lorebookName,
    rpcExtensions,
    onScriptButtons: opts.onScriptButtons,
    // 卡级脚本写回消息级变量(2026-10-30 变量落库批):沙箱改动经 mvu-replace 回到
    // 同一 store 落库通道(与整页卡 useResourceFrames 的 onMvuReplace 一致),
    // 修「悬浮球里买东西刷新就没了」。
    onMvuReplace: opts.onMvuReplace,
  };
  active = { key, cleanups, container: opts.container, context };
  // 全部可运行脚本合并进单个沙箱 realm(逐 <script> 注入,共享 window):
  // 同卡多脚本(MVU Edition 剧情数据库 → 界面脚本)靠 window 全局互相通信,
  // 逐脚本各一个 realm 会让后者读不到前者挂的共享数据
  const segments = runnable.map((s) => ({ name: s.name || s.id, code: s.content }));
  try {
    const cleanup = await executeSandboxedCharacterScript(segments, context);
    cleanups.push(cleanup);
  } catch (error) {
    // 整体失败(容器已卸载/启动超时):错误提示已由沙箱挂到容器
    console.error(
      `[kedai-card-script] 卡级脚本执行失败: ${segments.map((s) => s.name).join(', ')}`,
      error instanceof Error ? error.message : error,
    );
  }
  // 全部失败(如容器已卸载):立即清掉,不留空键占用导致下次 ensure 短路
  if (cleanups.length === 0 && active?.key === key) cleanupCardScriptSandbox();
}

/**
 * 幂等启动/切换卡级脚本长驻沙箱:键( characterId:scriptHash )不变为 no-op,
 * 变化则销毁旧沙箱后重建。调用方需保证已满足授权门禁。
 */
export function ensureCardScriptSandbox(opts: CardScriptHostOptions): Promise<void> {
  const task = queue.then(() => ensureInner(opts));
  queue = task.catch(() => {});
  return task;
}

/**
 * 点击宿主按钮栏里的卡脚本按钮:按酒馆脚本按钮语义回投沙箱,
 * 沙箱以 `getButtonEvent(name)` 事件名广播,作者脚本 `eventOn(...)` 才收得到。
 * 沙箱未运行(切卡中/未授权)时静默忽略——按钮栏此时通常也不存在。
 */
export function clickCardScriptButton(name: string): void {
  const context = active?.context;
  const send = context?.sendToSandbox;
  if (!send) return;
  if (typeof name !== 'string' || !name) return;
  send({ type: 'script-button-click', name });
}
