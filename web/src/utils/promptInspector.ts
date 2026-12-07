// 请求透视镜（Prompt Inspector）纯逻辑工具：消息树归类、Token 汇总与脱敏 Payload 导出。
// 零敏感字段原则：导出 JSON 绝不包含 API Key、Bearer Token 或任何密钥片段。

export interface InspectorBlock {
  index: number;
  role: string;
  sourceName: string;
  sourceId: string;
  kind: string;
  depth?: number | null;
  content: string;
  tokens?: number;
}

export interface InspectorSummary {
  totalBlocks: number;
  totalChars: number;
  totalTokens: number;
  byRole: Record<string, number>;
  worldbookHits: InspectorBlock[];
}

const SECRET_KEY_RE = /(api[_-]?key|authorization|token|secret|password|cookie)/i;
const SECRET_VALUE_RE = /\b(sk-[a-zA-Z0-9_-]{8,}|AIza[0-9A-Za-z_-]{16,}|Bearer\s+[A-Za-z0-9._-]{8,})\b/g;

function redactUnknown(value: unknown): unknown {
  if (typeof value === 'string') {
    return value.replace(SECRET_VALUE_RE, '[REDACTED]');
  }
  if (Array.isArray(value)) {
    return value.map((item) => redactUnknown(item));
  }
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
      out[k] = SECRET_KEY_RE.test(k) ? '[REDACTED]' : redactUnknown(v);
    }
    return out;
  }
  return value;
}

/** 递归脱敏：清空疑似密钥字段，同时替换文本中偶然出现的 sk-/AIza/Bearer 片段。 */
export function redactSecrets<T>(value: T): T {
  return redactUnknown(value) as T;
}

/** 根据 kind / sourceName 判定是否属于世界书命中条目 */
export function isWorldbookBlock(block: InspectorBlock): boolean {
  const k = (block.kind || '').toLowerCase();
  const s = (block.sourceName || '').toLowerCase();
  return (
    k.includes('world')
    || k.includes('lore')
    || k.includes('wb')
    || s.includes('世界书')
    || s.includes('worldbook')
    || s.includes('world info')
    || s.includes('lorebook')
  );
}

/** 汇总块数、字符数、估算 Token 与世界书命中列表 */
export function summarizeInspectorBlocks(blocks: InspectorBlock[]): InspectorSummary {
  const byRole: Record<string, number> = {};
  let totalChars = 0;
  let totalTokens = 0;
  const worldbookHits: InspectorBlock[] = [];

  for (const b of blocks) {
    const role = b.role || 'system';
    byRole[role] = (byRole[role] ?? 0) + 1;
    totalChars += (b.content ?? '').length;
    totalTokens += typeof b.tokens === 'number' && Number.isFinite(b.tokens) ? b.tokens : 0;
    if (isWorldbookBlock(b)) {
      worldbookHits.push(b);
    }
  }

  return {
    totalBlocks: blocks.length,
    totalChars,
    totalTokens,
    byRole,
    worldbookHits,
  };
}

/** 构造可供社区排障/调预设分享的脱敏请求快照 */
export function buildRedactedPayload(opts: {
  mode: string;
  presetName?: string;
  model?: string;
  characterName?: string;
  blocks: InspectorBlock[];
  mvuVars?: Record<string, unknown> | null;
}): Record<string, unknown> {
  const summary = summarizeInspectorBlocks(opts.blocks);
  return redactSecrets({
    inspector_version: 1,
    app: 'MoriTavern',
    mode: opts.mode,
    preset_name: opts.presetName || null,
    model: opts.model || null,
    character: opts.characterName || null,
    summary: {
      total_blocks: summary.totalBlocks,
      total_chars: summary.totalChars,
      total_tokens: summary.totalTokens,
      by_role: summary.byRole,
      worldbook_hit_count: summary.worldbookHits.length,
    },
    messages: opts.blocks.map((b) => ({
      index: b.index,
      role: b.role,
      source: b.sourceName || b.sourceId || b.kind,
      kind: b.kind,
      depth: b.depth ?? null,
      tokens: b.tokens ?? null,
      content: b.content,
    })),
    mvu_vars: opts.mvuVars ?? null,
  });
}
