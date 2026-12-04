// 社区 3 大内联生图标签前端解析/隐藏工具 + /img 斜杠命令解析器（纯 L1 零依赖）。
// 与后端 server-rs/src/services/image_gen/tags.rs 保持完全一致的语法契约。
export interface InlineImageTagMatch {
  kind: 'images' | 'starlight' | 'illust' | 'custom';
  raw: string;
  description: string;
  tags: string;
  negative: string;
}

export interface TagRuleFlags {
  parse_images_tag: boolean;
  parse_starlight_tag: boolean;
  parse_illust_tag: boolean;
  custom_regex?: string;
}

const DEFAULT_FLAGS: TagRuleFlags = {
  parse_images_tag: true,
  parse_starlight_tag: true,
  parse_illust_tag: true,
};

const RE_IMAGES = /<images>([\s\S]*?)<\/images>/gi;
const RE_STARLIGHT = /image###([\s\S]*?)###/gi;
const RE_ILLUST = /\[ILLUST\s*:\s*([^\]]+)\]/gi;

function splitPipe(body: string): [string, string] {
  const idx = body.indexOf('|');
  if (idx === -1) return [body.trim(), ''];
  return [body.slice(0, idx).trim(), body.slice(idx + 1).trim()];
}

/** 提取正文里所有命中的社区内联生图标签。 */
export function extractInlineImageTags(
  text: string,
  flags: TagRuleFlags = DEFAULT_FLAGS,
): InlineImageTagMatch[] {
  if (!text) return [];
  const hits: Array<{ pos: number; item: InlineImageTagMatch }> = [];

  if (flags.parse_images_tag) {
    RE_IMAGES.lastIndex = 0;
    let m: RegExpExecArray | null;
    while ((m = RE_IMAGES.exec(text)) !== null) {
      const inner = (m[1] || '').trim();
      if (!inner) continue;
      const [pos, neg] = splitPipe(inner);
      hits.push({
        pos: m.index,
        item: { kind: 'images', raw: m[0], description: pos, tags: pos, negative: neg },
      });
    }
  }

  if (flags.parse_starlight_tag) {
    RE_STARLIGHT.lastIndex = 0;
    let m: RegExpExecArray | null;
    while ((m = RE_STARLIGHT.exec(text)) !== null) {
      const inner = (m[1] || '').trim();
      if (!inner) continue;
      const [pos, neg] = splitPipe(inner);
      hits.push({
        pos: m.index,
        item: { kind: 'starlight', raw: m[0], description: pos, tags: pos, negative: neg },
      });
    }
  }

  if (flags.parse_illust_tag) {
    RE_ILLUST.lastIndex = 0;
    let m: RegExpExecArray | null;
    while ((m = RE_ILLUST.exec(text)) !== null) {
      const inner = (m[1] || '').trim();
      if (!inner) continue;
      const [desc, tags] = splitPipe(inner);
      hits.push({
        pos: m.index,
        item: { kind: 'illust', raw: m[0], description: desc, tags, negative: '' },
      });
    }
  }

  const custom = flags.custom_regex?.trim();
  if (custom) {
    try {
      const re = new RegExp(custom, 'gi');
      let m: RegExpExecArray | null;
      while ((m = re.exec(text)) !== null) {
        const inner = (m[1] || m[0] || '').trim();
        if (!inner) continue;
        hits.push({
          pos: m.index,
          item: { kind: 'custom', raw: m[0], description: inner, tags: inner, negative: '' },
        });
        if (m[0].length === 0) break;
      }
    } catch {
      // 用户填写中的不合法正则静默跳过
    }
  }

  hits.sort((a, b) => a.pos - b.pos);
  return hits.map((h) => h.item);
}

/** 渲染正文时隐藏原始生图标签，保持阅读界面纯粹洁净（不修改数据库原文）。 */
export function stripInlineImageTagsForDisplay(
  text: string,
  flags: TagRuleFlags = DEFAULT_FLAGS,
): string {
  if (!text) return '';
  let out = text;
  if (flags.parse_images_tag) out = out.replace(RE_IMAGES, '');
  if (flags.parse_starlight_tag) out = out.replace(RE_STARLIGHT, '');
  if (flags.parse_illust_tag) out = out.replace(RE_ILLUST, '');
  const custom = flags.custom_regex?.trim();
  if (custom) {
    try {
      out = out.replace(new RegExp(custom, 'gi'), '');
    } catch {
      // ignore invalid regex
    }
  }
  return out.replace(/\n{3,}/g, '\n\n').trim();
}

export interface ParsedImgSlashArgs {
  prompt: string;
  aspect?: string;
  negative?: string;
  profileId?: string;
}

/** 解析 `/img <提示词> [--aspect 2:3] [--neg ...] [--profile ...]` 命令。 */
export function parseImgSlashCommand(input: string): ParsedImgSlashArgs | null {
  const trimmed = input.trim();
  if (!/^\/img(?:\s|$)/i.test(trimmed)) return null;
  let body = trimmed.replace(/^\/img\s*/i, '').trim();
  if (!body) return { prompt: '' };

  let aspect: string | undefined;
  let negative: string | undefined;
  let profileId: string | undefined;

  body = body.replace(/--aspect\s+(\S+)/i, (_, v: string) => {
    aspect = v.trim();
    return '';
  });
  body = body.replace(/--profile\s+(\S+)/i, (_, v: string) => {
    profileId = v.trim();
    return '';
  });
  const negIdx = body.search(/--neg\s+/i);
  if (negIdx !== -1) {
    negative = body.slice(negIdx).replace(/^--neg\s+/i, '').trim();
    body = body.slice(0, negIdx);
  }
  return {
    prompt: body.trim(),
    aspect,
    negative,
    profileId,
  };
}

/** 把比例字符串（如 "2:3"）转成合法 CSS aspect-ratio（防零跳动骨架出错）。 */
export function cssAspectRatio(aspect?: string): string {
  if (!aspect) return '2 / 3';
  const m = /^(\d+)\s*:\s*(\d+)$/.exec(aspect.trim());
  if (!m) return '2 / 3';
  return `${m[1]} / ${m[2]}`;
}
