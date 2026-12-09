// tavernMacroLike.ts — L1 宿主侧 registerMacroLike 注册表与 JSR TavernRegex 转换/执行纯函数。
import type { RegexScript } from '../api/types';
import { compileRegexScript, expandReplaceRefs, substituteReplaceMacros } from './regexReplace';
import type { TavernRegex, TavernRegexScope } from './tavernRuntimeTypes';

export interface MacroLikeContext {
  message_id?: number;
  role?: 'user' | 'assistant' | 'system';
}

export type MacroLikeReplacer = string | ((ctx: MacroLikeContext, substring: string, ...args: unknown[]) => string);

interface HostMacroLikeEntry {
  ownerKey: string;
  regex: RegExp;
  replace: MacroLikeReplacer;
}

const macroLikes: HostMacroLikeEntry[] = [];
let macroLikeVersion = 0;

export function getMacroLikeVersion(): number {
  return macroLikeVersion;
}

export function listHostMacroLikes(): readonly HostMacroLikeEntry[] {
  return macroLikes;
}

export function registerHostMacroLike(
  regex: RegExp | string,
  replace: MacroLikeReplacer,
  ownerKey = 'host',
): { unregister: () => void } {
  const re = typeof regex === 'string' ? compileRegexScript(regex) : regex;
  if (!re) return { unregister: () => undefined };
  if (!macroLikes.some((m) => m.regex.source === re.source && m.ownerKey === ownerKey)) {
    macroLikes.push({ ownerKey, regex: re, replace });
    macroLikeVersion += 1;
  }
  return { unregister: () => unregisterHostMacroLike(re, ownerKey) };
}

export function unregisterHostMacroLike(regex: RegExp | string, ownerKey?: string): void {
  const src = typeof regex === 'string' ? (compileRegexScript(regex)?.source ?? regex) : regex.source;
  let removed = false;
  for (let i = macroLikes.length - 1; i >= 0; i -= 1) {
    const m = macroLikes[i];
    if (m.regex.source === src && (!ownerKey || m.ownerKey === ownerKey)) {
      macroLikes.splice(i, 1);
      removed = true;
    }
  }
  if (removed) macroLikeVersion += 1;
}

export function clearOwnerMacroLikes(ownerKey: string): void {
  if (!ownerKey) return;
  let removed = false;
  for (let i = macroLikes.length - 1; i >= 0; i -= 1) {
    if (macroLikes[i].ownerKey === ownerKey) {
      macroLikes.splice(i, 1);
      removed = true;
    }
  }
  if (removed) macroLikeVersion += 1;
}

export function clearAllHostMacroLikes(): void {
  if (macroLikes.length === 0) return;
  macroLikes.length = 0;
  macroLikeVersion += 1;
}

export function applyHostMacroLikes(text: string, ctx: MacroLikeContext = {}): string {
  if (!text || macroLikes.length === 0) return text;
  let out = text;
  for (const m of macroLikes) {
    try {
      m.regex.lastIndex = 0;
      out = out.replace(m.regex, (sub, ...args) => {
        if (typeof m.replace === 'function') {
          const r = m.replace(ctx, sub, ...args);
          return r == null ? '' : String(r);
        }
        return m.replace;
      });
    } catch {
      /* 单个宏异常不阻断渲染 */
    }
  }
  return out;
}

export function toTavernRegex(s: RegexScript, scope?: TavernRegexScope): TavernRegex {
  const pl = Array.isArray(s.placement) ? s.placement : [1, 2];
  return {
    id: String(s.id ?? ''),
    script_name: String(s.script_name ?? ''),
    enabled: s.enabled !== false,
    find_regex: String(s.find_regex ?? ''),
    trim_strings: Array.isArray(s.trim_strings) ? s.trim_strings.map(String) : [],
    replace_string: String(s.replace_string ?? ''),
    source: {
      user_input: pl.includes(1),
      ai_output: pl.includes(2),
      slash_command: pl.includes(3),
      world_info: pl.includes(5),
      reasoning: pl.includes(6),
    },
    destination: {
      display: Boolean(s.markdown_only),
      prompt: Boolean(s.prompt_only),
    },
    run_on_edit: Boolean(s.run_on_edit ?? s.runOnEdit),
    min_depth: typeof s.min_depth === 'number' ? s.min_depth : null,
    max_depth: typeof s.max_depth === 'number' ? s.max_depth : null,
    ...(scope ? { scope } : {}),
  };
}

export function fromTavernRegex(r: TavernRegex): RegexScript {
  const placement: number[] = [];
  if (r.source?.user_input) placement.push(1);
  if (r.source?.ai_output) placement.push(2);
  if (r.source?.slash_command) placement.push(3);
  if (r.source?.world_info) placement.push(5);
  if (r.source?.reasoning) placement.push(6);
  return {
    id: String(r.id || `rx_${Date.now()}`),
    script_name: String(r.script_name || `未命名-${r.id || 'regex'}`),
    enabled: r.enabled !== false,
    find_regex: String(r.find_regex ?? ''),
    trim_strings: Array.isArray(r.trim_strings) ? r.trim_strings.map(String) : [],
    replace_string: String(r.replace_string ?? ''),
    markdown_only: Boolean(r.destination?.display),
    prompt_only: Boolean(r.destination?.prompt),
    run_on_edit: Boolean(r.run_on_edit),
    min_depth: typeof r.min_depth === 'number' ? r.min_depth : null,
    max_depth: typeof r.max_depth === 'number' ? r.max_depth : null,
    placement,
  };
}

export function formatWithTavernRegexes(
  text: string,
  regexes: readonly TavernRegex[],
  source: keyof TavernRegex['source'],
  destination: 'display' | 'prompt',
  opts?: { depth?: number; character_name?: string; user_name?: string; characterRegexEnabled?: boolean },
): string {
  let out = String(text ?? '');
  const depth = opts?.depth;
  const charOk = opts?.characterRegexEnabled !== false;
  const macros = { charName: opts?.character_name ?? '', userName: opts?.user_name ?? '用户' };
  for (const r of regexes) {
    if (!r.enabled) continue;
    if (r.scope === 'character' && !charOk) continue;
    if (!r.source?.[source]) continue;
    const dst = r.destination;
    const matchDest =
      destination === 'display'
        ? Boolean(dst?.display || !dst?.prompt)
        : Boolean(dst?.prompt || !dst?.display);
    if (!matchDest) continue;
    if (typeof depth === 'number') {
      if (r.min_depth != null && depth < r.min_depth) continue;
      if (r.max_depth != null && depth > r.max_depth) continue;
    }
    const re = compileRegexScript(r.find_regex, 0, macros);
    if (!re) continue;
    out = out.replace(re, (...args: unknown[]) => {
      if (!r.replace_string) return '';
      const exp = expandReplaceRefs(r.replace_string, args, r.trim_strings, macros);
      return substituteReplaceMacros(exp, macros);
    });
  }
  out = substituteReplaceMacros(out, macros);
  const role: MacroLikeContext['role'] =
    source === 'user_input' ? 'user' : source === 'ai_output' ? 'assistant' : 'system';
  return applyHostMacroLikes(out, { role });
}
