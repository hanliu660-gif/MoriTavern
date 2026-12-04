// SillyTavern 正则替换辅助函数(从 render.ts 拆出以保持 render.ts < 1000 行):
// - substituteFindMacros: substitute_regex(0=NONE / 1=RAW / 2=ESCAPED)
// - applyTrimStrings: ST filterString(仅作用于捕获组值,每项先展开身份宏再全量剥除)
// - expandReplaceRefs: {{match}}(/gi)→$0、$0/$n/$<name>、缺组空串、保留其余 $ 字面量

export interface RegexDisplayMacroCtx {
  charName?: string;
  userName?: string;
  placement?: number;
}

export function expandRegexDisplayMacros(text: string, ctx: RegexDisplayMacroCtx): string {
  const charName = ctx.charName ?? '';
  const userName = ctx.userName ?? '用户';
  return text
    .replace(/\{\{\s*(?:user|user_name)\s*\}\}/gi, userName)
    .replace(/\{\{\s*(?:char|char_name|character_name)\s*\}\}/gi, charName);
}

function escapeRegexLiteral(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/** ST substituteRegex(0=NONE / 1=RAW / 2=ESCAPED):在编译 findRegex 前对查找串做宏替换 */
export function substituteFindMacros(
  pattern: string,
  mode: number | undefined,
  macros?: RegexDisplayMacroCtx,
): string {
  if (!macros || !mode) return pattern;
  const fmt = (v: string) => (mode === 2 ? escapeRegexLiteral(v) : v);
  const u = fmt(macros.userName ?? '用户');
  const c = fmt(macros.charName ?? '');
  return pattern
    .replace(/\{\{\s*(?:user|user_name)\s*\}\}/gi, u)
    .replace(/\{\{\s*(?:char|char_name|character_name)\s*\}\}/gi, c);
}

/** ST filterString:仅对捕获组值执行 trim_strings 全量剥除(支持每项先展开身份宏) */
export function applyTrimStrings(
  val: string,
  trimStrings?: string[],
  macros?: RegexDisplayMacroCtx,
): string {
  if (!trimStrings?.length) return val;
  let out = val;
  for (const raw of trimStrings) {
    const needle = macros ? expandRegexDisplayMacros(raw, macros) : raw;
    if (needle) out = out.split(needle).join('');
  }
  return out;
}

export function expandReplaceRefs(
  replaceString: string,
  args: unknown[],
  trimStrings?: string[],
  macros?: RegexDisplayMacroCtx,
): string {
  const withMatch = replaceString.replace(/{{match}}/gi, '$0');
  const match = args[0] as string;
  const maybeGroups = args[args.length - 1];
  const namedGroups =
    maybeGroups !== null && typeof maybeGroups === 'object'
      ? (maybeGroups as Record<string, string | undefined>)
      : undefined;
  const offsetIndex = namedGroups ? args.length - 3 : args.length - 2;
  const groupCount = offsetIndex - 1;
  return withMatch.replaceAll(
    /\$(\d+)|\$<([^>]+)>/g,
    (_m, num: string | undefined, name: string | undefined) => {
      let raw: string;
      if (name !== undefined) {
        raw = namedGroups?.[name] ?? '';
      } else {
        const i = Number(num);
        raw = i === 0 ? match : i <= groupCount ? ((args[i] as string | undefined) ?? '') : '';
      }
      return applyTrimStrings(raw, trimStrings, macros);
    },
  );
}
