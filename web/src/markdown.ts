// markdown.ts — 消息 Markdown 渲染(默认开启)
// 兼容增强(P1-3): Showdown 图片尺寸 `=200x100`、`__underline__` → `<u>`、正文对话引号 `<q>`。
import MarkdownIt, { type MarkdownIt as MarkdownItInstance, type Token } from 'markdown-it';
import { stripProtocolBlocks } from './utils/messageText';
import { extractFallbackThinkBlocks, isSingleThinkBlock } from './utils/htmlCompat';

const IMG_DIM_RE = /(?:^|\s)=(\d+(?:%|px)?|\*)?x(\d+(?:%|px)?|\*)?(?=\s|$)/i;
const CJK_UL_RE = /(?<![A-Za-z0-9_])__([^_\n](?:[^\n]*?[^_\n])?)__(?![A-Za-z0-9_])/g;
const QUOTE_RE =
  /("[^"\n]+"|\u201C[^\u201C\u201D\n]+\u201D|\u300C[^\u300C\u300D\n]+\u300D|\u300E[^\u300E\u300F\n]+\u300F|\u00AB[^\u00AB\u00BB\n]+\u00BB|\uFF02[^\uFF02\n]+\uFF02)/g;
const QUOTE_HINT_RE = /["\u201C\u300C\u300E\u00AB\uFF02]/;
const SKIP_OPEN_RE = /^<(?:q|code|pre|style|script)\b[^>]*>$/i;
const SKIP_CLOSE_RE = /^<\/(?:q|code|pre|style|script)\s*>$/i;

/** 剥离 HTML 注释(含未闭合尾部注释,流式防闪字面) */
export function stripHtmlComments(text: string): string {
  return text.replace(/<!--[\s\S]*?-->/g, '').replace(/<!--[\s\S]*$/, '');
}

export { stripProtocolBlocks };

function splitTextTokens(
  content: string,
  re: RegExp,
  TokenCtor: new (type: string, tag: string, nesting: 1 | 0 | -1) => Token,
  tag: string,
  useGroup1: boolean,
): Token[] | null {
  re.lastIndex = 0;
  let m = re.exec(content);
  if (!m) return null;
  const out: Token[] = [];
  let last = 0;
  const pushText = (s: string) => {
    const t = new TokenCtor('text', '', 0);
    t.content = s;
    out.push(t);
  };
  while (m) {
    if (m.index > last) pushText(content.slice(last, m.index));
    out.push(new TokenCtor(`${tag}_open`, tag, 1));
    pushText(useGroup1 ? m[1] : m[0]);
    out.push(new TokenCtor(`${tag}_close`, tag, -1));
    last = m.index + m[0].length;
    m = re.exec(content);
  }
  if (last < content.length) pushText(content.slice(last));
  return out;
}

function wrapQuotesInHtmlBlock(raw: string): string {
  if (!QUOTE_HINT_RE.test(raw) || /^\s*<(?:style|script|pre|code)\b/i.test(raw)) return raw;
  let skip = 0;
  return raw.replace(/(<[^>]+>)|([^<]+)/g, (_w, tag?: string, txt?: string) => {
    if (tag !== undefined) {
      if (SKIP_CLOSE_RE.test(tag)) skip = Math.max(0, skip - 1);
      else if (SKIP_OPEN_RE.test(tag) && !tag.endsWith('/>')) skip++;
      return tag;
    }
    if (!txt || skip > 0 || !QUOTE_HINT_RE.test(txt)) return txt ?? '';
    return txt.replace(QUOTE_RE, '<q>$1</q>');
  });
}

function installStMarkdownPlugin(instance: MarkdownItInstance): void {
  // 1) Showdown 图片尺寸: ![alt](url =200x100) / =200x* / =*x100
  instance.inline.ruler.before('image', 'st_image_dims', (state, silent) => {
    const start = state.pos;
    if (state.src.charCodeAt(start) !== 0x21 || state.src.charCodeAt(start + 1) !== 0x5b) return false;
    const labelEnd = state.md.helpers.parseLinkLabel(state, start + 1);
    if (labelEnd < 0 || state.src.charCodeAt(labelEnd + 1) !== 0x28) return false;
    let depth = 1;
    let q: string | null = null;
    let close = -1;
    for (let i = labelEnd + 2; i < state.posMax; i++) {
      const ch = state.src[i];
      if (ch === '\\') { i++; continue; }
      if (q) { if (ch === q) q = null; continue; }
      if (ch === '"' || ch === "'") q = ch;
      else if (ch === '(') depth++;
      else if (ch === ')' && --depth === 0) { close = i; break; }
    }
    if (close < 0) return false;
    const raw = state.src.slice(labelEnd + 2, close);
    const dm = IMG_DIM_RE.exec(raw);
    if (!dm || (!dm[1] && !dm[2])) return false;
    const rest = (raw.slice(0, dm.index) + raw.slice(dm.index + dm[0].length)).trim();
    const dest = rest ? state.md.helpers.parseLinkDestination(rest, 0, rest.length) : null;
    if (!dest?.ok) return false;
    let title = '';
    const tail = rest.slice(dest.pos).trim();
    if (tail) {
      const pt = state.md.helpers.parseLinkTitle(tail, 0, tail.length);
      if (!pt.ok || pt.pos !== tail.length) return false;
      title = pt.str;
    }
    const href = state.md.normalizeLink(dest.str);
    if (!state.md.validateLink(href)) return false;
    if (!silent) {
      const tok = state.push('image', 'img', 0);
      tok.attrs = [['src', href], ['alt', '']];
      if (title) tok.attrSet('title', title);
      if (dm[1] && dm[1] !== '*') tok.attrSet('width', dm[1]);
      if (dm[2] && dm[2] !== '*') tok.attrSet('height', dm[2]);
      tok.children = [];
      state.md.inline.parse(state.src.slice(start + 2, labelEnd), state.md, state.env, tok.children);
    }
    state.pos = close + 1;
    return true;
  });

  // 2) __underline__ → <u> & 正文对话引号 → <q>
  instance.core.ruler.after('inline', 'st_markdown_fidelity', (state) => {
    const T = state.Token;
    for (const block of state.tokens) {
      if (block.type === 'html_block') {
        block.content = wrapQuotesInHtmlBlock(block.content);
        continue;
      }
      if (block.type !== 'inline' || !block.children?.length) continue;
      let skip = 0;
      const next: Token[] = [];
      for (const tok of block.children) {
        if (tok.type === 'html_inline') {
          if (SKIP_CLOSE_RE.test(tok.content)) skip = Math.max(0, skip - 1);
          else if (SKIP_OPEN_RE.test(tok.content) && !tok.content.endsWith('/>')) skip++;
          next.push(tok);
          continue;
        }
        if ((tok.type === 'strong_open' || tok.type === 'strong_close') && tok.markup === '__') {
          tok.tag = 'u';
          next.push(tok);
          continue;
        }
        if (tok.type !== 'text' || skip > 0) { next.push(tok); continue; }
        const subs = tok.content.includes('__')
          ? (splitTextTokens(tok.content, CJK_UL_RE, T, 'u', true) ?? [tok])
          : [tok];
        for (const sub of subs) {
          const q = sub.type === 'text' && QUOTE_HINT_RE.test(sub.content)
            ? splitTextTokens(sub.content, QUOTE_RE, T, 'q', false)
            : null;
          if (q) next.push(...q);
          else next.push(sub);
        }
      }
      block.children = next;
    }
  });
}

let md: MarkdownItInstance | null = null;
let mdHtml: MarkdownItInstance | null = null;
let mdUser: MarkdownItInstance | null = null;
const mdExtensions: Array<(md: MarkdownItInstance) => void> = [];

export function registerMarkdownExtension(ext: (md: MarkdownItInstance) => void): void {
  mdExtensions.push(ext);
  md = mdHtml = mdUser = null;
}

function createMd(opts: { html: boolean; linkify: boolean }): MarkdownItInstance {
  const instance = new MarkdownIt({ html: opts.html, linkify: opts.linkify, breaks: true, typographer: false });
  const defaultLink =
    instance.renderer.rules.link_open ??
    ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options));
  instance.renderer.rules.link_open = (tokens, idx, options, env, self) => {
    tokens[idx].attrSet('target', '_blank');
    tokens[idx].attrSet('rel', 'noopener noreferrer');
    return defaultLink(tokens, idx, options, env, self);
  };
  installStMarkdownPlugin(instance);
  for (const ext of mdExtensions) ext(instance);
  return instance;
}

function buildMdUser(): MarkdownItInstance {
  return createMd({ html: false, linkify: false });
}

const ensureMd = (): MarkdownItInstance => (md ??= createMd({ html: false, linkify: true }));
const ensureMdHtml = (): MarkdownItInstance => (mdHtml ??= createMd({ html: true, linkify: true }));

export function renderMarkdown(text: string): string {
  if (!text) return '';
  const cleaned = stripProtocolBlocks(text);
  return cleaned.trim() ? ensureMd().render(cleaned) : '';
}

/** 只识别独立的开篇分析清单。先确认两段完整、相邻且第二段带剧情和面板，避免误折正文、示例或流式半包。 */
export function leadingGameRecap(text: string): { raw: string; html: string } | null {
  if (!text.includes('</game>')) return null;
  const start = text.indexOf('<game>');
  if (start < 0) return null;
  const before = text.slice(0, start).trim();
  if (before && !isSingleThinkBlock(before)) return null;
  const end = text.indexOf('</game>', start);
  if (end < 0) return null;
  const raw = text.slice(start, end + 7);
  const next = text.slice(end + 7).trimStart();
  if (!next.startsWith('<game>') || next.includes('<game>', 6)) return null;
  const close = next.indexOf('</game>');
  if (close < 0 || !/^(?:\s*<StatusPlaceHolderImpl\s*\/?>)?\s*$/i.test(next.slice(close + 7))) return null;
  const story = next.slice(6, close);
  const options = story.indexOf('<options>');
  const endOptions = story.indexOf('</options>', options);
  const summary = story.indexOf('<summary>', endOptions);
  if (options < 0 || !story.slice(0, options).trim() || endOptions < 0 ||
      summary < 0 || !story.includes('</summary>', summary)) return null;

  const body = raw.slice(6, -7).trim();
  if (/[<>]|\x60{3}/.test(body)) return null;
  const heading = /^【([^\r\n】]{1,32})】[ \t]*\r?\n/.exec(body)?.[1];
  if (!heading || !/剧情.*(?:回顾|分析)/.test(heading)) return null;
  if ((body.match(/^[-*][ \t]+\*\*[^*\r\n]+\*\*/gm) ?? []).length < 2) return null;
  return {
    raw,
    html: `<details class="sv-think-fold sv-recap-fold"><summary>剧情回顾</summary>${renderMarkdown(body)}</details>`,
  };
}

/** 关闭 HTML 或延迟渲染时仍折叠思考。分段走 html:false，只有宿主提供的折叠容器是 HTML。 */
export function renderLightAssistantFolds(text: string): string | null {
  if (!text.includes('<')) return null;
  const blocks: string[] = [];
  const store = (html: string) => {
    blocks.push(html);
    return `\0${blocks.length - 1}\0`;
  };
  let source = text.replace(/\0/g, '\uFFFD');
  const recap = leadingGameRecap(source);
  source = extractFallbackThinkBlocks(source, store, renderMarkdown);
  if (recap) source = source.replace(recap.raw, () => store(recap.html));
  if (!blocks.length) return null;
  return source.split(/\0(\d+)\0/).map((part, i) => i % 2 ? blocks[Number(part)] : renderMarkdown(part)).join('');
}

export function renderInlineMarkdown(text: string): string {
  return text ? ensureMd().renderInline(text) : '';
}

export function renderMarkdownWithHtml(text: string): string {
  if (!text) return '';
  const cleaned = stripHtmlComments(stripProtocolBlocks(text));
  return cleaned.trim() ? ensureMdHtml().render(cleaned) : '';
}

export function stripMvuBlocks(text: string): string {
  return stripProtocolBlocks(text);
}

export function renderUserMarkdown(text: string): string {
  if (!text || !text.trim()) return '';
  if (!mdUser) mdUser = buildMdUser();
  return mdUser.render(text);
}

export function getMarkdownIt(): MarkdownItInstance {
  return ensureMd();
}
