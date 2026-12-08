// mvu 变量树:stat_data(逻辑值,叶子为 [新值, 更新条件])与 display_data(展示值,叶子为 "老->新(原因)")
// 与 MagVarUpdate 的存储约定一致(原作者:MagicalAstrogy,github.com/MagicalAstrogy/MagVarUpdate,
// MIT),支持嵌套点路径与 _.set 更新。Kedai 为独立兼容实现。
import type { JsonValue, UpdateCommand } from './parser';
import { parseSetStatement } from './parser';
import { displayChange, unwrapStatLeaf, wrapStatTree } from './unwrap';

export interface MvuVariables {
  stat_data: Record<string, unknown>;
  display_data: Record<string, unknown>;
}

export function emptyVariables(): MvuVariables {
  return { stat_data: {}, display_data: {} };
}

/** 危险段:LLM 输出不可信,禁止经点路径访问/写入这些键,防原型污染 */
const FORBIDDEN_SEGMENTS = new Set(['__proto__', 'constructor', 'prototype']);

/** 路径是否含危险段(任意一段命中即拒绝) */
function hasForbiddenSegment(segs: string[]): boolean {
  return segs.some((s) => FORBIDDEN_SEGMENTS.has(s));
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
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

/** JSON 值深度相等判定(用于 _.remove(arr, value) 匹配对象/数组元素) */
function jsonEqual(a: unknown, b: unknown): boolean {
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

/** lodash 子集:按点路径取值(危险段返回 undefined) */
export function pathGet(obj: unknown, path: string): unknown {
  if (path === '') return obj;
  const segs = path.split('.');
  if (hasForbiddenSegment(segs)) return undefined;
  let cur: unknown = obj;
  for (const seg of segs) {
    if (cur === null || cur === undefined) return undefined;
    if (typeof cur !== 'object') return undefined;
    cur = (cur as Record<string, unknown>)[seg];
  }
  return cur;
}

/** lodash 子集:按点路径设值(自动创建中间对象;数组下标支持 `a.0.b`;危险段静默跳过) */
export function pathSet(obj: Record<string, unknown>, path: string, value: unknown): void {
  if (path === '') {
    if (typeof value === 'object' && value !== null) {
      Object.assign(obj, value);
    }
    return;
  }
  const segs = path.split('.');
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

/** stat_data 叶子是 [新值, 原因] 数组 → 取其 [0] 作为实际值(实现见 unwrap.ts) */
export function statValue(stat: unknown): JsonValue | undefined {
  return unwrapStatLeaf(stat) as JsonValue | undefined;
}

/** 把普通值包装为 [value, reason] 存储对 */
export function statPair(value: JsonValue, reason: string): [JsonValue, string] {
  return [value, reason];
}

/** 按点路径删除键或数组元素(与后端 remove_path 语义一致:数组用 splice 避免稀疏空洞;危险段静默跳过) */
export function pathDelete(obj: Record<string, unknown>, path: string): void {
  if (path === '') return;
  const segs = path.split('.');
  if (hasForbiddenSegment(segs)) return;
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

/** 写入 stat_data 与 display_data 的常规赋值逻辑(对象递归包装,标量/数组按叶子对写入) */
function applySetValue(vars: MvuVariables, path: string, oldFallback: JsonValue, newValue: JsonValue, reason: string): void {
  const oldActual = pathGet(vars.stat_data, path);
  const oldVal = statValue(oldActual) ?? oldFallback;
  if (newValue !== null && typeof newValue === 'object' && !Array.isArray(newValue)) {
    // 对象补丁(如 JSONPatch replace /NPC状态 {...})按子树递归包装叶子对,
    // 既让 unwrapStatTree 还原完整对象,又保证后续深层路径(/NPC状态/某人/信仰值)可继续寻址。
    pathSet(vars.stat_data, path, wrapStatTree(newValue, oldActual));
    pathSet(vars.display_data, path, JSON.parse(JSON.stringify(newValue)));
    return;
  }
  pathSet(vars.stat_data, path, statPair(newValue, reason));
  pathSet(vars.display_data, path, displayChange(oldVal ?? '', newValue, reason));
}

/** 应用一条更新命令到变量树(容错:old 不匹配仍按 new 生效) */
export function applyUpdate(vars: MvuVariables, cmd: UpdateCommand): void {
  if (cmd.path && hasForbiddenSegment(cmd.path.split('.'))) return;
  if (cmd.from && hasForbiddenSegment(cmd.from.split('.'))) return;

  if (cmd.op === 'delta') {
    const isNumericDelta =
      typeof cmd.newValue === 'number' ||
      (typeof cmd.newValue === 'string' && cmd.newValue.trim() !== '' && Number.isFinite(Number(cmd.newValue)));
    if (!isNumericDelta) return;
    const oldActual = pathGet(vars.stat_data, cmd.path);
    const oldVal = statValue(oldActual);
    const base = typeof oldVal === 'number' ? oldVal : Number(oldVal ?? 0);
    const delta = typeof cmd.newValue === 'number' ? cmd.newValue : Number(cmd.newValue);
    if (Number.isFinite(base) && Number.isFinite(delta)) {
      const newVal = parseFloat((base + delta).toPrecision(12));
      pathSet(vars.stat_data, cmd.path, statPair(newVal, cmd.reason));
      pathSet(vars.display_data, cmd.path, displayChange(base, newVal, cmd.reason));
    }
    return;
  }

  if (cmd.op === 'insert') {
    if (!cmd.path) return;
    const segs = cmd.path.split('.');
    const last = segs[segs.length - 1];
    const parentPath = segs.slice(0, -1).join('.');
    const parent = parentPath === '' ? vars.stat_data : pathGet(vars.stat_data, parentPath);
    if (isWrappedArrayLeaf(parent)) {
      const next = [...parent[0]];
      if (last === '-') {
        next.push(cmd.newValue);
      } else if (/^\d+$/.test(last)) {
        next.splice(Math.min(Number(last), next.length), 0, cmd.newValue);
      } else {
        return;
      }
      pathSet(vars.stat_data, parentPath, statPair(next, cmd.reason || parent[1]));
      pathSet(vars.display_data, parentPath, displayChange(JSON.stringify(parent[0]), JSON.stringify(next), cmd.reason));
      return;
    }
    if (isRawArrayContainer(parent)) {
      const before = JSON.stringify(parent);
      if (last === '-') {
        parent.push(cmd.newValue);
      } else if (/^\d+$/.test(last)) {
        parent.splice(Math.min(Number(last), parent.length), 0, cmd.newValue);
      } else {
        return;
      }
      pathSet(vars.display_data, parentPath, displayChange(before, JSON.stringify(parent), cmd.reason));
      return;
    }
    if (last === '-' && (parent === undefined || parent === null)) {
      const next: JsonValue[] = [cmd.newValue];
      pathSet(vars.stat_data, parentPath, statPair(next, cmd.reason));
      pathSet(vars.display_data, parentPath, displayChange('[]', JSON.stringify(next), cmd.reason));
      return;
    }
    applySetValue(vars, cmd.path, cmd.oldValue, cmd.newValue, cmd.reason);
    return;
  }

  if (cmd.op === 'assign') {
    const existing = cmd.path === '' ? vars.stat_data : pathGet(vars.stat_data, cmd.path);
    if (isWrappedArrayLeaf(existing)) {
      const next = [...existing[0], cmd.newValue];
      pathSet(vars.stat_data, cmd.path, statPair(next, cmd.reason || existing[1]));
      pathSet(vars.display_data, cmd.path, displayChange(JSON.stringify(existing[0]), JSON.stringify(next), cmd.reason));
      return;
    }
    if (isRawArrayContainer(existing)) {
      const before = JSON.stringify(existing);
      existing.push(cmd.newValue);
      pathSet(vars.display_data, cmd.path, displayChange(before, JSON.stringify(existing), cmd.reason));
      return;
    }
    if (isPlainObject(existing)) {
      if (isPlainObject(cmd.newValue)) {
        deepMergeWrapped(existing, cmd.newValue as Record<string, unknown>, cmd.reason);
        const cloned = JSON.parse(JSON.stringify(cmd.newValue)) as Record<string, unknown>;
        if (cmd.path === '') {
          deepMerge(vars.display_data, cloned);
        } else {
          const dispCur = pathGet(vars.display_data, cmd.path);
          if (isPlainObject(dispCur)) deepMerge(dispCur, cloned);
          else pathSet(vars.display_data, cmd.path, cloned);
        }
      }
      return;
    }
    if (existing === undefined || existing === null) {
      if (isPlainObject(cmd.newValue)) {
        const wrapped: Record<string, unknown> = {};
        deepMergeWrapped(wrapped, cmd.newValue as Record<string, unknown>, cmd.reason);
        pathSet(vars.stat_data, cmd.path, wrapped);
        pathSet(vars.display_data, cmd.path, JSON.parse(JSON.stringify(cmd.newValue)));
      } else {
        const next: JsonValue[] = [cmd.newValue];
        pathSet(vars.stat_data, cmd.path, statPair(next, cmd.reason));
        pathSet(vars.display_data, cmd.path, displayChange('[]', JSON.stringify(next), cmd.reason));
      }
    }
    return;
  }

  if (cmd.op === 'removeItem') {
    if (!cmd.path) return;
    const target = pathGet(vars.stat_data, cmd.path);
    const item = cmd.newValue;
    if (isWrappedArrayLeaf(target)) {
      const next = [...target[0]];
      const idx =
        typeof item === 'number' && Number.isInteger(item) && item >= 0 && item < next.length
          ? item
          : next.findIndex((el) => jsonEqual(el, item));
      if (idx >= 0) {
        next.splice(idx, 1);
        pathSet(vars.stat_data, cmd.path, statPair(next, cmd.reason || target[1]));
        pathSet(vars.display_data, cmd.path, displayChange(JSON.stringify(target[0]), JSON.stringify(next), cmd.reason));
      }
      return;
    }
    if (isRawArrayContainer(target)) {
      const idx =
        typeof item === 'number' && Number.isInteger(item) && item >= 0 && item < target.length
          ? item
          : target.findIndex((el) => jsonEqual(el, item));
      if (idx >= 0) {
        const before = JSON.stringify(target);
        target.splice(idx, 1);
        pathSet(vars.display_data, cmd.path, displayChange(before, JSON.stringify(target), cmd.reason));
      }
      return;
    }
    if (isPlainObject(target)) {
      const keyStr = String(item);
      if (FORBIDDEN_SEGMENTS.has(keyStr)) return;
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
        delete target[keyToDelete];
        pathSet(vars.display_data, `${cmd.path}.${keyToDelete}`, displayChange('', null, cmd.reason));
      }
    }
    return;
  }

  if (cmd.op === 'remove') {
    // 与后端 remove_path 一致:stat_data 删键/数组 splice(逻辑值消失);
    // display_data 保留展示记录(回放时展示"曾删除"),缺失时回放镜像 stat_data
    pathDelete(vars.stat_data, cmd.path);
    pathSet(vars.display_data, cmd.path, displayChange('', null, cmd.reason));
    return;
  }

  if (cmd.op === 'move' && cmd.from) {
    // 与后端 apply_patches 一致:源缺失则整条跳过(不置 null、不设目标)
    const fromVal = statValue(pathGet(vars.stat_data, cmd.from));
    if (fromVal !== undefined) {
      pathSet(vars.stat_data, cmd.path, statPair(fromVal, cmd.reason));
      pathSet(vars.display_data, cmd.path, displayChange(fromVal, fromVal, cmd.reason));
      pathDelete(vars.stat_data, cmd.from);
    }
    return;
  }

  applySetValue(vars, cmd.path, cmd.oldValue, cmd.newValue, cmd.reason);
}

/** 批量应用命令 */
export function applyCommands(vars: MvuVariables, cmds: UpdateCommand[]): void {
  for (const c of cmds) applyUpdate(vars, c);
}

/** 深度合并(对象递归,标量覆盖),用于快照回放与初始化叠加 */
export function deepMerge(target: Record<string, unknown>, patch: unknown): void {
  if (typeof patch !== 'object' || patch === null || Array.isArray(patch)) {
    return;
  }
  for (const [k, v] of Object.entries(patch as Record<string, unknown>)) {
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

/** 从 [InitVar] 世界书条目文本提取初始变量:
 *  优先解析 `_.set(...)` 语句(可带 "初始"/"初始化" 原因);
 *  否则尝试整体 JSON 对象,叶子包装为 [value, '初始']。 */
export function collectFromInitVarContent(content: string): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  const setRe = /[_.]\s*set\s*\(/g;
  const bodies: string[] = [];
  while (setRe.exec(content) !== null) {
    // 注意:lastIndex 在正则对象上,不在 exec 返回的数组上
    const openIdx = setRe.lastIndex - 1;
    const depth = scanParen(content, openIdx);
    if (depth > openIdx) {
      bodies.push(content.slice(openIdx + 1, depth));
    }
  }
  if (bodies.length > 0) {
    // 逐条应用
    for (const body of bodies) {
      const cmd = parseSetStatement(body);
      if (cmd) {
        pathSet(out, cmd.path, statPair(cmd.newValue, cmd.reason || '初始'));
      }
    }
    return out;
  }
  // JSON 对象整体
  try {
    const obj = JSON.parse(content) as unknown;
    if (typeof obj === 'object' && obj !== null && !Array.isArray(obj)) {
      wrapLeaves(out, obj as Record<string, unknown>);
      return out;
    }
  } catch {
    /* 非 JSON 跳过 */
  }
  // YAML 风格缩进键值对(社区 [InitVar] 常见格式):
  //   世界:
  //     年分: 2024
  //     时间: "14:30"
  const indented = parseIndentedYaml(content);
  if (Object.keys(indented).length > 0) {
    wrapLeaves(out, indented);
  }
  return out;
}

/** YAML 块标量标记(`>-` / `>` / `|` / `|-` / `>+` / 带缩进指示数字):返回折叠型 or 字面型 */
function blockScalarKind(raw: string): 'folded' | 'literal' | null {
  const m = /^([|>])([+-]?\d*)$/.exec(raw.trim());
  if (!m) return null;
  return m[1] === '>' ? 'folded' : 'literal';
}

/** 组装 YAML 块标量表:`>` 折叠(相邻非空行以空格连接、空行变换行),`|` 字面保留换行;chomping 去尾部空白 */
function foldBlockScalar(body: string[], kind: 'folded' | 'literal'): string {
  const joined =
    kind === 'literal'
      ? body.join('\n')
      : body.reduce((acc, piece) => {
          if (piece === '') return `${acc}\n`;
          if (acc === '' || acc.endsWith('\n')) return acc + piece;
          return `${acc} ${piece}`;
        }, '');
  return joined.replace(/\s+$/, '');
}

/** 解析 YAML 风格缩进键值对(只支持字符串/数字/布尔/null/块标量,忽略注释与列表) */
function parseIndentedYaml(content: string): Record<string, unknown> {
  const lines = content
    .split(/\r?\n/)
    .map((l) => l.replace(/\t/g, '  '))
    .map((l) => ({ indent: (l.match(/^ */)?.[0].length ?? 0), raw: l.trim() }))
    .filter((l) => l.raw && !l.raw.startsWith('#'));
  if (lines.length === 0) return {};
  const root: Record<string, unknown> = {};
  const stack: Array<{ indent: number; obj: Record<string, unknown> }> = [{ indent: -1, obj: root }];
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    const colon = line.raw.indexOf(':');
    if (colon <= 0) continue;
    const key = line.raw.slice(0, colon).trim().replace(/^['"]|['"]$/g, '');
    const valueRaw = line.raw.slice(colon + 1).trim();
    // 弹出缩进更深的祖先
    while (stack.length > 1 && line.indent <= stack[stack.length - 1].indent) {
      stack.pop();
    }
    const parent = stack[stack.length - 1].obj;
    // YAML 块标量(`key: >-` 后面缩进更深的行属于该值)。
    // 社区整页卡(露出日记-0615 等)的**每一件衣物描述**都是 `>-` 折叠标量:
    // 不认它会把描述行当成新的键值对(键名变成 `>-`、描述被拆成半截键),
    // 整页卡「着装」展开后拿到的全是垃圾键 → 界面上一条都显示不出来。
    const blockKind = blockScalarKind(valueRaw);
    if (blockKind) {
      const body: string[] = [];
      while (i + 1 < lines.length && lines[i + 1].indent > line.indent) {
        i += 1;
        body.push(lines[i].raw);
      }
      parent[key] = foldBlockScalar(body, blockKind);
      continue;
    }
    if (valueRaw === '') {
      // 子节点
      const child: Record<string, unknown> = {};
      parent[key] = child;
      stack.push({ indent: line.indent, obj: child });
    } else {
      parent[key] = parseYamlScalar(valueRaw);
    }
  }
  return root;
}

/** 解析 YAML 标量:去引号、数字、布尔、null、空对象/空数组 */
function parseYamlScalar(raw: string): JsonValue {
  const t = raw.trim();
  if ((t.startsWith('"') && t.endsWith('"')) || (t.startsWith("'") && t.endsWith("'"))) {
    return t.slice(1, -1);
  }
  if (t === 'true') return true;
  if (t === 'false') return false;
  if (t === 'null' || t === '~') return null;
  if (t === '{}') return {};
  if (t === '[]') return [];
  if (/^-?\d+$/.test(t)) return parseInt(t, 10);
  if (/^-?\d*\.\d+$/.test(t)) return parseFloat(t);
  return t;
}

function wrapLeaves(target: Record<string, unknown>, src: Record<string, unknown>): void {
  for (const [k, v] of Object.entries(src)) {
    if (typeof v === 'object' && v !== null && !Array.isArray(v)) {
      const next: Record<string, unknown> = {};
      target[k] = next;
      wrapLeaves(next, v as Record<string, unknown>);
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
