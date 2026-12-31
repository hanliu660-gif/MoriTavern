import { parseUpdateVariable } from '../mvu/parser';

const STATUS_VAR_RE = /<\/?\s*status_current_variable\s*>/gi;

/** 剥离协议块/段标签:UpdateVariable 块 + status_current_variable 标签 */
export function stripProtocolBlocks(text: string): string {
  const t = parseUpdateVariable(text).cleaned;
  return t.replace(STATUS_VAR_RE, '');
}
