// mvu 状态纯函数:消息级快照回放、深度合并、真实 delta_data 计算与 UpdateVariable 命令应用(store 层调用)
import {
  applyCommands,
  applyUpdate,
  computeDeltaData,
  emptyVariables,
  pathGet,
  pathGetSegments,
  type ApplyCommandOptions,
  type MvuVariables,
} from './variables';
import { hasUpdateVariable, parseUpdateVariable } from './parser';
import type { UpdateCommand } from './parser';
import { applyInitVarContent, collectInitVars, mergeMvuSchemas } from './initvar';
import { enforceMvuSchemasOnVars, type MvuObjectSchemaNode } from './schema';
import type { MvuSnapshot } from '../api';

export type { MvuVariables };
export type MvuVars = MvuVariables;

// 消息可能是 Vue 响应式对象。只复制要交给新状态的分支，并将数组内的对象一同隔离。
function copyValue<T>(value: T): T {
  if (Array.isArray(value)) return value.map(copyValue) as T;
  if (!isPlainObject(value)) return value;
  return Object.fromEntries(Object.entries(value).map(([key, child]) => [key, copyValue(child)])) as T;
}

/** 深度合并(对象递归,数组/标量覆盖) */
export function deepMergeVars(target: Record<string, unknown>, patch: Record<string, unknown>): void {
  for (const [k, v] of Object.entries(patch)) {
    if (k === '__proto__') continue;
    const tv = target[k];
    if (isPlainObject(v) && isPlainObject(tv)) {
      deepMergeVars(tv, v);
    } else {
      target[k] = copyValue(v);
    }
  }
}

/** 按消息顺序回放 mvu 变量快照(extra.mvu),得到当前会话完整 MvuData 状态 */
export function replayMvuVariables(
  msgs: Array<{ role: string; content?: string; extra?: Record<string, unknown> }>,
): MvuVariables {
  const vars = emptyVariables();
  let snapshotSeen = false;
  for (const m of msgs) {
    if (m.role !== 'assistant') continue;
    const snap = (m.extra as { mvu?: MvuSnapshot } | undefined)?.mvu;
    if (!snap?.stat_data) {
      // 无快照的 assistant 消息(开场白):携带 <initvar> 或 <UpdateVariable>/<Update>
      // 且尚未见任何快照时,作为初始变量播种与初始化补丁回放。
      // 一旦快照开始出现则以快照为准(快照生成时已含播种结果),避免复活已删除的键。
      if (
        !snapshotSeen &&
        m.content &&
        (m.content.includes('<initvar>') || hasUpdateVariable(m.content))
      ) {
        const beforeStat = JSON.parse(JSON.stringify(vars.stat_data)) as Record<string, unknown>;
        const parsed = parseUpdateVariable(m.content);
        if (parsed.initvar && Object.keys(vars.stat_data).length === 0) applyInitVarContent(vars, parsed.initvar);
        if (parsed.commands.length > 0) applyCommands(vars, parsed.commands);
        enforceMvuSchemasOnVars(vars);
        vars.delta_data = computeDeltaData(beforeStat, vars.stat_data, vars.display_data);
      }
      continue;
    }
    snapshotSeen = true;
    const delta = isPlainObject(snap.delta_data) ? snap.delta_data : undefined;
    const beforeStat = delta ? undefined : copyValue(vars.stat_data);
    deepMergeVars(vars.stat_data, snap.stat_data);
    deepMergeVars(vars.display_data, snap.display_data ?? snap.stat_data);
    if (snap.schema && typeof snap.schema === 'object' && !Array.isArray(snap.schema) && snap.schema.type === 'object') {
      const incomingSchema: MvuObjectSchemaNode = {
        type: 'object',
        properties:
          snap.schema.properties && typeof snap.schema.properties === 'object' && !Array.isArray(snap.schema.properties)
            ? (snap.schema.properties as MvuObjectSchemaNode['properties'])
            : {},
        extensible: typeof snap.schema.extensible === 'boolean' ? snap.schema.extensible : undefined,
        recursiveExtensible:
          typeof snap.schema.recursiveExtensible === 'boolean' ? snap.schema.recursiveExtensible : undefined,
        template: snap.schema.template,
      };
      vars.schema = mergeMvuSchemas(vars.schema, incomingSchema);
    }
    if (snap.initialized_lorebooks && typeof snap.initialized_lorebooks === 'object' && !Array.isArray(snap.initialized_lorebooks)) {
      vars.initialized_lorebooks = {
        ...(vars.initialized_lorebooks ?? {}),
        ...snap.initialized_lorebooks,
      };
    }
    vars.delta_data = delta ? copyValue(delta) : computeDeltaData(beforeStat, vars.stat_data, vars.display_data);
  }
  // 合并结构和世界书时会保留原模板及条目引用，只需在返回前隔离一次。
  vars.schema = copyValue(vars.schema);
  vars.initialized_lorebooks = copyValue(vars.initialized_lorebooks);
  return vars;
}

/**
 * 世界书 [InitVar] 播种:把角色可用 [InitVar] 条目(可禁用)作为变量树的**地板**。
 * 语义:**补齐缺失,不覆盖已有**,并合并 schema 与 initialized_lorebooks 去重表。
 */
export function withInitVarSeed(vars: MvuVariables, entries: Record<string, string>): MvuVariables {
  const list = Object.entries(entries ?? {});
  if (list.length === 0) return vars;
  const seeded = collectInitVars(list.map(([comment, content]) => ({ comment, content })));
  if (Object.keys(seeded.stat_data).length === 0) return vars;
  const mergedBooks = {
    ...(vars.initialized_lorebooks ?? {}),
    ...(seeded.initialized_lorebooks ?? {}),
  };
  if (Object.keys(vars.stat_data).length === 0) {
    return {
      stat_data: seeded.stat_data,
      display_data: seeded.display_data,
      delta_data: vars.delta_data ?? {},
      schema: mergeMvuSchemas(vars.schema, seeded.schema),
      initialized_lorebooks: mergedBooks,
    };
  }
  const stat = fillMissing(vars.stat_data, seeded.stat_data);
  if (stat === vars.stat_data) {
    // 已有路径全部齐全且无新 lorebook 需登记时返回原引用，避免无意义重渲染
    const existingBooks = vars.initialized_lorebooks ?? {};
    const hasNewBook = Object.keys(seeded.initialized_lorebooks ?? {}).some((k) => !(k in existingBooks));
    if (!hasNewBook) return vars;
    return {
      ...vars,
      schema: mergeMvuSchemas(vars.schema, seeded.schema),
      initialized_lorebooks: mergedBooks,
    };
  }
  const disp = fillMissing(vars.display_data, seeded.display_data);
  return {
    stat_data: stat,
    display_data: disp,
    delta_data: vars.delta_data ?? {},
    schema: mergeMvuSchemas(vars.schema, seeded.schema),
    initialized_lorebooks: mergedBooks,
  };
}

/** 返回 base 优先、seed 只补缺失路径的新对象;无缺失时返回 base 本体(调用方据此判同一引用) */
function fillMissing(base: Record<string, unknown>, seed: Record<string, unknown>): Record<string, unknown> {
  let out: Record<string, unknown> | null = null;
  for (const key of Object.keys(seed)) {
    const sv = seed[key];
    if (!(key in base)) {
      out = out ?? { ...base };
      out[key] = sv;
      continue;
    }
    const bv = base[key];
    if (isPlainObject(bv) && isPlainObject(sv)) {
      const merged = fillMissing(bv, sv);
      if (merged !== bv) {
        out = out ?? { ...base };
        out[key] = merged;
      }
    }
  }
  return out ?? base;
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return v !== null && typeof v === 'object' && !Array.isArray(v);
}

/**
 * 深拷贝并应用 UpdateVariable 命令,执行 schema 校验/强转与真实 delta_data 计算,返回新变量树。
 * initvarRaw:消息携带的 <initvar> 段,仅在变量树为空时先播种再应用命令。
 */
export function applyMvuCommands(
  current: MvuVariables,
  commands: UpdateCommand[],
  initvarRaw?: string,
  opts?: ApplyCommandOptions & { requireComplete?: boolean },
): MvuVariables {
  const vars: MvuVariables = {
    stat_data: JSON.parse(JSON.stringify(current.stat_data ?? {})) as Record<string, unknown>,
    display_data: JSON.parse(JSON.stringify(current.display_data ?? {})) as Record<string, unknown>,
    delta_data: {},
    schema: current.schema
      ? (JSON.parse(JSON.stringify(current.schema)) as MvuObjectSchemaNode)
      : { type: 'object', properties: {} },
    initialized_lorebooks: current.initialized_lorebooks
      ? (JSON.parse(JSON.stringify(current.initialized_lorebooks)) as Record<string, unknown[]>)
      : {},
  };
  const beforeStat = JSON.parse(JSON.stringify(vars.stat_data)) as Record<string, unknown>;
  if (initvarRaw && Object.keys(vars.stat_data).length === 0) {
    applyInitVarContent(vars, initvarRaw);
  }
  if (opts?.requireComplete) {
    // 手动重演会覆盖已保存的进度。任一操作失败时舍弃本次副本，避免返回部分结果。
    for (const cmd of commands) {
      if (cmd.op === 'delta') {
        const value = cmd.segments?.length ? pathGetSegments(vars.stat_data, cmd.segments) : pathGet(vars.stat_data, cmd.path);
        if (value === undefined) throw new Error('缺少增减指令需要的起始变量，请改用更早的快照。');
      }
      if (!applyUpdate(vars, cmd, opts)) throw new Error('有变量指令无法应用，已保留原进度。');
    }
  } else {
    applyCommands(vars, commands, opts);
  }
  enforceMvuSchemasOnVars(vars, current);
  vars.delta_data = computeDeltaData(beforeStat, vars.stat_data, vars.display_data);
  return vars;
}
