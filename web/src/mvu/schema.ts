// schema.ts — MVU Schema 提取、元数据清理、模板自动播种与 Zod 校验/强转执行器（L1 纯模块）。
// 对齐 MagVarUpdate schema.ts + mvu_zod registerMvuSchema 契约。
import { unwrapStatTree, wrapStatTree } from './unwrap';

/** MagVarUpdate 数组可扩展魔法标记 */
export const EXTENSIBLE_MARKER = '$__META_EXTENSIBLE__$';

const FORBIDDEN_KEYS = new Set(['__proto__', 'constructor', 'prototype']);

export interface MvuMeta {
  extensible?: boolean;
  recursiveExtensible?: boolean;
  required?: string[];
  template?: unknown;
  strictTemplate?: boolean;
  concatTemplateArray?: boolean;
  strictSet?: boolean;
  [key: string]: unknown;
}

export interface MvuObjectSchemaNode {
  type: 'object';
  properties: Record<string, MvuSchemaNode & { required?: boolean }>;
  extensible?: boolean;
  recursiveExtensible?: boolean;
  template?: unknown;
  strictTemplate?: boolean;
  concatTemplateArray?: boolean;
  strictSet?: boolean;
}

export interface MvuArraySchemaNode {
  type: 'array';
  elementType: MvuSchemaNode;
  extensible?: boolean;
  recursiveExtensible?: boolean;
  template?: unknown;
}

export interface MvuPrimitiveSchemaNode {
  type: 'string' | 'number' | 'boolean' | 'any';
}

export type MvuSchemaNode = MvuObjectSchemaNode | MvuArraySchemaNode | MvuPrimitiveSchemaNode;

export interface ZodLikeDef {
  kind?: string;
  shape?: Record<string, ZodLikeSchema>;
  meta?: Record<string, unknown>;
  extensible?: boolean;
  strict?: boolean;
  val?: ZodLikeSchema;
  key?: ZodLikeSchema | null;
  item?: ZodLikeSchema;
  items?: ZodLikeSchema[];
  options?: unknown[];
  value?: unknown;
  hasDefault?: boolean;
  defaultVal?: unknown;
  hasCatch?: boolean;
  catchVal?: unknown;
  coerce?: 'number' | 'string' | 'boolean' | 'date' | null;
  optional?: boolean;
  nullable?: boolean;
  minVal?: number | null;
  maxVal?: number | null;
  intOnly?: boolean;
  nonEmpty?: boolean;
  transforms?: Array<(v: unknown) => unknown>;
  refines?: Array<(v: unknown) => boolean>;
  pipeTarget?: ZodLikeSchema;
  getter?: () => ZodLikeSchema;
  description?: string;
  [key: string]: unknown;
}

export interface ZodLikeSchema {
  _def?: ZodLikeDef;
  shape?: Record<string, ZodLikeSchema>;
  options?: unknown[];
  parse?: (input: unknown) => unknown;
  safeParse?: (input: unknown) => { success: boolean; data?: unknown; error?: unknown };
  parseAsync?: (input: unknown) => Promise<unknown>;
  safeParseAsync?: (input: unknown) => Promise<{ success: boolean; data?: unknown; error?: unknown }>;
  [key: string]: unknown;
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return v !== null && typeof v === 'object' && !Array.isArray(v) && !(v instanceof Date);
}

function cloneJson<T>(v: T): T {
  const cloned = cloneJsonValue(v);
  return cloned as T;
}

function cloneJsonValue(v: unknown): unknown {
  if (v === null || v === undefined || typeof v !== 'object') return v;
  if (v instanceof Date) return new Date(v.getTime());
  if (Array.isArray(v)) return v.map((item) => cloneJsonValue(item));
  const out: Record<string, unknown> = {};
  for (const k of Object.keys(v as Record<string, unknown>)) {
    if (FORBIDDEN_KEYS.has(k)) continue;
    out[k] = cloneJsonValue((v as Record<string, unknown>)[k]);
  }
  return out;
}

function deepMergeDefaults(template: unknown, value: unknown): unknown {
  if (!isPlainObject(template) || !isPlainObject(value)) return value;
  const out = cloneJson(template);
  for (const [k, v] of Object.entries(value)) {
    if (FORBIDDEN_KEYS.has(k)) continue;
    if (isPlainObject(v) && isPlainObject(out[k])) {
      out[k] = deepMergeDefaults(out[k], v);
    } else if (v !== undefined) {
      out[k] = cloneJson(v);
    }
  }
  return out;
}

/** 将模板应用到新增值上（值的显式字段优先于模板默认值） */
export function applyTemplate(
  value: unknown,
  template: unknown,
  opts?: { strictTemplate?: boolean; concatTemplateArray?: boolean },
): unknown {
  if (template === undefined) return value;
  if (isPlainObject(value) && isPlainObject(template)) {
    return deepMergeDefaults(template, value);
  }
  if (Array.isArray(value) && Array.isArray(template)) {
    if (opts?.concatTemplateArray !== false) {
      return [...cloneJson(value), ...cloneJson(template)];
    }
    const merged = cloneJson(template);
    for (let i = 0; i < value.length; i += 1) merged[i] = cloneJson(value[i]);
    return merged;
  }
  if (!isPlainObject(value) && !Array.isArray(value) && Array.isArray(template)) {
    if (opts?.strictTemplate) return value;
    return [value, ...cloneJson(template)];
  }
  return value;
}

/** 检查数组元素是否为 `{ $arrayMeta: true, $meta: ... }` 元数据占位元素 */
function isArrayMetaElement(item: unknown): item is { $arrayMeta: true; $meta: MvuMeta } {
  return (
    isPlainObject(item) &&
    item.$arrayMeta === true &&
    '$meta' in item &&
    isPlainObject(item.$meta)
  );
}

/** 递归清理数据中的 `$meta`、`$arrayMeta` 元素与 `$__META_EXTENSIBLE__$` 魔法标记 */
export function cleanUpMetadata(data: unknown): void {
  if (Array.isArray(data)) {
    for (let i = data.length - 1; i >= 0; i -= 1) {
      if (data[i] === EXTENSIBLE_MARKER || isArrayMetaElement(data[i])) {
        data.splice(i, 1);
      } else {
        cleanUpMetadata(data[i]);
      }
    }
    return;
  }
  if (isPlainObject(data)) {
    delete data.$meta;
    for (const k of Object.keys(data)) {
      cleanUpMetadata(data[k]);
    }
  }
}

/**
 * 从带有 `$meta` / `$arrayMeta` / `$__META_EXTENSIBLE__$` 的原始对象提取 MvuSchemaNode。
 * 仅在显式声明 `$meta.extensible: false` 时写入 `extensible: false`，避免影响未声明 schema 的普通卡片。
 */
export function generateMvuSchema(
  data: unknown,
  oldSchema?: MvuSchemaNode,
  parentRecursiveExtensible?: boolean,
): MvuSchemaNode {
  if (Array.isArray(data)) {
    const oldArr = oldSchema?.type === 'array' ? oldSchema : undefined;
    let extensible = oldArr?.extensible;
    let recursiveExtensible = oldArr?.recursiveExtensible ?? parentRecursiveExtensible;
    let template = oldArr?.template;
    const cleanedItems: unknown[] = [];
    for (const item of data) {
      if (item === EXTENSIBLE_MARKER) {
        extensible = true;
        continue;
      }
      if (isArrayMetaElement(item)) {
        if (typeof item.$meta.extensible === 'boolean') extensible = item.$meta.extensible;
        if (typeof item.$meta.recursiveExtensible === 'boolean') {
          recursiveExtensible = item.$meta.recursiveExtensible;
        }
        if (item.$meta.template !== undefined) template = cloneJson(item.$meta.template);
        continue;
      }
      cleanedItems.push(item);
    }
    if (extensible === undefined && parentRecursiveExtensible === true) extensible = true;
    const node: MvuArraySchemaNode = {
      type: 'array',
      elementType:
        cleanedItems.length > 0
          ? generateMvuSchema(cleanedItems[0], oldArr?.elementType, recursiveExtensible)
          : (oldArr?.elementType ?? { type: 'any' }),
      ...(extensible !== undefined ? { extensible } : {}),
      ...(recursiveExtensible !== undefined ? { recursiveExtensible } : {}),
      ...(template !== undefined ? { template } : {}),
    };
    return node;
  }

  if (isPlainObject(data)) {
    const oldObj = oldSchema?.type === 'object' ? oldSchema : undefined;
    const meta = isPlainObject(data.$meta) ? (data.$meta as MvuMeta) : undefined;
    let extensible = oldObj?.extensible;
    if (typeof meta?.extensible === 'boolean') extensible = meta.extensible;
    else if (meta?.recursiveExtensible === true) extensible = true;
    else if (extensible === undefined && parentRecursiveExtensible === true) extensible = true;

    let recursiveExtensible = oldObj?.recursiveExtensible ?? parentRecursiveExtensible;
    if (typeof meta?.recursiveExtensible === 'boolean') {
      recursiveExtensible = meta.recursiveExtensible;
    }

    const template =
      meta?.template !== undefined
        ? cloneJson(meta.template)
        : oldObj?.template !== undefined
          ? cloneJson(oldObj.template)
          : undefined;

    const properties: Record<string, MvuSchemaNode & { required?: boolean }> = {};
    const childRecursive = extensible === false ? false : recursiveExtensible;

    // 保留旧 schema 中已有属性定义
    if (oldObj?.properties) {
      for (const [k, prop] of Object.entries(oldObj.properties)) {
        properties[k] = cloneJson(prop);
      }
    }

    for (const [k, v] of Object.entries(data)) {
      if (k === '$meta' || FORBIDDEN_KEYS.has(k)) continue;
      const oldChild = oldObj?.properties?.[k];
      const childSchema = generateMvuSchema(v, oldChild, childRecursive);
      let required = oldChild?.required;
      if (Array.isArray(meta?.required) && meta.required.includes(k)) {
        required = true;
      } else if (required === undefined && extensible === false) {
        required = true;
      }
      properties[k] = {
        ...childSchema,
        ...(required !== undefined ? { required } : {}),
      };
    }

    const out: MvuObjectSchemaNode = {
      type: 'object',
      properties,
      ...(extensible !== undefined ? { extensible } : {}),
      ...(recursiveExtensible !== undefined ? { recursiveExtensible } : {}),
      ...(template !== undefined ? { template } : {}),
    };
    if (typeof meta?.strictTemplate === 'boolean') out.strictTemplate = meta.strictTemplate;
    else if (oldObj?.strictTemplate !== undefined) out.strictTemplate = oldObj.strictTemplate;
    if (typeof meta?.concatTemplateArray === 'boolean') out.concatTemplateArray = meta.concatTemplateArray;
    else if (oldObj?.concatTemplateArray !== undefined) out.concatTemplateArray = oldObj.concatTemplateArray;
    if (typeof meta?.strictSet === 'boolean') out.strictSet = meta.strictSet;
    else if (oldObj?.strictSet !== undefined) out.strictSet = oldObj.strictSet;
    return out;
  }

  if (typeof data === 'string') return { type: 'string' };
  if (typeof data === 'number') return { type: 'number' };
  if (typeof data === 'boolean') return { type: 'boolean' };
  return { type: 'any' };
}

/** 检测 MvuObjectSchemaNode 是否带有实际约束（extensible:false 或 template） */
export function hasObjectSchemaConstraints(node: MvuSchemaNode | undefined): boolean {
  if (!node) return false;
  if (node.type === 'object') {
    if (node.extensible === false || node.template !== undefined) return true;
    for (const child of Object.values(node.properties ?? {})) {
      if (hasObjectSchemaConstraints(child)) return true;
    }
    return false;
  }
  if (node.type === 'array') {
    return node.extensible === false || node.template !== undefined || hasObjectSchemaConstraints(node.elementType);
  }
  return false;
}

/** 按 MvuObjectSchemaNode 执行 extensible:false 未知键裁剪与 template 新键自动播种 */
function enforceObjectSchemaNode(
  value: unknown,
  schema: MvuSchemaNode,
  prevValue: unknown,
  rootOpts: { strictTemplate?: boolean; concatTemplateArray?: boolean },
): unknown {
  if (schema.type === 'object' && isPlainObject(value)) {
    const prevObj = isPlainObject(prevValue) ? prevValue : undefined;
    const out: Record<string, unknown> = {};
    for (const [k, rawVal] of Object.entries(value)) {
      if (FORBIDDEN_KEYS.has(k)) continue;
      const propSchema = schema.properties?.[k];
      if (!propSchema && schema.extensible === false) {
        // 不可扩展对象拒绝未知键
        continue;
      }
      let nextVal = rawVal;
      const isNewKey = !prevObj || !(k in prevObj);
      if (schema.template !== undefined && !propSchema && isNewKey) {
        nextVal = applyTemplate(nextVal, schema.template, rootOpts);
      }
      if (propSchema) {
        nextVal = enforceObjectSchemaNode(nextVal, propSchema, prevObj?.[k], rootOpts);
      }
      out[k] = nextVal;
    }
    return out;
  }
  if (schema.type === 'array' && Array.isArray(value)) {
    const prevArr = Array.isArray(prevValue) ? prevValue : [];
    return value.map((item, idx) => {
      let nextItem = item;
      if (schema.template !== undefined && idx >= prevArr.length) {
        nextItem = applyTemplate(nextItem, schema.template, rootOpts);
      }
      return enforceObjectSchemaNode(nextItem, schema.elementType, prevArr[idx], rootOpts);
    });
  }
  return value;
}

/** 在 Zod.parse 前对 schema 中定义的 meta.template 做新键自动播种，并预清理 extensible:false 未知键 */
function preProcessByZodSchema(
  value: unknown,
  schema: ZodLikeSchema | undefined,
  prevValue: unknown,
): unknown {
  if (!schema || typeof schema !== 'object') return value;
  const def = schema._def;
  const shape = schema.shape ?? def?.shape;
  const meta = def?.meta;
  const template = meta?.template;
  const isStrictOrClosed =
    def?.strict === true ||
    def?.extensible === false ||
    meta?.extensible === false;

  if ((def?.kind === 'object' || shape) && isPlainObject(value)) {
    const prevObj = isPlainObject(prevValue) ? prevValue : undefined;
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) {
      if (FORBIDDEN_KEYS.has(k)) continue;
      const sub = shape?.[k];
      if (!sub && isStrictOrClosed) continue;
      let next = v;
      if (!sub && template !== undefined && (!prevObj || !(k in prevObj))) {
        next = applyTemplate(next, template);
      }
      out[k] = sub ? preProcessByZodSchema(next, sub, prevObj?.[k]) : next;
    }
    return out;
  }

  if (def?.kind === 'record' && isPlainObject(value)) {
    const prevObj = isPlainObject(prevValue) ? prevValue : undefined;
    const valSchema = def.val;
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) {
      if (FORBIDDEN_KEYS.has(k)) continue;
      let next = v;
      if (template !== undefined && (!prevObj || !(k in prevObj))) {
        next = applyTemplate(next, template);
      }
      out[k] = valSchema ? preProcessByZodSchema(next, valSchema, prevObj?.[k]) : next;
    }
    return out;
  }

  if (def?.kind === 'array' && Array.isArray(value)) {
    const prevArr = Array.isArray(prevValue) ? prevValue : [];
    return value.map((item, idx) => {
      let next = item;
      if (template !== undefined && idx >= prevArr.length) {
        next = applyTemplate(next, template);
      }
      return def.item ? preProcessByZodSchema(next, def.item, prevArr[idx]) : next;
    });
  }

  return value;
}

/** 使用 ZodLikeSchema 校验与强转对象（整树失败时退回逐键强转，确保单字段异常不拖垮整棵树） */
function applyZodLikeSchema(
  data: Record<string, unknown>,
  schema: ZodLikeSchema,
  prevData?: Record<string, unknown>,
): Record<string, unknown> {
  const prepared = preProcessByZodSchema(data, schema, prevData) as Record<string, unknown>;
  if (typeof schema.safeParse === 'function') {
    const res = schema.safeParse(prepared);
    if (res && res.success && isPlainObject(res.data)) {
      return res.data;
    }
  } else if (typeof schema.parse === 'function') {
    try {
      const parsed = schema.parse(prepared);
      if (isPlainObject(parsed)) return parsed;
    } catch {
      /* 退回逐键强转 */
    }
  }

  // 逐键容错校验：保住其他合法字段的强转/transform，裁剪 extensible:false 未知键
  const def = schema._def;
  const shape = schema.shape ?? def?.shape;
  if (!shape) return prepared;
  const allowUnknown =
    def?.extensible === true || def?.meta?.extensible === true;
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(prepared)) {
    if (FORBIDDEN_KEYS.has(k)) continue;
    const sub = shape[k];
    if (!sub) {
      if (allowUnknown) out[k] = v;
      continue;
    }
    if (typeof sub.safeParse === 'function') {
      const r = sub.safeParse(v);
      if (r && r.success) {
        out[k] = r.data;
      } else if (prevData && k in prevData) {
        out[k] = cloneJson(prevData[k]);
      } else {
        out[k] = v;
      }
    } else {
      out[k] = v;
    }
  }
  for (const [k, sub] of Object.entries(shape)) {
    if (k in out) continue;
    if (sub?._def?.hasDefault && typeof sub.safeParse === 'function') {
      const r = sub.safeParse(undefined);
      if (r && r.success) out[k] = r.data;
    }
  }
  return out;
}

// ---- 全局 MVU Schema 注册表（宿主侧 registerMvuSchema 真实现） ----
const registeredMvuSchemas: Array<ZodLikeSchema | MvuObjectSchemaNode> = [];

function isMvuObjectSchemaNode(s: unknown): s is MvuObjectSchemaNode {
  return isPlainObject(s) && s.type === 'object' && isPlainObject(s.properties);
}

/** 注册 MVU Schema（支持 Zod schema 或 MvuObjectSchemaNode），在后续 MVU 更新时自动执行强转/校验/模板播种 */
export function registerMvuSchema<T extends ZodLikeSchema | MvuObjectSchemaNode>(schema: T): T {
  if (schema && typeof schema === 'object' && !registeredMvuSchemas.includes(schema)) {
    registeredMvuSchemas.push(schema);
  }
  return schema;
}

export function unregisterMvuSchema(schema: ZodLikeSchema | MvuObjectSchemaNode): void {
  const idx = registeredMvuSchemas.indexOf(schema);
  if (idx >= 0) registeredMvuSchemas.splice(idx, 1);
}

export function clearRegisteredMvuSchemas(): void {
  registeredMvuSchemas.length = 0;
}

export function getRegisteredMvuSchemas(): ReadonlyArray<ZodLikeSchema | MvuObjectSchemaNode> {
  return registeredMvuSchemas;
}

/** 对裸值 stat_data 依次执行文档自带 MvuObjectSchemaNode 与全部已注册 Zod schema 校验/强转/模板播种 */
export function validateAndCoerceStatData(
  bareStat: Record<string, unknown>,
  prevBareStat?: Record<string, unknown>,
  extraSchema?: MvuObjectSchemaNode | ZodLikeSchema,
): Record<string, unknown> {
  let current = cloneJson(bareStat);
  if (extraSchema) {
    if (isMvuObjectSchemaNode(extraSchema) && hasObjectSchemaConstraints(extraSchema)) {
      current = enforceObjectSchemaNode(current, extraSchema, prevBareStat, {
        strictTemplate: extraSchema.strictTemplate,
        concatTemplateArray: extraSchema.concatTemplateArray,
      }) as Record<string, unknown>;
    } else if (!isMvuObjectSchemaNode(extraSchema)) {
      current = applyZodLikeSchema(current, extraSchema, prevBareStat);
    }
  }
  for (const s of registeredMvuSchemas) {
    if (isMvuObjectSchemaNode(s)) {
      if (hasObjectSchemaConstraints(s)) {
        current = enforceObjectSchemaNode(current, s, prevBareStat, {
          strictTemplate: s.strictTemplate,
          concatTemplateArray: s.concatTemplateArray,
        }) as Record<string, unknown>;
      }
    } else {
      current = applyZodLikeSchema(current, s, prevBareStat);
    }
  }
  return current;
}

/**
 * 在包含 `[value, reason]` 叶子对的 MvuVariables 上执行 schema 校验/强转/模板播种。
 * 快速路径：无已注册 schema 且 `vars.schema` 无约束时零开销直接返回。
 */
export function enforceMvuSchemasOnVars(
  vars: { stat_data: Record<string, unknown>; schema?: MvuObjectSchemaNode },
  prevVars?: { stat_data?: Record<string, unknown> },
): void {
  const hasDocConstraint = hasObjectSchemaConstraints(vars.schema);
  if (registeredMvuSchemas.length === 0 && !hasDocConstraint) return;
  const bare = unwrapStatTree(vars.stat_data) as Record<string, unknown>;
  const prevBare = prevVars?.stat_data
    ? (unwrapStatTree(prevVars.stat_data) as Record<string, unknown>)
    : undefined;
  const coerced = validateAndCoerceStatData(bare, prevBare, vars.schema);
  vars.stat_data = wrapStatTree(coerced, vars.stat_data) as Record<string, unknown>;
}

// ---- 宿主侧轻量 Zod 链式构建器（与沙箱 lodash-zod-shim 语义对齐） ----
function makeZodNode(kind: string, meta?: Partial<ZodLikeDef>): ZodLikeSchema {
  const cfg: ZodLikeDef = {
    kind,
    transforms: [],
    refines: [],
    hasDefault: false,
    defaultVal: undefined,
    hasCatch: false,
    catchVal: undefined,
    coerce: null,
    shape: undefined,
    optional: false,
    nullable: false,
    minVal: null,
    maxVal: null,
    intOnly: false,
    nonEmpty: false,
    ...(meta ?? {}),
  };
  const derive = (patch: Partial<ZodLikeDef>): ZodLikeSchema =>
    makeZodNode(cfg.kind ?? kind, {
      ...cfg,
      transforms: (cfg.transforms ?? []).slice(),
      refines: (cfg.refines ?? []).slice(),
      ...patch,
    });

  const evalVal = (v: unknown): unknown => {
    let val = v;
    if (val === undefined && cfg.hasDefault) {
      val = typeof cfg.defaultVal === 'function' ? (cfg.defaultVal as () => unknown)() : cloneJson(cfg.defaultVal);
    }
    if (val === undefined) {
      if (cfg.optional || cfg.kind === 'any' || cfg.kind === 'unknown' || cfg.kind === 'undefined' || cfg.kind === 'void') {
        return val;
      }
      throw new Error(`Expected ${cfg.kind}, received undefined`);
    }
    if (val === null) {
      if (cfg.nullable || cfg.kind === 'any' || cfg.kind === 'unknown' || cfg.kind === 'null') {
        return val;
      }
      throw new Error(`Expected ${cfg.kind}, received null`);
    }
    if (cfg.coerce === 'number') val = Number(val);
    else if (cfg.coerce === 'string') val = String(val);
    else if (cfg.coerce === 'boolean') val = Boolean(val);
    else if (cfg.coerce === 'date') val = new Date(val as string | number);

    if (cfg.kind === 'string') {
      if (typeof val !== 'string') throw new Error('Expected string');
      if (cfg.nonEmpty && val.length === 0) throw new Error('String must not be empty');
      if (cfg.minVal !== null && cfg.minVal !== undefined && val.length < cfg.minVal) throw new Error('String too short');
      if (cfg.maxVal !== null && cfg.maxVal !== undefined && val.length > cfg.maxVal) throw new Error('String too long');
    } else if (cfg.kind === 'number') {
      if (typeof val !== 'number' || Number.isNaN(val)) throw new Error('Expected number');
      if (cfg.intOnly && !Number.isInteger(val)) throw new Error('Expected integer');
      if (cfg.minVal !== null && cfg.minVal !== undefined && val < cfg.minVal) throw new Error('Number too small');
      if (cfg.maxVal !== null && cfg.maxVal !== undefined && val > cfg.maxVal) throw new Error('Number too large');
    } else if (cfg.kind === 'boolean') {
      if (typeof val !== 'boolean') throw new Error('Expected boolean');
    } else if (cfg.kind === 'enum' && Array.isArray(cfg.options)) {
      if (!cfg.options.includes(val)) throw new Error('Invalid enum value');
    } else if (cfg.kind === 'literal') {
      if (val !== cfg.value) throw new Error('Invalid literal');
    } else if (cfg.kind === 'union' && Array.isArray(cfg.options)) {
      let matched = false;
      for (const opt of cfg.options as ZodLikeSchema[]) {
        if (opt && typeof opt.safeParse === 'function') {
          const r = opt.safeParse(val);
          if (r.success) {
            val = r.data;
            matched = true;
            break;
          }
        }
      }
      if (!matched) throw new Error('Invalid union value');
    } else if (cfg.kind === 'array') {
      if (!Array.isArray(val)) throw new Error('Expected array');
      if (cfg.nonEmpty && val.length === 0) throw new Error('Array must not be empty');
      if (cfg.minVal !== null && cfg.minVal !== undefined && val.length < cfg.minVal) throw new Error('Array too short');
      if (cfg.maxVal !== null && cfg.maxVal !== undefined && val.length > cfg.maxVal) throw new Error('Array too long');
      const itemParser = cfg.item?.parse;
      if (typeof itemParser === 'function') {
        val = val.map((it) => itemParser(it));
      }
    } else if (cfg.kind === 'object' && cfg.shape) {
      if (!isPlainObject(val)) throw new Error('Expected object');
      const allowUnknown = cfg.extensible === true || cfg.meta?.extensible === true;
      const strict = cfg.strict === true;
      const template = cfg.meta?.template;
      const res: Record<string, unknown> = {};
      for (const k of Object.keys(val)) {
        if (FORBIDDEN_KEYS.has(k)) continue;
        if (k in cfg.shape) continue;
        if (strict) throw new Error(`Unrecognized key: ${k}`);
        if (allowUnknown) {
          res[k] = template !== undefined ? applyTemplate(val[k], template) : val[k];
        }
      }
      for (const k of Object.keys(cfg.shape)) {
        const sub = cfg.shape[k];
        if (sub && typeof sub.parse === 'function' && (k in val || sub._def?.hasDefault)) {
          res[k] = sub.parse(val[k]);
        }
      }
      val = res;
    } else if (cfg.kind === 'record') {
      if (!isPlainObject(val)) throw new Error('Expected record object');
      const valSchema = cfg.val;
      const template = cfg.meta?.template;
      const res: Record<string, unknown> = {};
      for (const k of Object.keys(val)) {
        if (FORBIDDEN_KEYS.has(k)) continue;
        let item = val[k];
        if (template !== undefined) item = applyTemplate(item, template);
        res[k] = valSchema && typeof valSchema.parse === 'function' ? valSchema.parse(item) : item;
      }
      val = res;
    } else if (cfg.kind === 'lazy' && typeof cfg.getter === 'function') {
      const inner = cfg.getter();
      if (inner && typeof inner.parse === 'function') val = inner.parse(val);
    }

    for (const tf of cfg.transforms ?? []) val = tf(val);
    for (const rf of cfg.refines ?? []) {
      if (!rf(val)) throw new Error('Refinement failed');
    }
    if (cfg.pipeTarget && typeof cfg.pipeTarget.parse === 'function') {
      val = cfg.pipeTarget.parse(val);
    }
    return val;
  };

  const node: ZodLikeSchema = {
    _def: cfg,
    shape: cfg.shape,
    options: cfg.options,
    default: (d: unknown) => derive({ hasDefault: true, defaultVal: d }),
    prefault: (d: unknown) => derive({ hasDefault: true, defaultVal: d }),
    optional: () => derive({ optional: true }),
    nullable: () => derive({ nullable: true }),
    nullish: () => derive({ optional: true, nullable: true }),
    min: (n: number) => derive({ minVal: typeof n === 'number' ? n : null }),
    max: (n: number) => derive({ maxVal: typeof n === 'number' ? n : null }),
    int: () => derive({ intOnly: true }),
    positive: () => derive({ minVal: Number.MIN_VALUE }),
    nonnegative: () => derive({ minVal: 0 }),
    negative: () => derive({ maxVal: -Number.MIN_VALUE }),
    finite: () => derive({}),
    length: (n: number) => derive({ minVal: n, maxVal: n }),
    nonempty: () => derive({ nonEmpty: true }),
    trim: () => derive({ transforms: (cfg.transforms ?? []).concat([(x) => (typeof x === 'string' ? x.trim() : x)]) }),
    toLowerCase: () => derive({ transforms: (cfg.transforms ?? []).concat([(x) => (typeof x === 'string' ? x.toLowerCase() : x)]) }),
    toUpperCase: () => derive({ transforms: (cfg.transforms ?? []).concat([(x) => (typeof x === 'string' ? x.toUpperCase() : x)]) }),
    transform: (fn: (v: unknown) => unknown) =>
      derive({ transforms: typeof fn === 'function' ? (cfg.transforms ?? []).concat([fn]) : cfg.transforms }),
    refine: (fn: (v: unknown) => boolean) =>
      derive({ refines: typeof fn === 'function' ? (cfg.refines ?? []).concat([fn]) : cfg.refines }),
    superRefine: () => derive({}),
    describe: (d: string) => derive({ description: d }),
    meta: (m: Record<string, unknown>) =>
      derive({
        meta: { ...(cfg.meta ?? {}), ...(m ?? {}) },
        ...(typeof m?.extensible === 'boolean' ? { extensible: m.extensible } : {}),
      }),
    pipe: (other: ZodLikeSchema) => derive({ pipeTarget: other }),
    catch: (c: unknown) => derive({ hasCatch: true, catchVal: c }),
    array: () => makeZodNode('array', { item: node }),
    extend: (extra: Record<string, ZodLikeSchema>) => derive({ shape: { ...(cfg.shape ?? {}), ...(extra ?? {}) } }),
    merge: (other: ZodLikeSchema) => derive({ shape: { ...(cfg.shape ?? {}), ...(other?.shape ?? {}) } }),
    passthrough: () => derive({ extensible: true, strict: false }),
    strict: () => derive({ extensible: false, strict: true }),
    partial: () => derive({}),
    parse: (v: unknown) => {
      try {
        return evalVal(v);
      } catch (e) {
        if (cfg.hasCatch) {
          return typeof cfg.catchVal === 'function'
            ? (cfg.catchVal as (err: unknown) => unknown)(e)
            : cloneJson(cfg.catchVal);
        }
        throw e;
      }
    },
    safeParse: (v: unknown) => {
      try {
        return { success: true, data: node.parse!(v) };
      } catch (error) {
        return { success: false, error };
      }
    },
    parseAsync: (v: unknown) => Promise.resolve().then(() => node.parse!(v)),
    safeParseAsync: (v: unknown) => Promise.resolve().then(() => node.safeParse!(v)),
  };
  return node;
}

const zodRaw: Record<string, unknown> = {
  object: (shape?: Record<string, ZodLikeSchema>) => makeZodNode('object', { shape: shape ?? {} }),
  strictObject: (shape?: Record<string, ZodLikeSchema>) =>
    makeZodNode('object', { shape: shape ?? {}, extensible: false, strict: true }),
  looseObject: (shape?: Record<string, ZodLikeSchema>) =>
    makeZodNode('object', { shape: shape ?? {}, extensible: true, strict: false }),
  string: () => makeZodNode('string'),
  number: () => makeZodNode('number'),
  int: () => makeZodNode('number', { intOnly: true }),
  boolean: () => makeZodNode('boolean'),
  array: (item?: ZodLikeSchema) => makeZodNode('array', { item }),
  record: (k?: ZodLikeSchema, v?: ZodLikeSchema) =>
    makeZodNode('record', v ? { key: k, val: v } : { key: null, val: k }),
  partialRecord: (k?: ZodLikeSchema, v?: ZodLikeSchema) =>
    makeZodNode('record', v ? { key: k, val: v } : { key: null, val: k }),
  enum: (vals: unknown[]) => {
    const n = makeZodNode('enum', { options: vals ?? [] });
    const valuesMap: Record<string, unknown> = {};
    if (Array.isArray(vals)) for (const x of vals) valuesMap[String(x)] = x;
    n.Values = valuesMap;
    return n;
  },
  literal: (v: unknown) => makeZodNode('literal', { value: v }),
  union: (opts: ZodLikeSchema[]) => makeZodNode('union', { options: opts ?? [] }),
  any: () => makeZodNode('any'),
  unknown: () => makeZodNode('unknown'),
  null: () => makeZodNode('null'),
  undefined: () => makeZodNode('undefined'),
  void: () => makeZodNode('void'),
  never: () => makeZodNode('never'),
  date: () => makeZodNode('date'),
  lazy: (getter: () => ZodLikeSchema) => makeZodNode('lazy', { getter }),
  preprocess: (fn: (v: unknown) => unknown, schema: ZodLikeSchema) =>
    makeZodNode('preprocess', {
      transforms: typeof fn === 'function' ? [fn, (x) => (schema?.parse ? schema.parse(x) : x)] : [],
    }),
  coerce: Object.freeze({
    number: () => makeZodNode('number', { coerce: 'number' }),
    string: () => makeZodNode('string', { coerce: 'string' }),
    boolean: () => makeZodNode('boolean', { coerce: 'boolean' }),
    date: () => makeZodNode('date', { coerce: 'date' }),
  }),
};
zodRaw.z = zodRaw;

export const z = Object.freeze(zodRaw);
