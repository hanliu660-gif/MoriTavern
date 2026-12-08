// mvu(MagVarUpdate 兼容)解析器
// 协议与存储约定源自 MagVarUpdate(原作者:MagicalAstrogy,
// github.com/MagicalAstrogy/MagVarUpdate,MIT)。Kedai 为独立兼容实现。
// AI 输出 `<UpdateVariable>` XML 块,内嵌 `_.set('path', old, new);//原因` 语句。
// 本模块负责:① 从消息文本中剥离该块(显示与 prompt 均不可见);
//           ② 解析块内语句为结构化命令。

export type JsonValue = string | number | boolean | null | JsonValue[] | { [k: string]: JsonValue };

/** 一条变量更新命令:设置 path 处的值为 newValue,原值为 oldValue */
export interface UpdateCommand {
  /**
   * set=赋值(默认) / delta=数值加 / insert=插入(数组 -/下标 或对象设键) /
   * assign=集合追加或对象深合并 / remove=删除路径 / removeItem=移除集合元素或对象键 /
   * move=移动 / copy=复制 / test=RFC 6902 断言
   */
  op?: 'set' | 'delta' | 'insert' | 'assign' | 'remove' | 'removeItem' | 'move' | 'copy' | 'test';
  path: string;
  /** RFC 6901 JSON Pointer 解码后的精确路径段（含字面量点号如 `Dr. Smith` 不会被拆开） */
  segments?: string[];
  /** move / copy 命令的源路径 */
  from?: string;
  /** move / copy 命令的精确源路径段 */
  fromSegments?: string[];
  oldValue: JsonValue;
  /** 新值;removeItem 时为待移除的元素值/下标/键名;test 时为断言期望值 */
  newValue: JsonValue;
  reason: string;
}

/** 支持的全部 MagVarUpdate 文本命令名 */
export type MvuCallName = 'set' | 'assign' | 'insert' | 'add' | 'remove' | 'unset' | 'delete';

/** 解析结果:cleaned 为剥离块后的原文,commands 为该消息的全部更新命令 */
export interface UpdateVariableParse {
  cleaned: string;
  commands: UpdateCommand[];
  /**
   * 块内 `<initvar>` 初始化段原文(YAML 缩进键值/JSON/_.set 混合,由调用方解析)。
   * 开场白常用它播种初始变量(如 wuwa 14 个备用开场);无该段为 undefined。
   */
  initvar?: string;
}

/** 提取全部 `<UpdateVariable>` / `<VariableUpdate>` / `<Update>` 块(不区分大小写,同名配对,容忍属性/空白) */
const BLOCK_RE = /<\s*(UpdateVariable|VariableUpdate|Update)\b[^>]*>([\s\S]*?)<\/\s*\1\s*>/gi;

/** 屏蔽思考标签(`<think>`/`<thinking>`/`<reasoning>`)内容,避免思考区示例污染变量 */
function maskOuterThinking(text: string): string {
  return text.replace(
    /<\s*(think|thinking|reasoning)\b[^>]*>[\s\S]*?<\/\s*(?:think|thinking|reasoning)\s*>/gi,
    (m) => ' '.repeat(m.length),
  );
}

/** 屏蔽块内思考/分析标签(`<think>`/`<thinking>`/`<reasoning>`/`<analysis>`/`<analyze>`),避免示范语句被误解析 */
function maskInnerThinking(block: string): string {
  return block.replace(
    /<\s*(think|thinking|reasoning|analysis|analyze)\b[^>]*>[\s\S]*?<\/\s*(?:think|thinking|reasoning|analysis|analyze)\s*>/gi,
    (m) => ' '.repeat(m.length),
  );
}

/** 剥离可选 Markdown 代码围栏 */
function stripCodeFence(raw: string): string {
  const t = raw.trim();
  if (t.startsWith('```')) {
    const nl = t.indexOf('\n');
    const body = nl >= 0 ? t.slice(nl + 1) : t.slice(3);
    const end = body.lastIndexOf('```');
    return (end >= 0 ? body.slice(0, end) : body).trim();
  }
  return t;
}

/** 轻量 JSON5 容错修复(去注释/尾随逗号/单引号/弯引号/无引号键名) */
export function repairJson5(input: string): string {
  // 1. 剥字符串外 // 与 /* */ 注释,弯引号归一,单引号转双引号
  let out = '';
  let i = 0;
  while (i < input.length) {
    const ch = input[i];
    if (ch === '"') {
      out += ch;
      i++;
      let esc = false;
      while (i < input.length) {
        const c = input[i++];
        out += c;
        if (esc) esc = false;
        else if (c === '\\') esc = true;
        else if (c === '"') break;
      }
      continue;
    }
    if (ch === "'" || ch === '\u2018' || ch === '\u2019') {
      out += '"';
      i++;
      let esc = false;
      while (i < input.length) {
        const c = input[i++];
        if (esc) {
          out += c === "'" ? "'" : c === '"' ? '\\"' : `\\${c}`;
          esc = false;
        } else if (c === '\\') {
          esc = true;
        } else if (c === "'" || c === '\u2018' || c === '\u2019') {
          break;
        } else if (c === '"') {
          out += '\\"';
        } else {
          out += c;
        }
      }
      out += '"';
      continue;
    }
    if (ch === '\u201C' || ch === '\u201D') {
      out += '"';
      i++;
      continue;
    }
    if (ch === '/' && input[i + 1] === '/') {
      i += 2;
      while (i < input.length && input[i] !== '\n') i++;
      continue;
    }
    if (ch === '/' && input[i + 1] === '*') {
      i += 2;
      while (i + 1 < input.length && !(input[i] === '*' && input[i + 1] === '/')) i++;
      i = Math.min(i + 2, input.length);
      continue;
    }
    out += ch;
    i++;
  }
  // 2. 对象内无引号键名补双引号(仅在 { 或 , 之后)
  const quoted = out.replace(/([{,]\s*)([A-Za-z_$\u4e00-\u9fff][\w$-\u4e00-\u9fff]*)(\s*:)/g, '$1"$2"$3');
  // 3. 剥离 } / ] 之前的尾随逗号
  return quoted.replace(/,(\s*[}\]])/g, '$1');
}

function parseJsonTolerant(raw: string): unknown {
  const body = stripCodeFence(raw);
  try {
    return JSON.parse(body);
  } catch {
    return JSON.parse(repairJson5(body));
  }
}

const CMD_START_RE = /^(?:_\s*\.|\.|_)\s*(set|assign|insert|add|remove|unset|delete)\s*\(/;

/** 匹配 7 种 MVU 文本命令(`_.set`/`_.assign`/`_.insert`/`_.add`/`_.remove`/`_.unset`/`_.delete`)及其调用片段 */
function findCommandCalls(content: string): Array<{ cmd: MvuCallName; body: string }> {
  const calls: Array<{ cmd: MvuCallName; body: string }> = [];
  let i = 0;
  while (i < content.length) {
    const ch = content[i];
    // 跳过命令外的行注释与块注释,防止被注释掉的语句误触发
    if (ch === '/' && content[i + 1] === '/') {
      const nl = content.indexOf('\n', i + 2);
      i = nl < 0 ? content.length : nl + 1;
      continue;
    }
    if (ch === '/' && content[i + 1] === '*') {
      const end = content.indexOf('*/', i + 2);
      i = end < 0 ? content.length : end + 2;
      continue;
    }
    if (ch === '_' || ch === '.') {
      // 防止命中标识符中间的下划线(如 foo_add(...) / my_set(...))
      if (ch === '_' && i > 0 && /[\w$]/.test(content[i - 1])) {
        i++;
        continue;
      }
      const hit = CMD_START_RE.exec(content.slice(i));
      if (hit) {
        const cmd = hit[1] as MvuCallName;
        const openIdx = i + hit[0].length - 1; // '(' 位置
        const closeIdx = scanBalanced(content, openIdx);
        if (closeIdx <= openIdx) {
          i = openIdx + 1;
          continue;
        }
        // 语句结束:')' 后直到 ';' 或行尾;若 ';' 后同行紧跟 `//注释` 则一并包含
        let stmtEnd = closeIdx + 1;
        while (stmtEnd < content.length && content[stmtEnd] !== ';' && content[stmtEnd] !== '\n' && content[stmtEnd] !== '\r') {
          stmtEnd++;
        }
        if (stmtEnd < content.length && content[stmtEnd] === ';') {
          let k = stmtEnd + 1;
          while (k < content.length && (content[k] === ' ' || content[k] === '\t')) k++;
          if (content[k] === '/' && content[k + 1] === '/') {
            const nl = content.indexOf('\n', stmtEnd);
            stmtEnd = nl < 0 ? content.length : nl;
          }
        }
        calls.push({ cmd, body: content.slice(openIdx, stmtEnd) });
        i = stmtEnd + 1;
        continue;
      }
    }
    i++;
  }
  return calls;
}

/** 从 start(指向 '(')开始扫描到配对 ')' 的索引;未配对返回 start */
function scanBalanced(s: string, start: number): number {
  let depth = 0;
  let quote: string | null = null;
  let esc = false;
  for (let i = start; i < s.length; i++) {
    const ch = s[i];
    if (quote) {
      if (esc) {
        esc = false;
      } else if (ch === '\\') {
        esc = true;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '/' && s[i + 1] === '*') {
      const end = s.indexOf('*/', i + 2);
      if (end < 0) return start;
      i = end + 1;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === '`') {
      quote = ch;
    } else if (ch === '(' || ch === '[' || ch === '{') {
      depth++;
    } else if (ch === ')' || ch === ']' || ch === '}') {
      depth--;
      if (depth === 0) return i;
    }
  }
  return start;
}

/** 在顶层逗号处切分参数(忽略引号与嵌套结构) */
function splitTopLevel(s: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let quote: string | null = null;
  let esc = false;
  let cur = '';
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (quote) {
      cur += ch;
      if (esc) {
        esc = false;
      } else if (ch === '\\') {
        esc = true;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'" || ch === '`') {
      quote = ch;
      cur += ch;
    } else if (ch === '(' || ch === '[' || ch === '{') {
      depth++;
      cur += ch;
    } else if (ch === ')' || ch === ']' || ch === '}') {
      depth--;
      cur += ch;
    } else if (ch === ',' && depth === 0) {
      parts.push(cur);
      cur = '';
    } else {
      cur += ch;
    }
  }
  if (cur.trim()) parts.push(cur);
  return parts;
}

/** 解析任意 JS 风格字面量:字符串(单/双/反引号)、数字(含显式 + 号)、布尔、null、对象、数组(含 JSON5 容错) */
export function parseJsValue(raw: string): JsonValue {
  const t = raw.trim();
  if (t.startsWith("'") || t.startsWith('"') || t.startsWith('`')) {
    return parseJsString(t);
  }
  if (/^\+\d+(?:\.\d+)?(?:[eE][+-]?\d+)?$/.test(t)) {
    const n = Number(t);
    if (Number.isFinite(n)) return n;
  }
  try {
    // 其余按 JSON 解析(对象/数组/数字/布尔/null)
    return JSON.parse(t) as JsonValue;
  } catch {
    if (t.startsWith('{') || t.startsWith('[')) {
      try {
        return parseJsonTolerant(t) as JsonValue;
      } catch {
        /* 回落字符串 */
      }
    }
    // 兜底:视作字符串
    return stripQuotes(t);
  }
}

function parseJsString(t: string): string {
  let s = t;
  if (
    (s.startsWith("'") && s.endsWith("'")) ||
    (s.startsWith('"') && s.endsWith('"')) ||
    (s.startsWith('`') && s.endsWith('`'))
  ) {
    s = s.slice(1, -1);
  }
  return s
    .replace(/\\'/g, "'")
    .replace(/\\"/g, '"')
    .replace(/\\\\/g, '\\')
    .replace(/\\n/g, '\n')
    .replace(/\\r/g, '\r')
    .replace(/\\t/g, '\t');
}

function stripQuotes(t: string): string {
  return t.replace(/^['"`]|['"`]$/g, '');
}

/** 从单条 MVU 文本命令片段(含 `(` 起、含 `);//原因` 或 `;//原因`)解析命令;解析失败返回 null */
export function parseMvuStatement(cmdName: MvuCallName, body: string): UpdateCommand | null {
  // 去掉行尾注释 `//...`
  let code = body;
  const commentIdx = findLineComment(code);
  const reason = commentIdx >= 0 ? code.slice(commentIdx + 2).trim().replace(/;*$/, '').trim() : findBlockReason(code);
  if (commentIdx >= 0) code = code.slice(0, commentIdx);
  code = code.trim();
  // 剥尾部 ';'
  if (code.endsWith(';')) code = code.slice(0, -1).trim();
  // 剥最外层 ( ... )
  if (code.startsWith('(') && code.endsWith(')')) code = code.slice(1, -1).trim();
  const parts = splitTopLevel(code);

  if (cmdName === 'remove' || cmdName === 'unset' || cmdName === 'delete') {
    if (parts.length < 1) return null;
    const path = stripQuotes(parts[0].trim()).trim();
    if (!path) return null;
    if (parts.length >= 2) {
      return {
        op: 'removeItem',
        path,
        oldValue: null,
        newValue: parseJsValue(parts[1]),
        reason,
      };
    }
    return { op: 'remove', path, oldValue: null, newValue: null, reason };
  }

  if (cmdName === 'add') {
    if (parts.length !== 2) return null;
    const path = stripQuotes(parts[0].trim()).trim();
    if (!path) return null;
    return {
      op: 'delta',
      path,
      oldValue: null,
      newValue: parseJsValue(parts[1]),
      reason,
    };
  }

  if (cmdName === 'assign' || cmdName === 'insert') {
    if (parts.length < 2) return null;
    const rawPathArg = parts[0].trim();
    if (!rawPathArg) return null;
    const base = stripQuotes(rawPathArg).trim();
    if (parts.length >= 3) {
      const keyVal = parseJsValue(parts[1]);
      const sub = String(keyVal ?? '').trim();
      const path = base ? (sub ? `${base}.${sub}` : base) : sub;
      if (!path) return null;
      return {
        op: 'insert',
        path,
        oldValue: null,
        newValue: parseJsValue(parts[2]),
        reason,
      };
    }
    const newValue = parseJsValue(parts[1]);
    if (!base && !(newValue !== null && typeof newValue === 'object' && !Array.isArray(newValue))) {
      return null;
    }
    return { op: 'assign', path: base, oldValue: null, newValue, reason };
  }

  // set: 2 参(path, new) 或 3 参(path, old, new)
  if (parts.length < 2) return null;
  const path = stripQuotes(parts[0].trim()).trim();
  if (!path) return null;
  const oldValue = parts.length >= 3 ? parseJsValue(parts[1]) : null;
  const newValue = parts.length >= 3 ? parseJsValue(parts[2]) : parseJsValue(parts[1]);
  return { op: 'set', path, oldValue, newValue, reason };
}

/** 兼容入口:解析单条 `_.set(...)` 语句片段 */
export function parseSetStatement(body: string): UpdateCommand | null {
  return parseMvuStatement('set', body);
}

/** 行注释起点(忽略引号内) */
function findLineComment(s: string): number {
  let quote: string | null = null;
  let esc = false;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (quote) {
      if (esc) {
        esc = false;
      } else if (ch === '\\') {
        esc = true;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'" || ch === '`') {
      quote = ch;
    } else if (ch === '/' && s[i + 1] === '/') {
      return i;
    }
  }
  return -1;
}

/** 提取块级注释 /* ... *` `/ 中的原因文本 */
function findBlockReason(s: string): string {
  const block = /\/\*([\s\S]*?)\*\//.exec(s);
  return block ? block[1].trim() : '';
}

/**
 * 主入口:从 assistant 消息原文提取并剥离 UpdateVariable 块,同时解析全部更新命令。
 * 兼容两种块内格式:
 *   1. 酒馆助手格式:<Analysis>…</Analysis><JSONPatch>[{op,path,value},…]</JSONPatch>
 *   2. MagVarUpdate 格式:_.set('path', old, new);//原因
 */
export function parseUpdateVariable(text: string): UpdateVariableParse {
  const commands: UpdateCommand[] = [];
  let cleaned = text;
  const scanText = maskOuterThinking(text);
  const blocks: string[] = [];
  const removeRanges: Array<[number, number]> = [];
  BLOCK_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = BLOCK_RE.exec(scanText)) !== null) {
    blocks.push(m[2]);
    removeRanges.push([m.index, m.index + m[0].length]);
  }
  let initvar: string | undefined;
  if (blocks.length > 0) {
    let out = '';
    let last = 0;
    for (const [s, e] of removeRanges) {
      out += text.slice(last, s);
      last = e;
    }
    out += text.slice(last);
    cleaned = out;
    for (const block of blocks) {
      // <initvar> 初始化段(开场白播种初始变量;多段拼接)
      const iv = extractInitVar(block);
      if (iv) initvar = initvar ? `${initvar}\n${iv}` : iv;
      // 优先酒馆助手 JSONPatch 格式(含 <json_patch> 与 JSON5 容错)
      const jsonPatch = parseJsonPatchBlock(block);
      if (jsonPatch) {
        commands.push(...jsonPatch);
        continue;
      }
      // 回落 MagVarUpdate 文本命令(_.set / _.assign / _.insert / _.add / _.remove / _.unset / _.delete)
      const maskedBlock = maskInnerThinking(block);
      for (const { cmd: cmdName, body } of findCommandCalls(maskedBlock)) {
        const cmd = parseMvuStatement(cmdName, body);
        if (cmd) commands.push(cmd);
      }
    }
  }
  return initvar !== undefined ? { cleaned, commands, initvar } : { cleaned, commands };
}

/** 提取块内 `<initvar>` 段原文(去标签;空段返回 undefined) */
function extractInitVar(block: string): string | undefined {
  const m = /<\s*initvar\b[^>]*>([\s\S]*?)<\/\s*initvar\s*>/i.exec(block);
  const body = m?.[1].trim();
  return body ? body : undefined;
}

/** 解析块内 <JSONPatch>/<json_patch> 数组为更新命令(支持围栏与 JSON5 容错);无该标签或解析失败返回 null */
function parseJsonPatchBlock(block: string): UpdateCommand[] | null {
  const m = /<\s*(?:JSONPatch|json_patch)\b[^>]*>([\s\S]*?)<\/\s*(?:JSONPatch|json_patch)\s*>/i.exec(block);
  let rawBody: string | null = m ? m[1] : null;
  if (rawBody === null) {
    const trimmed = stripCodeFence(block);
    if (trimmed.startsWith('[') && trimmed.endsWith(']')) {
      rawBody = trimmed;
    } else {
      return null;
    }
  }
  let arr: Array<Record<string, unknown>>;
  try {
    const parsed = parseJsonTolerant(rawBody);
    if (!Array.isArray(parsed)) return null;
    arr = parsed as Array<Record<string, unknown>>;
  } catch {
    return null;
  }
  const cmds: UpdateCommand[] = [];
  for (const item of arr) {
    if (!item || typeof item !== 'object') continue;
    const cmd = jsonPatchToCommand(item);
    if (cmd) cmds.push(cmd);
  }
  return cmds.length > 0 ? cmds : null;
}

/** 解析单块正文（或无标签包裹的裸命令/JSONPatch，供 Mvu.parseMessage 复用） */
export function parseBareMvuCommands(text: string): UpdateCommand[] {
  const masked = maskOuterThinking(text);
  const jsonPatch = parseJsonPatchBlock(masked);
  if (jsonPatch) return jsonPatch;
  const cmds: UpdateCommand[] = [];
  const inner = maskInnerThinking(masked);
  for (const { cmd: cmdName, body } of findCommandCalls(inner)) {
    const cmd = parseMvuStatement(cmdName, body);
    if (cmd) cmds.push(cmd);
  }
  return cmds;
}

/** RFC 6901 JSON Pointer 解码为精确段数组（保留含字面量 `.` 的键，顺序为先 `~1` → `/` 再 `~0` → `~`） */
export function pointerToSegments(p: string): string[] {
  if (!p) return [];
  const stripped = p.startsWith('/') ? p.slice(1) : p;
  if (!stripped) return [];
  return stripped
    .split('/')
    .filter((s) => s.length > 0)
    .map((s) => s.replace(/~1/g, '/').replace(/~0/g, '~'));
}

/** 单条 JSON Patch 操作 → UpdateCommand(/NPC/Dr. Smith/hp 保留 segments 不被点号拆开) */
function jsonPatchToCommand(item: Record<string, unknown>): UpdateCommand | null {
  const op = String(item.op ?? '').trim().toLowerCase();
  // move/copy 支持 path 或 to 别名;其他操作取 path(与后端 extract_json_patch 一致)
  const rawPath =
    op === 'move' || op === 'copy'
      ? (item.to ?? item.path ?? '')
      : (item.path ?? item.from ?? '');
  const segments = pointerToSegments(String(rawPath));
  if (segments.length === 0) return null;
  const path = segments.join('.');
  const reason = '更新';
  switch (op) {
    case 'replace':
    case 'set':
      return { op: 'set', path, segments, oldValue: null, newValue: item.value as JsonValue, reason };
    case 'add':
    case 'insert':
      return { op: 'insert', path, segments, oldValue: null, newValue: item.value as JsonValue, reason };
    case 'delta':
    case 'addvar':
      return { op: 'delta', path, segments, oldValue: null, newValue: item.value as JsonValue, reason };
    case 'remove':
      return { op: 'remove', path, segments, oldValue: null, newValue: null, reason };
    case 'move': {
      const fromSegments = pointerToSegments(String(item.from ?? ''));
      if (fromSegments.length === 0) return null;
      return {
        op: 'move',
        path,
        segments,
        from: fromSegments.join('.'),
        fromSegments,
        oldValue: null,
        newValue: null,
        reason,
      };
    }
    case 'copy': {
      const fromSegments = pointerToSegments(String(item.from ?? ''));
      if (fromSegments.length === 0) return null;
      return {
        op: 'copy',
        path,
        segments,
        from: fromSegments.join('.'),
        fromSegments,
        oldValue: null,
        newValue: null,
        reason,
      };
    }
    case 'test':
      return { op: 'test', path, segments, oldValue: null, newValue: item.value as JsonValue, reason };
    default:
      return null;
  }
}

/** 是否包含 UpdateVariable 块(快速判断) */
export function hasUpdateVariable(text: string): boolean {
  BLOCK_RE.lastIndex = 0;
  return BLOCK_RE.test(text);
}
