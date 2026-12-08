// sanitize.ts — 脚本注入 HTML 的白名单清洗配置(setter/append/游离元素落 DOM 共用)
import sanitizeHtml from 'sanitize-html';
import {
  applyKeyframeRename,
  sanitizeScopedCss,
  scopeCss,
  stripStyleCloseTags,
} from '../cssSanitize';
import { cleanStyleAttrib } from '../utils/htmlSanitizeRules';

const w = (s: string): string[] => s.split(' ');
const SCRIPT_HTML_WHITELIST: sanitizeHtml.IOptions = {
  allowedTags: w(
    'span b strong i em small br div p h1 h2 h3 h4 h5 h6 ul ol li dl dt dd ' +
    'table thead tbody tfoot tr th td img a button label select option optgroup input textarea details summary blockquote code pre hr',
  ),
  allowedAttributes: {
    '*': w('class aria-label style id data-* title role'),
    th: w('colspan rowspan scope'),
    td: w('colspan rowspan'),
    img: w('src alt width height'),
    a: w('href target rel'),
    input: w('type name value placeholder checked disabled min max maxlength size'),
    select: w('name multiple disabled size'),
    option: w('value selected disabled'),
    optgroup: w('label disabled'),
    textarea: w('name rows cols placeholder disabled maxlength'),
    label: ['for'],
  },
  allowedSchemes: ['https'],
  allowedSchemesByTag: { img: w('https data') },
  allowProtocolRelative: false,
  transformTags: {
    '*': (tagName, attribs) => ({ tagName, attribs: cleanStyleAttrib(attribs) }),
    a: (_tagName, attribs) => ({
      tagName: 'a',
      attribs: { ...cleanStyleAttrib(attribs), target: '_blank', rel: 'noopener noreferrer' },
    }),
  },
};

export function sanitizeScriptHtmlWithStyles(html: string, scopeId: string): string {
  const re = /<style\b[^>]*>([\s\S]*?)<\/style\s*>/gi;
  let out = '';
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(html)) !== null) {
    if (m.index > last) out += sanitizeHtml(html.slice(last, m.index), SCRIPT_HTML_WHITELIST);
    const scoped = scopeCss(sanitizeScopedCss(m[1]), scopeId);
    const css = stripStyleCloseTags(applyKeyframeRename(scoped.css, scoped.keyframes));
    if (css.trim()) out += `<style>${css}</style>`;
    last = m.index + m[0].length;
  }
  if (last < html.length) out += sanitizeHtml(html.slice(last), SCRIPT_HTML_WHITELIST);
  return out;
}

export { SCRIPT_HTML_WHITELIST };
