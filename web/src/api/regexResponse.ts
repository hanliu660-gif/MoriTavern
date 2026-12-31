import type { RegexScript } from './types';

/** 空数组是合法的空库。缺失或破损的响应不能使现有规则被误当作空库。 */
export function checkedRegexScripts(data: { ok?: boolean; scripts?: RegexScript[] }): RegexScript[] {
  if (data?.ok !== true || !Array.isArray(data.scripts) || data.scripts.some(rule =>
    !rule || typeof rule.id !== 'string' || typeof rule.script_name !== 'string' ||
    typeof rule.find_regex !== 'string' || typeof rule.replace_string !== 'string' ||
    typeof rule.enabled !== 'boolean' || typeof rule.markdown_only !== 'boolean')) {
    throw new Error('没有收到完整的正则库，请重新读取。');
  }
  return data.scripts;
}
