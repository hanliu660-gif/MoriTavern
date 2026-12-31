// 独立故事库可在入口页为会话提供地点和面具插画。普通库保持原有标题和头像。
interface Edition {
  places: Record<string, string>;
  portraits: Record<string, string>;
}

function readEdition(): Edition | undefined {
  const meta = typeof document !== 'undefined' && document.querySelector<HTMLMetaElement>('meta[name="mori-edition"]');
  if (!meta) return;
  try {
    return JSON.parse(meta.content) as Edition;
  } catch {
    return;
  }
}

export const edition = readEdition();
