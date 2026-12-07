// ST-Prompt-Template 展示层渲染条目提取工具：
// 从角色卡内嵌世界书（character_book）中识别启用的 [RENDER:BEFORE] / [RENDER:AFTER] 条目，
// 按 ST 契约仅在前端消息展示层由隔离沙箱（真实 V8 EJS）渲染，绝不送入 LLM 生成提示词。

export interface RenderTemplateEntry {
  id: number | string;
  comment: string;
  title: string;
  slot: 'before' | 'after';
  order: number;
  content: string;
}

export interface CharacterRenderTemplates {
  before: RenderTemplateEntry[];
  after: RenderTemplateEntry[];
  hash: string;
}

export const EMPTY_RENDER_TEMPLATES: CharacterRenderTemplates = {
  before: [],
  after: [],
  hash: '',
};

const RENDER_TAG_RE = /\[render\s*:\s*(before|after)\]/i;

/** 判断世界书条目 comment 是否为 [RENDER:BEFORE] 或 [RENDER:AFTER] */
export function parseRenderSlot(comment: string): 'before' | 'after' | null {
  const m = RENDER_TAG_RE.exec(String(comment ?? ''));
  if (!m) return null;
  return m[1].toLowerCase() === 'before' ? 'before' : 'after';
}

/** 从条目标题中剥离 [RENDER:BEFORE]/[RENDER:AFTER] 标签，用作面板显示标题 */
export function stripRenderTagTitle(comment: string, slot: 'before' | 'after'): string {
  const cleaned = String(comment ?? '').replace(RENDER_TAG_RE, '').trim();
  return cleaned || (slot === 'before' ? '前置状态界面' : '角色卡状态界面');
}

interface RawWorldEntryLike {
  id?: unknown;
  uid?: unknown;
  comment?: unknown;
  name?: unknown;
  content?: unknown;
  enabled?: unknown;
  disable?: unknown;
  order?: unknown;
  insertion_order?: unknown;
}

/** 从原始世界书条目数组/对象中提取启用的 [RENDER:BEFORE]/[RENDER:AFTER] 模板并按 order 升序排序 */
export function extractRenderTemplates(rawEntries: unknown): CharacterRenderTemplates {
  const list: RawWorldEntryLike[] = Array.isArray(rawEntries)
    ? (rawEntries as RawWorldEntryLike[])
    : rawEntries && typeof rawEntries === 'object'
      ? (Object.values(rawEntries as Record<string, unknown>) as RawWorldEntryLike[])
      : [];

  const before: RenderTemplateEntry[] = [];
  const after: RenderTemplateEntry[] = [];

  for (let i = 0; i < list.length; i += 1) {
    const e = list[i];
    if (!e || typeof e !== 'object') continue;
    const enabled = typeof e.enabled === 'boolean' ? e.enabled : e.disable !== true;
    if (!enabled) continue;
    const comment = typeof e.comment === 'string' && e.comment
      ? e.comment
      : (typeof e.name === 'string' ? e.name : '');
    const slot = parseRenderSlot(comment);
    if (!slot) continue;
    const content = typeof e.content === 'string' ? e.content : '';
    if (!content.trim()) continue;
    const rawOrder = typeof e.order === 'number'
      ? e.order
      : (typeof e.insertion_order === 'number' ? e.insertion_order : 100);
    const id = (typeof e.id === 'number' || typeof e.id === 'string')
      ? e.id
      : ((typeof e.uid === 'number' || typeof e.uid === 'string') ? e.uid : i);
    const item: RenderTemplateEntry = {
      id,
      comment,
      title: stripRenderTagTitle(comment, slot),
      slot,
      order: rawOrder,
      content,
    };
    if (slot === 'before') before.push(item);
    else after.push(item);
  }

  const byOrder = (a: RenderTemplateEntry, b: RenderTemplateEntry): number =>
    a.order - b.order || String(a.id).localeCompare(String(b.id));
  before.sort(byOrder);
  after.sort(byOrder);

  if (before.length === 0 && after.length === 0) return EMPTY_RENDER_TEMPLATES;

  const sig = [...before, ...after]
    .map((x) => `${x.slot}:${x.id}:${x.order}:${x.content.length}`)
    .join('|');
  return { before, after, hash: sig };
}
