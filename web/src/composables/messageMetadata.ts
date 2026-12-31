import type { UiMessage } from '../sseReducer';

/** 消息显示文本:优先服务端宏展开后的 content_display,缺省回退原文 */
export function displayText(m: { content: string; content_display?: string }): string {
  return m.content_display ?? m.content;
}

/** 用户消息附带的图像引用(extra.image_refs = [{id,name,mime}]) */
export function messageImages(m: UiMessage): Array<{ id: string; name: string }> {
  const refs = m.extra?.image_refs;
  if (!Array.isArray(refs)) return [];
  const out: Array<{ id: string; name: string }> = [];
  for (const r of refs) {
    if (typeof r === 'object' && r !== null) {
      const obj = r as Record<string, unknown>;
      if (typeof obj.id === 'string' && obj.id) {
        out.push({ id: obj.id, name: typeof obj.name === 'string' ? obj.name : '' });
      }
    }
  }
  return out;
}

/** 消息状态栏文本(两步生成落库 extra.status_bar;无则 null) */
export function statusBar(m: { extra?: Record<string, unknown> }): string | null {
  const bar = m.extra?.status_bar;
  return typeof bar === 'string' && bar.trim() ? bar : null;
}

/** 该消息是否被 max_tokens 截断 */
export function truncated(m: { extra?: Record<string, unknown> }): boolean {
  return m.extra?.truncated === true;
}

/** 该消息是否为中断保留的部分产出 */
export function interrupted(m: { extra?: Record<string, unknown> }): boolean {
  return m.extra?.interrupted === true;
}

/** 当前 swipe 版本序号(1-based;无多版本返回 0) */
export function swipePosition(m: { extra?: Record<string, unknown> }): number {
  const idx = m.extra?.swipe_id;
  return typeof idx === 'number' && Number.isInteger(idx) ? idx + 1 : 0;
}

/** swipe 版本总数(无多版本返回 0) */
export function swipeTotal(m: { extra?: Record<string, unknown> }): number {
  const arr = m.extra?.swipes;
  return Array.isArray(arr) ? arr.length : 0;
}
