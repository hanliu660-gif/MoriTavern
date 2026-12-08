// htmlSanitizeRules.ts — 统一 HTML 白名单配置与消息/可见 HTML 清洗器（从 render.ts 抽出以控文件体积与去重）。
import sanitizeHtml from 'sanitize-html';
import {
  applyKeyframeRename,
  sanitizeScopedCss,
  sanitizeStyleAttribute,
  scopeCss,
  stripStyleCloseTags,
} from '../cssSanitize';
import { stableFrameNonce } from '../inlineCardRegistry';
import { stripDisplayNoneElements } from './htmlCompat';

const w = (s: string): string[] => s.split(' ');

const SVG_ATTRS = w(
  'fill stroke stroke-width stroke-linecap stroke-linejoin stroke-dasharray stroke-dashoffset opacity fill-opacity stroke-opacity transform',
);
const COMMON_HTML_TAGS = w(
  'div span p br hr strong em b i u s small sub sup del ins mark cite q time abbr kbd samp var ' +
  'h1 h2 h3 h4 h5 h6 ul ol li dl dt dd blockquote code pre ' +
  'table caption colgroup col thead tbody tfoot tr th td details summary a img ' +
  'audio video source progress meter canvas center font ruby rt rp',
);
const VISIBLE_EXTRA_TAGS = w(
  'button form label input select option optgroup textarea fieldset legend ' +
  'main section article nav header footer aside figure figcaption ' +
  'svg g path circle ellipse rect line polyline polygon defs linearGradient radialGradient lineargradient radialgradient stop symbol use title',
);

const ALIGN = w('align');
const COL_ATTRS = w('span width align valign');
const CELL_ATTRS = w('colspan rowspan scope width height align valign');
const MEDIA_SCHEMES = w('https data blob');
const COMMON_TAG_ATTRS: Record<string, string[]> = {
  div: w('width height align'),
  table: w('width height border cellpadding cellspacing align'),
  caption: ALIGN,
  colgroup: COL_ATTRS,
  col: COL_ATTRS,
  thead: ALIGN,
  tbody: ALIGN,
  tfoot: ALIGN,
  tr: ALIGN,
  th: CELL_ATTRS,
  td: CELL_ATTRS,
  a: w('href target rel'),
  img: w('src alt width height'),
  details: w('open'),
  audio: w('controls src loop muted preload autoplay'),
  video: w('controls src poster width height loop muted preload playsinline'),
  source: w('src type media'),
  progress: w('value max'),
  meter: w('value min max low high optimum'),
  canvas: w('width height'),
  font: w('color face size'),
};

const COMMON_EMPTY_ATTRS = ['hidden'];
const COMMON_SCHEME_ATTRS = w('href src cite poster');
const COMMON_SCHEMES_BY_TAG: Record<string, string[]> = {
  a: ['https'],
  img: w('data https http'),
  audio: MEDIA_SCHEMES,
  video: MEDIA_SCHEMES,
  source: MEDIA_SCHEMES,
};

export function cleanStyleAttrib(attribs: sanitizeHtml.Attributes): sanitizeHtml.Attributes {
  if (typeof attribs.style !== 'string') return attribs;
  const clean = sanitizeStyleAttribute(attribs.style);
  const next = { ...attribs };
  if (clean) next.style = clean;
  else delete next.style;
  return next;
}

function cleanMessageAttribs(attribs: sanitizeHtml.Attributes): sanitizeHtml.Attributes {
  const next = cleanStyleAttrib(attribs);
  let copied = next !== attribs ? next : null;
  for (const key of Object.keys(next)) {
    const low = key.toLowerCase();
    if (low === 'srcdoc' || low.startsWith('on') || low.startsWith('data-kd-')) {
      if (!copied) copied = { ...next };
      delete copied[key];
    }
  }
  return copied ?? next;
}

function restoreSvgAttrs(
  attribs: sanitizeHtml.Attributes,
  renames: Record<string, string>,
): sanitizeHtml.Attributes {
  const next = { ...cleanStyleAttrib(attribs) };
  for (const [lower, camel] of Object.entries(renames)) {
    if (lower in next && !(camel in next)) {
      next[camel] = next[lower];
      delete next[lower];
    }
  }
  return next;
}

type ExtendedSanitizeOptions = NonNullable<Parameters<typeof sanitizeHtml>[1]> & {
  allowedEmptyAttributes: string[];
};

const GRADIENT_ATTRS = w(
  'x1 y1 x2 y2 cx cy r fx fy gradientUnits gradientunits gradientTransform gradienttransform spreadMethod spreadmethod',
);
const VIEWBOX_ATTRS = w('viewBox viewbox preserveAspectRatio preserveaspectratio width height');
const SVG_BOX_RENAMES = { viewbox: 'viewBox', preserveaspectratio: 'preserveAspectRatio' };
const GRAD_RENAMES = {
  gradientunits: 'gradientUnits',
  gradienttransform: 'gradientTransform',
  spreadmethod: 'spreadMethod',
};

const VISIBLE_OPTIONS: ExtendedSanitizeOptions = {
  allowedTags: [...COMMON_HTML_TAGS, ...VISIBLE_EXTRA_TAGS],
  allowedAttributes: {
    '*': w('class title aria-label aria-hidden role data-* id style hidden'),
    ...COMMON_TAG_ATTRS,
    button: w('type disabled value name'),
    form: w('action method'),
    label: ['for'],
    input: w('type name value placeholder checked disabled min max maxlength size'),
    select: w('name multiple disabled size'),
    option: w('value selected disabled'),
    optgroup: w('label disabled'),
    textarea: w('name rows cols placeholder disabled maxlength'),
    fieldset: ['disabled'],
    svg: [...SVG_ATTRS, ...VIEWBOX_ATTRS, 'xmlns', 'x', 'y'],
    g: SVG_ATTRS,
    path: [...SVG_ATTRS, 'd', 'fill-rule', 'clip-rule'],
    circle: [...SVG_ATTRS, 'cx', 'cy', 'r'],
    ellipse: [...SVG_ATTRS, 'cx', 'cy', 'rx', 'ry'],
    rect: [...SVG_ATTRS, 'x', 'y', 'rx', 'ry', 'width', 'height'],
    line: [...SVG_ATTRS, 'x1', 'y1', 'x2', 'y2'],
    polyline: [...SVG_ATTRS, 'points'],
    polygon: [...SVG_ATTRS, 'points', 'fill-rule'],
    linearGradient: GRADIENT_ATTRS,
    lineargradient: GRADIENT_ATTRS,
    radialGradient: GRADIENT_ATTRS,
    radialgradient: GRADIENT_ATTRS,
    stop: w('offset stop-color stop-opacity'),
    symbol: VIEWBOX_ATTRS,
    use: [...SVG_ATTRS, 'href', 'x', 'y', 'width', 'height'],
  },
  allowedSchemes: ['data', 'https'],
  allowedEmptyAttributes: COMMON_EMPTY_ATTRS,
  allowedSchemesAppliedToAttributes: COMMON_SCHEME_ATTRS,
  allowedSchemesByTag: COMMON_SCHEMES_BY_TAG,
  allowProtocolRelative: false,
  transformTags: {
    '*': (tagName, attribs) => ({ tagName, attribs: cleanStyleAttrib(attribs) }),
    a: (_tagName, attribs) => ({
      tagName: 'a',
      attribs: { ...cleanStyleAttrib(attribs), target: '_blank', rel: 'noopener noreferrer' },
    }),
    svg: (_tagName, attribs) => ({ tagName: 'svg', attribs: restoreSvgAttrs(attribs, SVG_BOX_RENAMES) }),
    symbol: (_tagName, attribs) => ({ tagName: 'symbol', attribs: restoreSvgAttrs(attribs, SVG_BOX_RENAMES) }),
    lineargradient: (_tagName, attribs) => ({ tagName: 'linearGradient', attribs: restoreSvgAttrs(attribs, GRAD_RENAMES) }),
    radialgradient: (_tagName, attribs) => ({ tagName: 'radialGradient', attribs: restoreSvgAttrs(attribs, GRAD_RENAMES) }),
    use: (_tagName, attribs) => {
      const next = { ...cleanStyleAttrib(attribs) };
      const rawHref = (next.href ?? next['xlink:href'] ?? '').trim();
      delete next['xlink:href'];
      if (/^#[\w-]+$/.test(rawHref)) next.href = rawHref;
      else delete next.href;
      return { tagName: 'use', attribs: next };
    },
  },
  disallowedTagsMode: 'discard',
};

const MESSAGE_OPTIONS: ExtendedSanitizeOptions = {
  allowedTags: COMMON_HTML_TAGS,
  allowedAttributes: {
    '*': w('class id style title aria-label aria-hidden role hidden'),
    ...COMMON_TAG_ATTRS,
  },
  allowedSchemes: ['https'],
  allowedEmptyAttributes: COMMON_EMPTY_ATTRS,
  allowedSchemesAppliedToAttributes: COMMON_SCHEME_ATTRS,
  allowedSchemesByTag: COMMON_SCHEMES_BY_TAG,
  allowProtocolRelative: false,
  transformTags: {
    '*': (tagName, attribs) => ({ tagName, attribs: cleanMessageAttribs(attribs) }),
    statusblock: () => ({ tagName: 'div', attribs: { class: 'sv-status-block' } }),
    a: (_tagName, attribs) => ({
      tagName: 'a',
      attribs: { ...cleanMessageAttribs(attribs), target: '_blank', rel: 'noopener noreferrer' },
    }),
  },
  disallowedTagsMode: 'discard',
};

export function sanitizeVisibleHtml(html: string): string {
  return sanitizeHtml(html, VISIBLE_OPTIONS);
}

export function sanitizeMessageHtml(html: string, scopeId?: string): string {
  const prepared = stripDisplayNoneElements(html).replace(/<(USER|user)>/g, '&lt;$1&gt;');
  const styles: string[] = [];
  const withoutStyles = prepared.replace(/<style\b[^>]*>([\s\S]*?)<\/style\s*>/gi, (_m, css: string) => {
    if (css.trim()) styles.push(css.trim());
    return '';
  });
  const body = sanitizeHtml(withoutStyles, MESSAGE_OPTIONS);
  if (styles.length === 0) return body;
  const sid = scopeId ? `k${scopeId.replace(/[^\w-]/g, '')}` : `km${stableFrameNonce(html)}`;
  let cssText = '';
  for (const css of styles) {
    const scoped = scopeCss(sanitizeScopedCss(css), sid);
    cssText += stripStyleCloseTags(applyKeyframeRename(scoped.css, scoped.keyframes)) + '\n';
  }
  cssText = stripStyleCloseTags(cssText).trim();
  return cssText ? `<div data-kd-scope="${sid}"><style>${cssText}</style>${body}</div>` : body;
}
