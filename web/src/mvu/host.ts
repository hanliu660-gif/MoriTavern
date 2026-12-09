// mvu 宿主:在 window 上挂载 MagVarUpdate 兼容的全局 API,
// 供角色卡内嵌的状态栏脚本在受控环境下运行。
// 全局 API 命名兼容 MagVarUpdate 生态(原作者:MagicalAstrogy,
// github.com/MagicalAstrogy/MagVarUpdate,MIT)。Kedai 为独立兼容实现。
// 挂载的全局:Mvu(完整 6 字段 MvuData + getMvuData/replaceMvuData/parseMessage/getMvuVariable/
// setMvuVariable/getRecordFromMvuData/getCurrentMvuData/replaceCurrentMvuData/reloadInitVar/
// isDuringExtraAnalysis/events)、registerMvuSchema、z、getAllVariables、waitGlobalInitialized、
// errorCatched、_ (lodash 子集)、$ (mini-jquery)。
import { applyInitVarContent, applyInitVarEntries } from './initvar';
import { flushJqReady, miniJQuery, setJQueryRoot } from './mini-jquery';
import { parseBareMvuCommands, parseUpdateVariable } from './parser';
import { enforceMvuSchemasOnVars, registerMvuSchema, z, type MvuObjectSchemaNode } from './schema';
import { displayChange, isValueWithDescription, unwrapStatLeaf } from './unwrap';
import type { MvuVariables } from './variables';
import {
  applyCommands,
  computeDeltaData,
  emptyVariables,
  pathGet,
  pathSet,
} from './variables';

export interface MvuHostMessage {
  role: string;
  content?: string;
  extra?: Record<string, unknown>;
  data?: Record<string, unknown>;
  swipe_id?: number;
  swipes_data?: Record<string, unknown>[];
}

/** 脚本执行时的上下文:注入容器 + 当前消息变量树 + 可选消息表/InitVar 源 */
export interface MvuHostContext {
  container: Element;
  variables: MvuVariables;
  messages?: MvuHostMessage[];
  currentMessageId?: number;
  initVarEntries?: Record<string, string>;
  onReloadInitVar?: (target: MvuVariables) => Promise<boolean> | boolean;
}

export interface MvuVariableOption {
  type?: 'message' | 'chat' | 'character' | 'global' | 'preset' | 'script' | 'extension';
  message_id?: number | 'latest';
}

export const MVU_EVENTS = Object.freeze({
  VARIABLE_INITIALIZED: 'mag_variable_initialized',
  VARIABLE_UPDATE_STARTED: 'mag_variable_update_started',
  COMMAND_PARSED: 'mag_command_parsed',
  VARIABLE_UPDATE_ENDED: 'mag_variable_update_ended',
  BEFORE_MESSAGE_UPDATE: 'mag_before_message_update',
  SINGLE_VARIABLE_UPDATED: 'mag_variable_updated',
});

let activeContext: MvuHostContext | null = null;

/** 在每次执行脚本前调用:绑定容器与变量树 */
export function setMvuHostContext(ctx: MvuHostContext | null): void {
  activeContext = ctx;
  setJQueryRoot(ctx ? ctx.container : null);
}

export function getActiveVariables(): MvuVariables | null {
  return activeContext?.variables ?? null;
}

type MvuEventCb = (...args: unknown[]) => void;
const eventBus = new Map<string, Set<MvuEventCb>>();

function emit(event: string, ...args: unknown[]): void {
  eventBus.get(event)?.forEach((cb) => {
    try {
      cb(...args);
    } catch {
      /* 忽略插件事件错误 */
    }
  });
}

let installed = false;

/** 触发 mvu 事件(支持多参数,如 2 参 mag_variable_update_ended(variables, before)) */
export function emitMvuEvent(event: string, ...args: unknown[]): void {
  emit(event, ...args);
}

const isPlainObject = (v: unknown): v is Record<string, unknown> =>
  !!v && typeof v === 'object' && !Array.isArray(v);

function cloneObj<T>(v: T): T {
  try {
    return JSON.parse(JSON.stringify(v)) as T;
  } catch {
    return v;
  }
}

function toSchemaNode(raw: unknown): MvuObjectSchemaNode {
  if (isPlainObject(raw) && raw.type === 'object') {
    return {
      type: 'object',
      properties: isPlainObject(raw.properties)
        ? (raw.properties as MvuObjectSchemaNode['properties'])
        : {},
      extensible: typeof raw.extensible === 'boolean' ? raw.extensible : undefined,
      recursiveExtensible:
        typeof raw.recursiveExtensible === 'boolean' ? raw.recursiveExtensible : undefined,
      template: raw.template,
    };
  }
  return { type: 'object', properties: {} };
}

function toRecordPayload(v: MvuVariables): Record<string, unknown> {
  return {
    stat_data: v.stat_data,
    display_data: v.display_data,
    delta_data: v.delta_data,
    schema: v.schema,
    initialized_lorebooks: v.initialized_lorebooks,
  };
}

function normalizeMvuData(raw: Partial<MvuVariables> | Record<string, unknown> | null | undefined): MvuVariables {
  const src = isPlainObject(raw) ? raw : {};
  const stat = isPlainObject(src.stat_data) ? src.stat_data : {};
  const disp = isPlainObject(src.display_data) ? src.display_data : cloneObj(stat);
  const delta = isPlainObject(src.delta_data) ? src.delta_data : {};
  const schema = toSchemaNode(src.schema);
  const books = isPlainObject(src.initialized_lorebooks)
    ? (src.initialized_lorebooks as Record<string, unknown[]>)
    : {};
  return {
    stat_data: stat,
    display_data: disp,
    delta_data: delta,
    schema,
    initialized_lorebooks: books,
  };
}

function resolveMessageFloor(
  msgs: MvuHostMessage[] | undefined,
  messageId: number | 'latest' | undefined,
): MvuHostMessage | null {
  if (!Array.isArray(msgs) || msgs.length === 0) return null;
  if (messageId === undefined || messageId === 'latest') {
    for (let i = msgs.length - 1; i >= 0; i -= 1) {
      if (msgs[i].role !== 'system') return msgs[i];
    }
    return msgs[msgs.length - 1];
  }
  const n = Number(messageId);
  if (!Number.isInteger(n)) return null;
  const idx = n < 0 ? msgs.length + n : n;
  return idx >= 0 && idx < msgs.length ? msgs[idx] : null;
}

/**
 * lodash 子集(状态栏/界面脚本常用:_get/_set/_isEmpty/_forEach/_has 等)。
 * stat_data 叶子为 [新值, 更新条件] 成对数组,_.get 仅对严格 VWD 二元组解包取 [0],
 * 绝不截断真实数组(实现收敛于 unwrap.ts 的 unwrapStatLeaf)。
 */
export function createLodashShim(): Record<string, unknown> {
  return {
    get: (obj: unknown, path: string, def?: unknown) => {
      const v = unwrapStatLeaf(pathGet(obj, path));
      return v === undefined || v === null ? def : v;
    },
    set: (obj: Record<string, unknown>, path: string, value: unknown) => {
      pathSet(obj, path, value);
      return obj;
    },
    isEmpty: (v: unknown) => {
      if (v === null || v === undefined) return true;
      if (typeof v === 'string') return v.length === 0;
      if (Array.isArray(v)) return v.length === 0;
      if (isPlainObject(v)) return Object.keys(v).length === 0;
      return false;
    },
    forEach: (collection: unknown, fn: (value: unknown, key: string | number) => void) => {
      if (Array.isArray(collection)) {
        collection.forEach((item, i) => fn(item, i));
      } else if (isPlainObject(collection)) {
        for (const k of Object.keys(collection)) fn(collection[k], k);
      }
      return collection;
    },
    has: (obj: unknown, path: string) => pathGet(obj, path) !== undefined,
    isArray: (v: unknown) => Array.isArray(v),
    isObject: (v: unknown) => isPlainObject(v),
    isNil: (v: unknown) => v === null || v === undefined,
    keys: (v: unknown) => (isPlainObject(v) ? Object.keys(v) : Array.isArray(v) ? Array.from(v.keys()) : []),
    values: (v: unknown) => (isPlainObject(v) ? Object.values(v) : Array.isArray(v) ? Array.from(v.values()) : []),
  };
}

/** 幂等挂载全部全局 API(window 级别) */
export function installMvuGlobals(): void {
  const w: Record<string, unknown> = window as object as Record<string, unknown>;
  if (installed && w.Mvu) return;
  installed = true;

  const getMvuData = (options?: MvuVariableOption): MvuVariables => {
    if (options?.type === 'message') {
      const msg = resolveMessageFloor(activeContext?.messages, options.message_id);
      if (msg) {
        const sw = typeof msg.swipe_id === 'number' ? msg.swipe_id : 0;
        const raw =
          (Array.isArray(msg.swipes_data) && isPlainObject(msg.swipes_data[sw])
            ? msg.swipes_data[sw]
            : undefined) ??
          (isPlainObject(msg.data) ? msg.data : undefined) ??
          (isPlainObject(msg.extra?.mvu) ? (msg.extra.mvu as Record<string, unknown>) : undefined);
        if (raw && isPlainObject(raw.stat_data)) {
          return normalizeMvuData(raw);
        }
      }
    }
    return normalizeMvuData(activeContext?.variables ?? emptyVariables());
  };

  const replaceMvuData = async (
    data: Partial<MvuVariables> | Record<string, unknown>,
    options?: MvuVariableOption,
  ): Promise<void> => {
    if (!data || typeof data !== 'object') return;
    const before = cloneObj(getMvuData(options));
    const next = normalizeMvuData(cloneObj(data));
    enforceMvuSchemasOnVars(next, before);
    if (!isPlainObject((data as Partial<MvuVariables>).delta_data) || Object.keys(next.delta_data ?? {}).length === 0) {
      next.delta_data = computeDeltaData(before.stat_data, next.stat_data, next.display_data);
    }
    if (options?.type === 'message') {
      const msg = resolveMessageFloor(activeContext?.messages, options.message_id);
      if (msg) {
        const sw = typeof msg.swipe_id === 'number' ? msg.swipe_id : 0;
        if (!Array.isArray(msg.swipes_data)) msg.swipes_data = [];
        msg.swipes_data[sw] = toRecordPayload(next);
        msg.data = toRecordPayload(next);
        msg.extra = { ...(msg.extra ?? {}), mvu: next };
      }
    }
    if (activeContext && (options?.type !== 'message' || !activeContext.messages?.length)) {
      activeContext.variables.stat_data = next.stat_data;
      activeContext.variables.display_data = next.display_data;
      activeContext.variables.delta_data = next.delta_data;
      activeContext.variables.schema = next.schema;
      activeContext.variables.initialized_lorebooks = next.initialized_lorebooks;
    }
    emit(MVU_EVENTS.VARIABLE_UPDATE_ENDED, next, before);
  };

  const parseMessage = async (
    msg: unknown,
    oldData?: Partial<MvuVariables>,
  ): Promise<MvuVariables | undefined> => {
    const text = String(msg ?? '');
    const base = normalizeMvuData(oldData ?? getMvuData());
    const before = cloneObj(base);
    const next = cloneObj(base);

    const parsed = parseUpdateVariable(text);
    const commands =
      parsed.commands.length > 0 || parsed.initvar
        ? parsed.commands
        : parseBareMvuCommands(text);

    emit(MVU_EVENTS.VARIABLE_UPDATE_STARTED, next, false);
    emit(MVU_EVENTS.COMMAND_PARSED, next, commands, text);

    if (commands.length === 0 && !parsed.initvar) {
      return undefined;
    }

    if (parsed.initvar && Object.keys(next.stat_data).length === 0) {
      applyInitVarContent(next, parsed.initvar);
      emit(MVU_EVENTS.VARIABLE_INITIALIZED, next, 0);
    }

    applyCommands(next, commands, {
      onVariableUpdated: (statData, path, oldVal, newVal) => {
        emit(MVU_EVENTS.SINGLE_VARIABLE_UPDATED, statData, path, oldVal, newVal);
      },
    });
    enforceMvuSchemasOnVars(next, before);
    next.delta_data = computeDeltaData(before.stat_data, next.stat_data, next.display_data);
    emit(MVU_EVENTS.VARIABLE_UPDATE_ENDED, next, before);
    return next;
  };

  const getMvuVariable = (
    mvuData: Partial<MvuVariables> | Record<string, unknown>,
    path: string,
    opts?: { category?: 'stat' | 'display' | 'delta'; default_value?: unknown },
  ): unknown => {
    const category = opts?.category ?? 'stat';
    const defVal = opts?.default_value;
    const data = normalizeMvuData(mvuData);
    const bucket =
      category === 'display'
        ? data.display_data
        : category === 'delta'
          ? (data.delta_data ?? {})
          : data.stat_data;
    const raw = pathGet(bucket, path);
    if (raw === undefined) return defVal;
    return category === 'stat' ? unwrapStatLeaf(raw) : raw;
  };

  const setMvuVariable = async (
    mvuData: Partial<MvuVariables> | Record<string, unknown>,
    path: string,
    newValue: unknown,
    opts?: { reason?: string; is_recursive?: boolean },
  ): Promise<boolean> => {
    if (!mvuData || typeof mvuData !== 'object' || !path) return false;
    const target = mvuData as MvuVariables;
    if (!isPlainObject(target.stat_data)) target.stat_data = {};
    if (!isPlainObject(target.display_data)) target.display_data = {};
    if (!isPlainObject(target.delta_data)) target.delta_data = {};
    const reason = opts?.reason ?? '';
    const current = pathGet(target.stat_data, path);
    const oldVal = isValueWithDescription(current) ? current[0] : current;
    if (isValueWithDescription(current)) {
      pathSet(target.stat_data, path, [newValue, reason || current[1]]);
    } else {
      pathSet(target.stat_data, path, newValue);
    }
    const dispStr = displayChange(oldVal ?? '', newValue, reason);
    pathSet(target.display_data, path, dispStr);
    pathSet(target.delta_data, path, dispStr);
    if (opts?.is_recursive) {
      emit(MVU_EVENTS.SINGLE_VARIABLE_UPDATED, target.stat_data, path, oldVal, newValue);
    }
    return true;
  };

  const getRecordFromMvuData = (
    mvuData: Partial<MvuVariables> | Record<string, unknown>,
    categoryOrPath: string,
  ): Record<string, unknown> | undefined => {
    const data = normalizeMvuData(mvuData);
    if (categoryOrPath === 'stat') return data.stat_data;
    if (categoryOrPath === 'display') return data.display_data;
    if (categoryOrPath === 'delta') return data.delta_data ?? {};
    const hit = pathGet(data.stat_data, categoryOrPath);
    return isPlainObject(hit) ? hit : undefined;
  };

  const getCurrentMvuData = (): MvuVariables =>
    getMvuData({ type: 'message', message_id: activeContext?.currentMessageId ?? 'latest' });

  const replaceCurrentMvuData = async (data: Partial<MvuVariables>): Promise<void> =>
    replaceMvuData(data, { type: 'message', message_id: activeContext?.currentMessageId ?? 'latest' });

  const reloadInitVar = async (mvuData?: MvuVariables): Promise<boolean> => {
    const target = mvuData ?? activeContext?.variables;
    if (!target) return false;
    let updated = false;
    if (activeContext?.onReloadInitVar) {
      updated = Boolean(await activeContext.onReloadInitVar(target));
    } else if (activeContext?.initVarEntries) {
      const entries = Object.entries(activeContext.initVarEntries).map(([comment, content]) => ({
        comment,
        content,
      }));
      updated = applyInitVarEntries(target, entries);
    }
    if (updated) {
      emit(MVU_EVENTS.VARIABLE_INITIALIZED, target, 0);
    }
    return updated;
  };

  w.Mvu = {
    getVariables: getMvuData,
    getMvuData,
    replaceMvuData,
    parseMessage,
    getMvuVariable,
    setMvuVariable,
    getRecordFromMvuData,
    getCurrentMvuData,
    replaceCurrentMvuData,
    reloadInitVar,
    isDuringExtraAnalysis: () => false,
    events: MVU_EVENTS,
    on: (event: string, cb: MvuEventCb) => {
      let set = eventBus.get(event);
      if (!set) {
        set = new Set();
        eventBus.set(event, set);
      }
      set.add(cb);
      const unsub = Object.assign(
        () => {
          eventBus.get(event)?.delete(cb);
        },
        {
          stop: () => {
            eventBus.get(event)?.delete(cb);
          },
        },
      );
      return unsub;
    },
    off: (event: string, cb: MvuEventCb) => {
      eventBus.get(event)?.delete(cb);
    },
    emit,
  };

  w.registerMvuSchema = registerMvuSchema;
  w.z = z;

  w.getAllVariables = () => activeContext?.variables ?? emptyVariables();

  w.waitGlobalInitialized = (name: string, timeoutMs = 30000): Promise<void> =>
    new Promise((resolve) => {
      const deadline = Date.now() + timeoutMs;
      const check = (): void => {
        if ((w as Record<string, unknown>)[name] !== undefined || Date.now() >= deadline) {
          resolve();
        } else {
          setTimeout(check, 50);
        }
      };
      check();
    });

  w.errorCatched = (fn: (...a: unknown[]) => unknown) =>
    function (this: unknown, ...args: unknown[]) {
      try {
        return fn.apply(this, args);
      } catch (e) {
        console.warn('[kedai-mvu] 脚本执行出错', e);
        return undefined;
      }
    };

  w._ = createLodashShim();
  w.$ = miniJQuery;
  w.jQuery = miniJQuery;

  w.toastr = {
    info: (m: unknown) => console.info('[kedai-toastr]', m),
    success: (m: unknown) => console.info('[kedai-toastr]', m),
    warning: (m: unknown) => console.warn('[kedai-toastr]', m),
    error: (m: unknown) => console.warn('[kedai-toastr]', m),
    remove: () => undefined,
    clear: () => undefined,
    options: {},
  };
}

export { flushJqReady };
