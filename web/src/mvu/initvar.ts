// [InitVar] 世界书条目初始化:mvu 约定 —— 名字含 [InitVar] 的条目(可禁用)提供变量初始值。
// 条目内容支持 _.set(...) 语句、YAML(真实 js-yaml)、JSON/JSON5,自动提取 $meta/$arrayMeta/$__META_EXTENSIBLE__$
// schema 并递归清理元数据,同时以 initialized_lorebooks 做世界书级去重追踪。
// 约定源自 MagVarUpdate(原作者:MagicalAstrogy,github.com/MagicalAstrogy/MagVarUpdate,MIT)。
import type { JsonValue } from './parser';
import type { MvuObjectSchemaNode } from './schema';
import { displayChange, isStatLeafArray, unwrapStatLeaf } from './unwrap';
import type { MvuVariables } from './variables';
import {
  deepMerge,
  emptyVariables,
  parseInitVarContent,
  pathGet,
  pathSet,
  pathSetSegments,
  statPair,
} from './variables';

export interface InitVarEntry {
  comment: string;
  content: string;
  /** 可选世界书名（用于 initialized_lorebooks 去重；缺省按 comment 追踪） */
  lorebook?: string;
}

/** 是否应视为 InitVar 条目(大小写不敏感,兼容 [InitialVariables] 别名;
 *  社区卡标签大小写随意,如碧蓝卡 `[initvar]变量初始化` 全小写——
 *  与后端 is_init_var_comment 保持同一谓词,避免双过滤分叉) */
export function isInitVarEntry(comment: string): boolean {
  const upper = comment.toUpperCase();
  return upper.includes('[INITVAR]') || upper.includes('[INITIALVARIABLES]');
}

/** 合并两棵 MvuObjectSchemaNode（保留既有属性与约束，新属性补齐） */
export function mergeMvuSchemas(
  base: MvuObjectSchemaNode | undefined,
  incoming: MvuObjectSchemaNode | undefined,
): MvuObjectSchemaNode | undefined {
  if (!incoming) return base;
  if (!base) return JSON.parse(JSON.stringify(incoming)) as MvuObjectSchemaNode;
  const mergedProps = { ...base.properties };
  for (const [k, v] of Object.entries(incoming.properties ?? {})) {
    const existing = mergedProps[k];
    if (existing?.type === 'object' && v.type === 'object') {
      const sub = mergeMvuSchemas(existing, v);
      if (sub) mergedProps[k] = { ...sub, ...(v.required ?? existing.required ? { required: v.required ?? existing.required } : {}) };
    } else {
      mergedProps[k] = JSON.parse(JSON.stringify(v));
    }
  }
  return {
    ...base,
    ...incoming,
    type: 'object',
    properties: mergedProps,
  };
}

/**
 * 将一组 [InitVar] 条目应用到已有 vars（按 `initialized_lorebooks` 去重，已初始化的世界书跳过）。
 * 返回是否实际产生了新初始化。
 */
export function applyInitVarEntries(vars: MvuVariables, entries: InitVarEntry[]): boolean {
  if (!vars.initialized_lorebooks || Array.isArray(vars.initialized_lorebooks)) {
    vars.initialized_lorebooks = {};
  }
  // 按 lorebook（缺省用 comment）分组，保证同一世界书内的多条 [InitVar] 在首次初始化时全部生效，
  // 初始化完成后写入 initialized_lorebooks，后续重复调用不再覆盖进行中进度。
  const groups = new Map<string, InitVarEntry[]>();
  for (const e of entries) {
    if (!isInitVarEntry(e.comment)) continue;
    const bookKey = e.lorebook && e.lorebook.trim() ? e.lorebook.trim() : e.comment;
    if (Object.prototype.hasOwnProperty.call(vars.initialized_lorebooks, bookKey)) continue;
    let list = groups.get(bookKey);
    if (!list) {
      list = [];
      groups.set(bookKey, list);
    }
    list.push(e);
  }
  let anyApplied = false;
  for (const [bookKey, list] of groups) {
    const appliedComments: string[] = [];
    for (const e of list) {
      if (applyInitVarContent(vars, e.content)) {
        appliedComments.push(e.comment);
        anyApplied = true;
      }
    }
    if (appliedComments.length > 0) {
      vars.initialized_lorebooks[bookKey] = appliedComments;
    }
  }
  return anyApplied;
}

/** 从一组条目收集初始变量(条目顺序即应用顺序，记录 initialized_lorebooks 与 schema) */
export function collectInitVars(entries: InitVarEntry[]): MvuVariables {
  const vars = emptyVariables();
  applyInitVarEntries(vars, entries);
  return vars;
}

/**
 * 把一段 initvar 内容(_.set 语句 / YAML / JSON / JSON5)并入变量树:
 * stat_data 深度合并(叶子为 [值,"初始"]，清理 $meta 标记),display_data 镜像 "v->v(初始)",
 * schema 合并提取出的约束/模板。返回是否实际并入了解析到的变量。
 */
export function applyInitVarContent(vars: MvuVariables, content: string): boolean {
  if (!content) return false;
  const { statData: collected, schema } = parseInitVarContent(content);
  if (Object.keys(collected).length === 0) return false;
  deepMerge(vars.stat_data, collected);
  mirrorDisplay(vars, collected);
  if (schema) {
    vars.schema = mergeMvuSchemas(vars.schema, schema);
  }
  return true;
}

function mirrorDisplay(vars: MvuVariables, collected: Record<string, unknown>): void {
  const walk = (segs: string[], node: Record<string, unknown>): void => {
    for (const [k, v] of Object.entries(node)) {
      const nextSegs = [...segs, k];
      if (isStatLeafArray(v)) {
        const val = unwrapStatLeaf(v) as JsonValue;
        const reason = v[1] || '初始';
        pathSetSegments(vars.display_data, nextSegs, displayChange(val, val, reason));
      } else if (typeof v === 'object' && v !== null && !Array.isArray(v)) {
        walk(nextSegs, v as Record<string, unknown>);
      } else {
        pathSetSegments(vars.display_data, nextSegs, displayChange(v, v, '初始'));
      }
    }
  };
  walk([], collected);
}

// 复导出常用符号,避免调用方多处 import
export { pathGet, pathSet, statPair, deepMerge };
