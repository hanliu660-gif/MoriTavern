// mvu 变量树:stat_data(逻辑值,叶子为 [新值, 更新条件])、display_data(展示值,叶子为 "老->新(原因)")、
// delta_data(本轮变更叶子 diff)、schema(约束与模板)与 initialized_lorebooks(世界书去重表)。
// 与 MagVarUpdate 的存储约定一致(原作者:MagicalAstrogy,github.com/MagicalAstrogy/MagVarUpdate,
// MIT),支持嵌套点/括号路径、RFC 6901 JSON Pointer 分段、js-yaml 解析与 _.set 更新。
import { load as yamlLoad } from 'js-yaml';
import type { JsonValue, UpdateCommand } from './parser';
import { parseSetStatement, repairJson5 } from './parser';
import { cleanUpMetadata, generateMvuSchema, type MvuObjectSchemaNode } from './schema';
import { displayChange, isStatLeafArray, unwrapStatLeaf, unwrapStatTree, wrapStatTree } from './unwrap';

export interface MvuVariables {
  stat_data: Record<string, unknown>;
  display_data: Record<string, unknown>;
  delta_data?: Record<string, unknown>;
  schema?: MvuObjectSchemaNode;
  initialized_lorebooks?: Record<string, unknown[]>;
}

export interface ApplyCommandOptions {
  onVariableUpdated?: (
    statData: Record<string, unknown>,
    path: string,
    oldValue: unknown,
    newValue: unknown,
  ) => void;
}

export interface InitVarParseResult {
  statData: Record<string, unknown>;
  schema?: MvuObjectSchemaNode;
}

export function emptyVariables(): MvuVariables {
  return {
    stat_data: {},
    display_data: {},
    delta_data: {},
    schema: { type: 'object', properties: {} },
    initialized_lorebooks: {},
  };
}

/** 危险段:LLM 输出不可信,禁止经路径访问/写入这些键,防原型污染 */
const FORBIDDEN_SEGMENTS = new Set(['__proto__', 'constructor', 'prototype']);

/** 路径是否含危险段(任意一段命中即拒绝) */
function hasForbiddenSegment(segs: string[]): boolean {
  return segs.some((s) => FORBIDDEN_SEGMENTS.has(s));
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v) && !(v instanceof Date);
}

/** 是否为 statPair 包装的数组叶子: `[JsonValue[], reasonString]` */
function isWrappedArrayLeaf(v: unknown): v is [JsonValue[], string] {
  return Array.isArray(v) && v.length === 2 && Array.isArray(v[0]) && typeof v[1] === 'string';
}

/** 是否为 statPair 包装的原始类型叶子(number/boolean/null + reasonString) */
function isWrappedPrimitiveLeaf(v: unknown): v is [number | boolean | null, string] {
  return (
    Array.isArray(v) &&
    v.length === 2 &&
    typeof v[1] === 'string' &&
    (typeof v[0] === 'number' || typeof v[0] === 'boolean' || v[0] === null)
  );
}

/** 是否为未包装的裸数组容器(排除 statPair 叶子对) */
function isRawArrayContainer(v: unknown): v is JsonValue[] {
  return Array.isArray(v) && !isWrappedArrayLeaf(v) && !isWrappedPrimitiveLeaf(v);
}

/** JSON 值深度相等判定(用于 _.remove(arr, value) 与 RFC 6902 test) */
export function jsonEqual(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== typeof b || a === null || b === null) return false;
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
    return a.every((item, idx) => jsonEqual(item, b[idx]));
  }
  if (typeof a === 'object' && typeof b === 'object') {
    const ao = a as Record<string, unknown>;
    const bo = b as Record<string, unknown>;
    const aKeys = Object.keys(ao);
    const bKeys = Object.keys(bo);
    if (aKeys.length !== bKeys.length) return false;
    return aKeys.every((k) => Object.prototype.hasOwnProperty.call(bo, k) && jsonEqual(ao[k], bo[k]));
  }
  return false;
}

/** 路径字符串拆分为段数组（支持点路径 `a.b.c` 与括号路径 `NPC["Dr. Smith"].hp` / `list[0].name`） */
export function parsePathSegments(path: string): string[] {
  if (!path) return [];
  if (!path.includes('[')) return path.split('.');
  const segs: string[] = [];
  const re = /[^.[\]]+|\[(?:'([^']*)'|"([^"]*)"|([^\]]*))\]/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(path)) !== null) {
    const seg = m[1] ?? m[2] ?? m[3] ?? m[0];
    if (seg !== '') segs.push(seg);
  }
  return segs;
}

/** 深度合并并按 stat_data 约定将标量/数组叶子包装为 [value, reason](保留既有未触及键) */
function deepMergeWrapped(
  target: Record<string, unknown>,
  patch: Record<string, unknown>,
  reason: string,
): void {
  for (const [k, v] of Object.entries(patch)) {
    if (FORBIDDEN_SEGMENTS.has(k)) continue;
    const tv = target[k];
    if (isPlainObject(v)) {
      if (isPlainObject(tv)) {
        deepMergeWrapped(tv, v, reason);
      } else {
        const next: Record<string, unknown> = {};
        deepMergeWrapped(next, v, reason);
        target[k] = next;
      }
    } else {
      target[k] = statPair(v as JsonValue, reason);
    }
  }
}

/** 按精确分段数组取值(保留含字面量 `.` 的键,危险段返回 undefined) */
export function pathGetSegments(obj: unknown, segs: string[]): unknown {
  if (segs.length === 0) return obj;
  if (hasForbiddenSegment(segs)) return undefined;
  let cur: unknown = obj;
  for (const seg of segs) {
    if (cur === null || cur === undefined || typeof cur !== 'object') return undefined;
    cur = (cur as Record<string, unknown>)[seg];
  }
  return cur;
}

/** 按精确分段数组设值(自动创建中间对象;数组下标支持数字段;危险段静默跳过) */
export function pathSetSegments(obj: Record<string, unknown>, segs: string[], value: unknown): void {
  if (segs.length === 0) {
    if (typeof value === 'object' && value !== null) {
      Object.assign(obj, value);
    }
    return;
  }
  if (hasForbiddenSegment(segs)) return;
  let cur: Record<string, unknown> = obj;
  for (let i = 0; i < segs.length - 1; i++) {
    const seg = segs[i];
    const next = cur[seg];
    const isIndex = /^\d+$/.test(segs[i + 1]);
    if (typeof next !== 'object' || next === null) {
      const created: unknown = isIndex ? [] : {};
      cur[seg] = created;
      cur = created as Record<string, unknown>;
    } else {
      cur = next as Record<string, unknown>;
    }
  }
  cur[segs[segs.length - 1]] = value;
}

/** 按精确分段数组删除键或数组元素(数组用 splice 避免稀疏空洞;危险段静默跳过) */
export function pathDeleteSegments(obj: Record<string, unknown>, segs: string[]): void {
  if (segs.length === 0 || hasForbiddenSegment(segs)) return;
  let cur: unknown = obj;
  for (let i = 0; i < segs.length - 1; i++) {
    if (cur === null || cur === undefined || typeof cur !== 'object') return;
    if (isWrappedArrayLeaf(cur)) cur = cur[0];
    cur = (cur as Record<string, unknown>)[segs[i]];
  }
  if (cur === null || cur === undefined || typeof cur !== 'object') return;
  if (isWrappedArrayLeaf(cur)) cur = cur[0];
  const last = segs[segs.length - 1];
  if (Array.isArray(cur)) {
    if (/^\d+$/.test(last)) {
      const idx = Number(last);
      if (idx >= 0 && idx < cur.length) {
        cur.splice(idx, 1);
      }
    }
    return;
  }
  delete (cur as Record<string, unknown>)[last];
}

/** lodash 子集:按点/括号路径取值(危险段返回 undefined) */
export function pathGet(obj: unknown, path: string): unknown {
  if (path === '') return obj;
  return pathGetSegments(obj, parsePathSegments(path));
}

/** lodash 子集:按点/括号路径设值(自动创建中间对象;数组下标支持 `a.0.b`;危险段静默跳过) */
export function pathSet(obj: Record<string, unknown>, path: string, value: unknown): void {
  if (path === '') {
    if (typeof value === 'object' && value !== null) {
      Object.assign(obj, value);
    }
    return;
  }
  pathSetSegments(obj, parsePathSegments(path), value);
}

/** stat_data 叶子是 [新值, 原因] 数组 → 取其 [0] 作为实际值(实现见 unwrap.ts) */
export function statValue(stat: unknown): JsonValue | undefined {
  return unwrapStatLeaf(stat) as JsonValue | undefined;
}

/** 把普通值包装为 [value, reason] 存储对 */
export function statPair(value: JsonValue, reason: string): [JsonValue, string] {
  return [value, reason];
}

/** 按点/括号路径删除键或数组元素(与后端 remove_path 语义一致:数组用 splice 避免稀疏空洞;危险段静默跳过) */
export function pathDelete(obj: Record<string, unknown>, path: string): void {
  if (path === '') return;
  pathDeleteSegments(obj, parsePathSegments(path));
}

/** 写入 stat_data 与 display_data 的常规赋值逻辑(对象递归包装,标量/数组按叶子对写入) */
function applySetValueSegments(
  vars: MvuVariables,
  segs: string[],
  displayPath: string,
  oldFallback: JsonValue,
  newValue: JsonValue,
  reason: string,
  opts?: ApplyCommandOptions,
): void {
  const oldActual = pathGetSegments(vars.stat_data, segs);
  const oldVal = statValue(oldActual) ?? oldFallback;
  if (newValue !== null && typeof newValue === 'object' && !Array.isArray(newValue)) {
    pathSetSegments(vars.stat_data, segs, wrapStatTree(newValue, oldActual));
    pathSetSegments(vars.display_data, segs, JSON.parse(JSON.stringify(newValue)));
    opts?.onVariableUpdated?.(vars.stat_data, displayPath, oldVal, newValue);
    return;
  }
  pathSetSegments(vars.stat_data, segs, statPair(newValue, reason));
  pathSetSegments(vars.display_data, segs, displayChange(oldVal ?? '', newValue, reason));
  opts?.onVariableUpdated?.(vars.stat_data, displayPath, oldVal, newValue);
}

/** 应用一条更新命令到变量树(支持精确 segments、copy 与 test;返回 true 表示成功/断言通过) */
export function applyUpdate(
  vars: MvuVariables,
  cmd: UpdateCommand,
  opts?: ApplyCommandOptions,
): boolean {
  const segs = cmd.segments && cmd.segments.length > 0 ? cmd.segments : parsePathSegments(cmd.path);
  const fromSegs =
    cmd.fromSegments && cmd.fromSegments.length > 0
      ? cmd.fromSegments
      : cmd.from
        ? parsePathSegments(cmd.from)
        : [];
  const labelPath = cmd.path || segs.join('.');

  if (segs.length > 0 && hasForbiddenSegment(segs)) return false;
  if (fromSegs.length > 0 && hasForbiddenSegment(fromSegs)) return false;

  if (cmd.op === 'test') {
    const raw = pathGetSegments(vars.stat_data, segs);
    if (raw === undefined) return false;
    const logical = unwrapStatTree(raw);
    return jsonEqual(logical, cmd.newValue);
  }

  if (cmd.op === 'copy') {
    if (fromSegs.length === 0 || segs.length === 0) return false;
    const rawFrom = pathGetSegments(vars.stat_data, fromSegs);
    if (rawFrom === undefined) return false;
    const cloned = JSON.parse(JSON.stringify(rawFrom)) as unknown;
    if (isPlainObject(cloned)) {
      const oldActual = pathGetSegments(vars.stat_data, segs);
      pathSetSegments(vars.stat_data, segs, cloned);
      const disp = unwrapStatTree(cloned);
      pathSetSegments(vars.display_data, segs, JSON.parse(JSON.stringify(disp)));
      opts?.onVariableUpdated?.(vars.stat_data, labelPath, oldActual, disp);
      return true;
    }
    const val = (isStatLeafArray(cloned) ? cloned[0] : cloned) as JsonValue;
    applySetValueSegments(vars, segs, labelPath, null, val, cmd.reason || '复制', opts);
    return true;
  }

  if (cmd.op === 'delta') {
    const isNumericDelta =
      typeof cmd.newValue === 'number' ||
      (typeof cmd.newValue === 'string' && cmd.newValue.trim() !== '' && Number.isFinite(Number(cmd.newValue)));
    if (!isNumericDelta) return false;
    const oldActual = pathGetSegments(vars.stat_data, segs);
    const oldVal = statValue(oldActual);
    const base = typeof oldVal === 'number' ? oldVal : Number(oldVal ?? 0);
    const delta = typeof cmd.newValue === 'number' ? cmd.newValue : Number(cmd.newValue);
    if (Number.isFinite(base) && Number.isFinite(delta)) {
      const newVal = parseFloat((base + delta).toPrecision(12));
      pathSetSegments(vars.stat_data, segs, statPair(newVal, cmd.reason));
      pathSetSegments(vars.display_data, segs, displayChange(base, newVal, cmd.reason));
      opts?.onVariableUpdated?.(vars.stat_data, labelPath, base, newVal);
      return true;
    }
    return false;
  }

  if (cmd.op === 'insert') {
    if (segs.length === 0) return false;
    const last = segs[segs.length - 1];
    const parentSegs = segs.slice(0, -1);
    const parent = parentSegs.length === 0 ? vars.stat_data : pathGetSegments(vars.stat_data, parentSegs);
    if (isWrappedArrayLeaf(parent)) {
      const next = [...parent[0]];
      if (last === '-') {
        next.push(cmd.newValue);
      } else if (/^\d+$/.test(last)) {
        next.splice(Math.min(Number(last), next.length), 0, cmd.newValue);
      } else {
        return false;
      }
      pathSetSegments(vars.stat_data, parentSegs, statPair(next, cmd.reason || parent[1]));
      pathSetSegments(vars.display_data, parentSegs, displayChange(JSON.stringify(parent[0]), JSON.stringify(next), cmd.reason));
      opts?.onVariableUpdated?.(vars.stat_data, parentSegs.join('.'), parent[0], next);
      return true;
    }
    if (isRawArrayContainer(parent)) {
      const before = JSON.stringify(parent);
      const beforeCopy = [...parent];
      if (last === '-') {
        parent.push(cmd.newValue);
      } else if (/^\d+$/.test(last)) {
        parent.splice(Math.min(Number(last), parent.length), 0, cmd.newValue);
      } else {
        return false;
      }
      pathSetSegments(vars.display_data, parentSegs, displayChange(before, JSON.stringify(parent), cmd.reason));
      opts?.onVariableUpdated?.(vars.stat_data, parentSegs.join('.'), beforeCopy, [...parent]);
      return true;
    }
    if (last === '-' && (parent === undefined || parent === null)) {
      const next: JsonValue[] = [cmd.newValue];
      pathSetSegments(vars.stat_data, parentSegs, statPair(next, cmd.reason));
      pathSetSegments(vars.display_data, parentSegs, displayChange('[]', JSON.stringify(next), cmd.reason));
      opts?.onVariableUpdated?.(vars.stat_data, parentSegs.join('.'), [], next);
      return true;
    }
    applySetValueSegments(vars, segs, labelPath, cmd.oldValue, cmd.newValue, cmd.reason, opts);
    return true;
  }

  if (cmd.op === 'assign') {
    const existing = segs.length === 0 ? vars.stat_data : pathGetSegments(vars.stat_data, segs);
    if (isWrappedArrayLeaf(existing)) {
      const next = [...existing[0], cmd.newValue];
      pathSetSegments(vars.stat_data, segs, statPair(next, cmd.reason || existing[1]));
      pathSetSegments(vars.display_data, segs, displayChange(JSON.stringify(existing[0]), JSON.stringify(next), cmd.reason));
      opts?.onVariableUpdated?.(vars.stat_data, labelPath, existing[0], next);
      return true;
    }
    if (isRawArrayContainer(existing)) {
      const before = JSON.stringify(existing);
      const beforeCopy = [...existing];
      existing.push(cmd.newValue);
      pathSetSegments(vars.display_data, segs, displayChange(before, JSON.stringify(existing), cmd.reason));
      opts?.onVariableUpdated?.(vars.stat_data, labelPath, beforeCopy, [...existing]);
      return true;
    }
    if (isPlainObject(existing)) {
      if (isPlainObject(cmd.newValue)) {
        deepMergeWrapped(existing, cmd.newValue as Record<string, unknown>, cmd.reason);
        const cloned = JSON.parse(JSON.stringify(cmd.newValue)) as Record<string, unknown>;
        if (segs.length === 0) {
          deepMerge(vars.display_data, cloned);
        } else {
          const dispCur = pathGetSegments(vars.display_data, segs);
          if (isPlainObject(dispCur)) deepMerge(dispCur, cloned);
          else pathSetSegments(vars.display_data, segs, cloned);
        }
        opts?.onVariableUpdated?.(vars.stat_data, labelPath, existing, cmd.newValue);
        return true;
      }
      return false;
    }
    if (existing === undefined || existing === null) {
      if (isPlainObject(cmd.newValue)) {
        const wrapped: Record<string, unknown> = {};
        deepMergeWrapped(wrapped, cmd.newValue as Record<string, unknown>, cmd.reason);
        pathSetSegments(vars.stat_data, segs, wrapped);
        pathSetSegments(vars.display_data, segs, JSON.parse(JSON.stringify(cmd.newValue)));
        opts?.onVariableUpdated?.(vars.stat_data, labelPath, undefined, cmd.newValue);
      } else {
        const next: JsonValue[] = [cmd.newValue];
        pathSetSegments(vars.stat_data, segs, statPair(next, cmd.reason));
        pathSetSegments(vars.display_data, segs, displayChange('[]', JSON.stringify(next), cmd.reason));
        opts?.onVariableUpdated?.(vars.stat_data, labelPath, [], next);
      }
      return true;
    }
    return false;
  }

  if (cmd.op === 'removeItem') {
    if (segs.length === 0) return false;
    const target = pathGetSegments(vars.stat_data, segs);
    const item = cmd.newValue;
    if (isWrappedArrayLeaf(target)) {
      const next = [...target[0]];
      const idx =
        typeof item === 'number' && Number.isInteger(item) && item >= 0 && item < next.length
          ? item
          : next.findIndex((el) => jsonEqual(el, item));
      if (idx >= 0) {
        next.splice(idx, 1);
        pathSetSegments(vars.stat_data, segs, statPair(next, cmd.reason || target[1]));
        pathSetSegments(vars.display_data, segs, displayChange(JSON.stringify(target[0]), JSON.stringify(next), cmd.reason));
        opts?.onVariableUpdated?.(vars.stat_data, labelPath, target[0], next);
        return true;
      }
      return false;
    }
    if (isRawArrayContainer(target)) {
      const idx =
        typeof item === 'number' && Number.isInteger(item) && item >= 0 && item < target.length
          ? item
          : target.findIndex((el) => jsonEqual(el, item));
      if (idx >= 0) {
        const before = JSON.stringify(target);
        const beforeCopy = [...target];
        target.splice(idx, 1);
        pathSetSegments(vars.display_data, segs, displayChange(before, JSON.stringify(target), cmd.reason));
        opts?.onVariableUpdated?.(vars.stat_data, labelPath, beforeCopy, [...target]);
        return true;
      }
      return false;
    }
    if (isPlainObject(target)) {
      const keyStr = String(item);
      if (FORBIDDEN_SEGMENTS.has(keyStr)) return false;
      let keyToDelete: string | null = null;
      if (Object.prototype.hasOwnProperty.call(target, keyStr)) {
        keyToDelete = keyStr;
      } else if (typeof item === 'number' && Number.isInteger(item)) {
        const keys = Object.keys(target);
        if (item >= 0 && item < keys.length && !FORBIDDEN_SEGMENTS.has(keys[item])) {
          keyToDelete = keys[item];
        }
      }
      if (keyToDelete !== null) {
        const prevVal = statValue(target[keyToDelete]);
        delete target[keyToDelete];
        pathSetSegments(vars.display_data, [...segs, keyToDelete], displayChange('', null, cmd.reason));
        opts?.onVariableUpdated?.(vars.stat_data, `${labelPath}.${keyToDelete}`, prevVal, undefined);
        return true;
      }
    }
    return false;
  }

  if (cmd.op === 'remove') {
    const oldVal = statValue(pathGetSegments(vars.stat_data, segs));
    pathDeleteSegments(vars.stat_data, segs);
    pathSetSegments(vars.display_data, segs, displayChange('', null, cmd.reason));
    opts?.onVariableUpdated?.(vars.stat_data, labelPath, oldVal, undefined);
    return true;
  }

  if (cmd.op === 'move' && fromSegs.length > 0) {
    const rawFrom = pathGetSegments(vars.stat_data, fromSegs);
    const fromVal = statValue(rawFrom);
    if (fromVal !== undefined) {
      pathSetSegments(vars.stat_data, segs, statPair(fromVal, cmd.reason));
      pathSetSegments(vars.display_data, segs, displayChange(fromVal, fromVal, cmd.reason));
      pathDeleteSegments(vars.stat_data, fromSegs);
      opts?.onVariableUpdated?.(vars.stat_data, labelPath, undefined, fromVal);
      return true;
    }
    return false;
  }

  applySetValueSegments(vars, segs, labelPath, cmd.oldValue, cmd.newValue, cmd.reason, opts);
  return true;
}

/** 批量应用命令；含 RFC 6902 `test` 断言失败时原子回滚整批并返回 false */
export function applyCommands(
  vars: MvuVariables,
  cmds: UpdateCommand[],
  opts?: ApplyCommandOptions,
): boolean {
  const hasTest = cmds.some((c) => c.op === 'test');
  const beforeStat = hasTest ? (JSON.parse(JSON.stringify(vars.stat_data)) as Record<string, unknown>) : null;
  const beforeDisp = hasTest ? (JSON.parse(JSON.stringify(vars.display_data)) as Record<string, unknown>) : null;
  for (const c of cmds) {
    const ok = applyUpdate(vars, c, opts);
    if (c.op === 'test' && !ok) {
      if (beforeStat) vars.stat_data = beforeStat;
      if (beforeDisp) vars.display_data = beforeDisp;
      return false;
    }
  }
  return true;
}

/** 计算 before.stat_data 与 after.stat_data 之间的真实叶子变更 diff（供 MvuData.delta_data） */
export function computeDeltaData(
  beforeStat: Record<string, unknown> | undefined,
  afterStat: Record<string, unknown> | undefined,
  afterDisplay?: Record<string, unknown>,
): Record<string, unknown> {
  const delta: Record<string, unknown> = {};
  const before = isPlainObject(beforeStat) ? beforeStat : {};
  const after = isPlainObject(afterStat) ? afterStat : {};
  const disp = isPlainObject(afterDisplay) ? afterDisplay : {};

  for (const k of Object.keys(after)) {
    if (FORBIDDEN_SEGMENTS.has(k)) continue;
    const av = after[k];
    const bv = before[k];
    const dv = disp[k];
    if (isPlainObject(av)) {
      const sub = computeDeltaData(
        isPlainObject(bv) ? bv : {},
        av,
        isPlainObject(dv) ? dv : undefined,
      );
      if (Object.keys(sub).length > 0) delta[k] = sub;
      continue;
    }
    const aVal = unwrapStatLeaf(av);
    const bVal = bv === undefined ? undefined : unwrapStatLeaf(bv);
    if (bv === undefined || !jsonEqual(aVal, bVal)) {
      if (typeof dv === 'string') {
        delta[k] = dv;
      } else {
        const reason = isStatLeafArray(av) ? av[1] : '更新';
        delta[k] = displayChange(bVal ?? '', aVal, reason);
      }
    }
  }

  for (const k of Object.keys(before)) {
    if (FORBIDDEN_SEGMENTS.has(k) || k in after) continue;
    const bv = before[k];
    const dv = disp[k];
    if (typeof dv === 'string') {
      delta[k] = dv;
    } else if (isPlainObject(bv)) {
      const sub = computeDeltaData(bv, {}, isPlainObject(dv) ? dv : undefined);
      delta[k] = Object.keys(sub).length > 0 ? sub : displayChange('', null, '删除');
    } else {
      delta[k] = displayChange(unwrapStatLeaf(bv) ?? '', null, '删除');
    }
  }

  return delta;
}

/** 深度合并(对象递归,标量覆盖),用于快照回放与初始化叠加 */
export function deepMerge(target: Record<string, unknown>, patch: unknown): void {
  if (typeof patch !== 'object' || patch === null || Array.isArray(patch)) {
    return;
  }
  for (const [k, v] of Object.entries(patch as Record<string, unknown>)) {
    if (FORBIDDEN_SEGMENTS.has(k)) continue;
    const tv = target[k];
    if (
      typeof v === 'object' &&
      v !== null &&
      !Array.isArray(v) &&
      typeof tv === 'object' &&
      tv !== null &&
      !Array.isArray(tv)
    ) {
      deepMerge(tv as Record<string, unknown>, v);
    } else {
      target[k] = v;
    }
  }
}

/** 剥离可选 `<initvar>...</initvar>` 外壳与 Markdown 代码围栏 */
function unwrapInitVarEnvelope(raw: string): string {
  let s = raw.trim();
  const xmlMatch = /<\s*initvar\b[^>]*>([\s\S]*?)<\/\s*initvar\s*>/i.exec(s);
  if (xmlMatch) s = xmlMatch[1].trim();
  const fenceMatch = /^```(?:ya?ml|json5?)?[ \t]*\r?\n([\s\S]*?)\r?\n?```$/i.exec(s);
  if (fenceMatch) s = fenceMatch[1].trim();
  return s;
}

/** 把 js-yaml 解析产物归一化为纯 JSON 安全对象（Date → ISO 字符串，过滤原型污染键） */
function sanitizeYamlValue(v: unknown): unknown {
  if (v === null || v === undefined) return null;
  if (v instanceof Date) return v.toISOString();
  if (typeof v === 'string' || typeof v === 'boolean') return v;
  if (typeof v === 'number') return Number.isFinite(v) ? v : 0;
  if (Array.isArray(v)) return v.map((item) => sanitizeYamlValue(item));
  if (typeof v === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, val] of Object.entries(v as Record<string, unknown>)) {
      if (FORBIDDEN_SEGMENTS.has(k)) continue;
      out[k] = sanitizeYamlValue(val);
    }
    return out;
  }
  return String(v);
}

/** 使用真实 js-yaml + JSON/JSON5 容错回退解析 [InitVar] 文本为原始对象 */
function parseRawInitVarObject(body: string): Record<string, unknown> | null {
  if (!body) return null;
  const tryJson5 = (src: string): Record<string, unknown> | null => {
    try {
      const parsed = JSON.parse(src) as unknown;
      if (isPlainObject(parsed)) return sanitizeYamlValue(parsed) as Record<string, unknown>;
    } catch {
      try {
        const repaired = JSON.parse(repairJson5(src)) as unknown;
        if (isPlainObject(repaired)) return sanitizeYamlValue(repaired) as Record<string, unknown>;
      } catch {
        /* 非 JSON/JSON5 */
      }
    }
    return null;
  };
  // 1. 若以 `{...}` 包裹，优先按 JSON/JSON5 解析（避免 `//` 注释被 YAML 流映射误拼进键名）
  if (body.startsWith('{') && body.endsWith('}')) {
    const jsonHit = tryJson5(body);
    if (jsonHit) return jsonHit;
  }
  // 2. 用真实 js-yaml 解析 YAML 1.2（原生覆盖序列、内联数组、块标量 |/>、注释、JSON 子集）
  const tryYaml = (src: string): Record<string, unknown> | null => {
    try {
      const loaded = yamlLoad(src);
      if (isPlainObject(loaded)) return sanitizeYamlValue(loaded) as Record<string, unknown>;
    } catch {
      /* 尝试缩进规范化或 JSON5 回退 */
    }
    return null;
  };
  const direct = tryYaml(body);
  if (direct) return direct;

  if (/^\t/m.test(body)) {
    const tabFixed = tryYaml(body.replace(/^\t+/gm, (m) => '  '.repeat(m.length)));
    if (tabFixed) return tabFixed;
  }

  // 3. 兜底 JSON / JSON5 容错回退
  return tryJson5(body);
}

/** 是否为作者在 YAML 中显式书写的标量 VWD 二元组（如 `好感度: [0, "初始"]` / `存活: [true, "初始"]`） */
function isExplicitPrimitiveVwdTuple(v: unknown): v is [number | boolean | null, string] {
  return (
    Array.isArray(v) &&
    v.length === 2 &&
    typeof v[1] === 'string' &&
    (typeof v[0] === 'number' || typeof v[0] === 'boolean' || v[0] === null)
  );
}

/**
 * 完整解析 [InitVar] 内容：同时产出包装后的 stat_data 与提取出的 MvuObjectSchemaNode，
 * 并递归清理 `$meta` / `$arrayMeta` / `$__META_EXTENSIBLE__$`。
 */
export function parseInitVarContent(content: string): InitVarParseResult {
  const out: Record<string, unknown> = {};
  const body = unwrapInitVarEnvelope(content);
  if (!body) return { statData: out };

  // 1. 优先识别 `_.set(...)` 初始化语句
  const setRe = /[_.]\s*set\s*\(/g;
  const bodies: string[] = [];
  while (setRe.exec(body) !== null) {
    const openIdx = setRe.lastIndex - 1;
    const depth = scanParen(body, openIdx);
    if (depth > openIdx) {
      bodies.push(body.slice(openIdx + 1, depth));
    }
  }
  if (bodies.length > 0) {
    for (const stmt of bodies) {
      const cmd = parseSetStatement(stmt);
      if (cmd) {
        pathSet(out, cmd.path, statPair(cmd.newValue, cmd.reason || '初始'));
      }
    }
    return { statData: out };
  }

  // 2. js-yaml + JSON5 容错解析对象，提取 $meta/$arrayMeta/$__META_EXTENSIBLE__$ schema 后清理元数据
  const rawObj = parseRawInitVarObject(body);
  if (!rawObj) return { statData: out };

  const schemaNode = generateMvuSchema(rawObj);
  cleanUpMetadata(rawObj);
  wrapLeaves(out, rawObj);
  return {
    statData: out,
    schema: schemaNode.type === 'object' ? schemaNode : undefined,
  };
}

/** 从 [InitVar] 世界书条目文本提取初始变量（叶子包装为 [value, '初始']，清理 $meta 标记） */
export function collectFromInitVarContent(content: string): Record<string, unknown> {
  return parseInitVarContent(content).statData;
}

function wrapLeaves(target: Record<string, unknown>, src: Record<string, unknown>): void {
  for (const [k, v] of Object.entries(src)) {
    if (FORBIDDEN_SEGMENTS.has(k)) continue;
    if (isPlainObject(v)) {
      const next: Record<string, unknown> = {};
      target[k] = next;
      wrapLeaves(next, v);
    } else if (isExplicitPrimitiveVwdTuple(v)) {
      // 作者在 YAML 中直接写了 `好感度: [0, "初始"]`：保留其值与描述，不二次嵌套包装
      target[k] = [v[0], v[1]];
    } else {
      target[k] = statPair(v as JsonValue, '初始');
    }
  }
}

function scanParen(s: string, start: number): number {
  let depth = 0;
  let quote: string | null = null;
  for (let i = start; i < s.length; i++) {
    const ch = s[i];
    if (quote) {
      if (ch === quote) quote = null;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === '(') {
      depth++;
    } else if (ch === ')') {
      depth--;
      if (depth === 0) return i;
    }
  }
  return start;
}
