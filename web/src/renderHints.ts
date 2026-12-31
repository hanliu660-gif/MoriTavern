import { toRaw } from 'vue';
import { isFrontend } from './renderPanel';

type Fragment = { role: string; content: string; content_display?: string; streaming?: boolean };
const pageStart = /^(?:<!doctype\s+html\b|<(?:html|body|head)\b)/i;
export function isCardDocument(text: string): boolean {
  if (!isFrontend(text)) return false;
  const trimmed = text.trim();
  if (pageStart.test(trimmed)) return true;
  // 仅整条消息是一份 HTML 文档时自动切换，普通技术讨论与多段引用继续阅读。
  const fenced = trimmed.match(/^```(?:html)?\s*\n([\s\S]*?)```$/i);
  return !!fenced && !fenced[1].includes('```') && pageStart.test(fenced[1].trimStart());
}

// 识别界面只决定使用哪种正文渲染器，脚本是否能执行由独立授权和沙箱决定。
const cardTags = /<(?:details|summary|section|article|div|table|figure|button|form|style|script|svg|img|audio|video|canvas|progress|meter|span|aside|header|footer|main|select|input|textarea|label|p|br|hr|strong|em|b|i|u|s|small|sub|sup|del|ins|mark|h[1-6]|ul|ol|li|blockquote|pre|a|center|font|ruby)(?=[\s/>])[^>]*>/i;
function cardSource(text: string): string {
  if (!text.includes('<')) return '';
  if (isCardDocument(text)) return text;
  // 片段可以和叙述混排。说明里的代码样例不参与显示和授权提示判定。
  const source = text.includes('`') ? text.replace(/```[\s\S]*?(?:```|$)|`[^`\n]*`/g, '') : text;
  return cardTags.test(source) ? source : '';
}

export function hasCardMarkup(text: string): boolean {
  return !!cardSource(text);
}

export function hasCardScript(text: string): boolean {
  return /<script\b|<[a-z][^>]*\son[a-z]+\s*=/i.test(cardSource(text));
}

export function containsFrontend(messages: readonly Fragment[], matches = hasCardMarkup): boolean {
  const page = (m?: Fragment) => m?.role === 'assistant' && !m.streaming &&
    matches(m.content_display ?? m.content);
  const end = messages.length - 1;
  if (page(messages[0]) || (end > 0 && page(messages[end]))) return true;
  // 重开会话时卡片也可能在中间。仅为命中的历史消息建立响应式依赖，
  // 避免长会话为数万条普通消息创建代理，流式更新期间也不读取未完成的正文。
  const history = toRaw(messages);
  for (let i = 1; i < end; i++) {
    if (page(history[i]) && page(messages[i])) return true;
  }
  return false;
}

/** 卡内是否含可渲染界面的启用规则，普通文字替换不需要开启 HTML 或授权 JS */
export function hasRenderableScripts(
  scripts: ReadonlyArray<{ enabled?: boolean; replace_string?: string | null }>,
  matches = hasCardMarkup,
): boolean {
  return scripts.some((s) => s.enabled !== false && !!s.replace_string && matches(s.replace_string));
}

export interface RenderHintState {
  characterId: string | null;
  renderHtml: boolean;
  scriptAuthorized: boolean;
  hasRenderable: boolean;
  /** 该角色已被用户关闭 HTML 提示 */
  renderHintDismissed: boolean;
  /** 该角色已被用户关闭 JS 授权提示 */
  jsHintDismissed: boolean;
}

/** 「HTML 未开」提示是否显示(提示开启渲染) */
export function shouldShowRenderHint(s: RenderHintState): boolean {
  return !!s.characterId && s.hasRenderable && !s.renderHtml && !s.renderHintDismissed;
}

/**
 * 「JS 未授权」提示是否显示。只在 HTML 已开时出现:HTML 未开时界面还没显示,
 * 先解决渲染可见性(上一条提示),避免两条同时压在顶栏下。
 */
export function shouldShowJsAuthHint(s: RenderHintState): boolean {
  return (
    !!s.characterId &&
    s.hasRenderable &&
    s.renderHtml &&
    !s.scriptAuthorized &&
    !s.jsHintDismissed
  );
}
