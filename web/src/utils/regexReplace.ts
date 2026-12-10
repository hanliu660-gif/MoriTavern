// SillyTavern 正则替换辅助函数(从 render.ts 拆出以保持 render.ts < 1000 行):
// - splitJsRegex / compileRegexScript: 忠实保留作者 flags(不再强加 g)
// - substituteReplaceMacros / substituteFindMacros: {{user}}/{{char}}/{{getvar::path}}/{{getglobalvar::path}}(大小写不敏感)
// - applyTrimStrings: ST filterString(仅作用于捕获组值,每项先展开宏再全量剥除)
// - expandReplaceRefs: {{match}}(/gi)→$0、$0/$n/$<name>、缺组空串、保留其余 $ 字面量

export interface RegexDisplayMacroCtx {
  charName?: string;
  userName?: string;
  placement?: number;
  vars?: Record<string, unknown>;
  globalVars?: Record<string, unknown>;
  isEdit?: boolean;
}

const UNSAFE_PATH_KEYS = new Set(['__proto__', 'constructor', 'prototype']);

function resolveVarPath(bag: Record<string, unknown> | undefined, rawPath: string): string | undefined {
  if (!bag) return undefined;
  const key = rawPath.trim();
  if (!key) return '';
  let cur: unknown;
  if (Object.prototype.hasOwnProperty.call(bag, key)) {
    cur = bag[key];
  } else {
    cur = bag;
    for (const seg of key.split('.')) {
      if (!seg || UNSAFE_PATH_KEYS.has(seg) || cur == null || typeof cur !== 'object') {
        cur = undefined;
        break;
      }
      cur = (cur as Record<string, unknown>)[seg];
    }
  }
  if (cur == null) return '';
  return typeof cur === 'object' ? JSON.stringify(cur) : String(cur);
}

function escapeRegexLiteral(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/\n/g, '\\n').replace(/\r/g, '\\r').replace(/\t/g, '\\t');
}

/** 展开替换/查找串中的显示层与变量宏({{user}}/{{char}}/{{getvar::path}}/{{getglobalvar::path}},大小写不敏感) */
export function substituteReplaceMacros(
  text: string,
  ctx: RegexDisplayMacroCtx,
  fmt?: (v: string) => string,
): string {
  if (!text.includes('{{')) return text;
  const wrap = fmt ?? ((v: string) => v);
  return text
    .replace(/\{\{\s*(?:user|user_name)\s*\}\}/gi, () => wrap(ctx.userName ?? '用户'))
    .replace(/\{\{\s*(?:char|char_name|character_name)\s*\}\}/gi, () => wrap(ctx.charName ?? ''))
    .replace(/\{\{\s*(getglobalvar|getvar)\s*::\s*([^}]+?)\s*\}\}/gi, (m, kind: string, path: string) => {
      const bag = kind.toLowerCase() === 'getglobalvar' ? ctx.globalVars : ctx.vars;
      const val = resolveVarPath(bag, path);
      return val === undefined ? m : wrap(val);
    });
}

export const expandRegexDisplayMacros = substituteReplaceMacros;

/** ST substituteRegex(0=NONE / 1=RAW / 2=ESCAPED):在编译 findRegex 前对查找串做宏替换 */
export function substituteFindMacros(
  pattern: string,
  mode: number | undefined,
  macros?: RegexDisplayMacroCtx,
): string {
  if (!macros || !mode) return pattern;
  return substituteReplaceMacros(pattern, macros, mode === 2 ? escapeRegexLiteral : undefined);
}

/** JS 风格正则拆分为 (pattern, flags);非 /.../ 形式按 ST / 后端口径默认启用全局匹配 g */
export function splitJsRegex(input: string): { pattern: string; flags: string } | null {
  const t = input.trim();
  if (t.length >= 2 && t.startsWith('/')) {
    const m = /^\/([\s\S]*)\/([dgimsuvy]*)$/.exec(t);
    if (m) return { pattern: m[1], flags: m[2] };
  }
  return { pattern: t, flags: 'g' };
}

/** 编译 ST 正则脚本(带 /.../ 包裹时忠实保留原始 flags;无斜杠包裹时默认全局 g，与 ST 及后端一致) */
export function compileRegexScript(
  findRegex: string,
  substituteRegex?: number,
  macros?: RegexDisplayMacroCtx,
): RegExp | null {
  const parsed = splitJsRegex(findRegex);
  if (!parsed || !parsed.pattern) return null;
  const pat = substituteFindMacros(parsed.pattern, substituteRegex, macros);
  if (!pat) return null;
  try {
    return new RegExp(pat, parsed.flags);
  } catch {
    return null;
  }
}

/** ST filterString:仅对捕获组值执行 trim_strings 全量剥除(支持每项先展开宏) */
export function applyTrimStrings(
  val: string,
  trimStrings?: string[],
  macros?: RegexDisplayMacroCtx,
): string {
  if (!trimStrings?.length) return val;
  let out = val;
  for (const raw of trimStrings) {
    const needle = macros ? substituteReplaceMacros(raw, macros) : raw;
    if (needle) out = out.split(needle).join('');
  }
  return out;
}

export function resolveReplaceCapture(
  args: unknown[],
  num: string | undefined,
  name: string | undefined,
  trimStrings?: string[],
  macros?: RegexDisplayMacroCtx,
): string {
  const maybeGroups = args[args.length - 1];
  const namedGroups =
    maybeGroups !== null && typeof maybeGroups === 'object'
      ? (maybeGroups as Record<string, string | undefined>)
      : undefined;
  const groupCount = (namedGroups ? args.length - 3 : args.length - 2) - 1;
  let raw: string;
  if (name !== undefined) {
    raw = namedGroups?.[name] ?? '';
  } else {
    const i = Number(num);
    raw = i === 0 ? (args[0] as string) : i <= groupCount ? ((args[i] as string | undefined) ?? '') : '';
  }
  return applyTrimStrings(raw, trimStrings, macros);
}

export function expandReplaceRefs(
  replaceString: string,
  args: unknown[],
  trimStrings?: string[],
  macros?: RegexDisplayMacroCtx,
): string {
  return replaceString
    .replace(/{{match}}/gi, '$0')
    .replaceAll(/\$(\d+)|\$<([^>]+)>/g, (_m, num?: string, name?: string) =>
      resolveReplaceCapture(args, num, name, trimStrings, macros),
    );
}
