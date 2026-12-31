// 只读取明确的图片字段或脚本中静态声明的头像常量，不运行脚本、不猜正文中的第一张图。
function image(value: unknown): string | undefined {
  if (typeof value !== 'string') return;
  const src = value.trim();
  if (/^data:image\/(?:png|jpe?g|gif|webp|avif);base64,[\da-z+/]+=*$/i.test(src)) return src;
  if (/^https:\/\/[^/\s@]+\/[^\s"'<>]+$/i.test(src)) return src;
  if (src.length <= 16 && /\p{Extended_Pictographic}/u.test(src)) return src;
}

export function scriptPanelIcon(...sources: unknown[]): string | undefined {
  for (const src of sources) {
    if (!src || typeof src !== 'object') continue;
    const obj = src as Record<string, unknown>;
    for (const key of ['avatar', 'avatar_url', 'avatarUrl', 'icon', 'icon_url', 'iconUrl', 'logo']) {
      const icon = image(obj[key]);
      if (icon) return icon;
    }
  }
}

export function declaredScriptIcon(code: string): string | undefined {
  const m = /\b\w*(?:avatar|icon|logo)(?:_?(?:url|src|image))?\s*[:=]\s*(['"])(https:\/\/[^"'\s]+|data:image\/[^"'\s]+)\1/i.exec(code);
  return image(m?.[2]);
}
