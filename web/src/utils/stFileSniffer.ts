// SillyTavern 独立资产文件嗅探纯函数（零 IO，供「文件拖拽导入」与单测共用）。
// 覆盖 7 类 ST 文件形状：角色卡(PNG/CHARX/JSON)、聊天记录(.jsonl 或改名 .json/.txt)、
// 世界书 JSON、独立正则 JSON（单条或数组）、快速回复 QR JSON(qrList)、Persona JSON。

export type StStandaloneAsset =
  | { kind: 'character_binary'; fileName: string; summary: string }
  | { kind: 'character_json'; fileName: string; name: string; summary: string }
  | { kind: 'chat_jsonl'; fileName: string; lineCount: number; charName: string; summary: string }
  | { kind: 'worldbook'; fileName: string; entryCount: number; summary: string }
  | { kind: 'regex_scripts'; fileName: string; items: Record<string, unknown>[]; summary: string }
  | { kind: 'quick_replies'; fileName: string; items: StQuickReplyDraft[]; summary: string }
  | { kind: 'personas'; fileName: string; count: number; raw: Record<string, unknown>; summary: string };

export interface StQuickReplyDraft {
  name: string;
  label: string;
  content: string;
  enabled: boolean;
  position: number;
  sort_order: number;
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return !!v && typeof v === 'object' && !Array.isArray(v);
}

function isRegexLike(v: unknown): boolean {
  if (!isRecord(v)) return false;
  return typeof v.findRegex === 'string' || typeof v.find_regex === 'string';
}

/** 根据文件名与扩展名优先识别二进制 ST 角色卡（PNG / CHARX） */
export function sniffStBinaryFile(fileName: string): StStandaloneAsset | null {
  const lower = fileName.toLowerCase();
  if (lower.endsWith('.png')) {
    return {
      kind: 'character_binary',
      fileName,
      summary: 'PNG 角色卡（支持 V2/V3；若提示无元数据，说明图片曾被社交软件或缩略图二次压缩，请换原图）',
    };
  }
  if (lower.endsWith('.charx')) {
    return {
      kind: 'character_binary',
      fileName,
      summary: 'CHARX 角色卡包（CCv3 ZIP 容器，自动解析角色与内嵌世界书）',
    };
  }
  return null;
}

/** 识别 ST `.jsonl` 聊天记录（兼容移动端把 `.jsonl` 改名为 `.json` / `.txt` 的场景） */
export function sniffStChatJsonl(text: string, fileName: string): StStandaloneAsset | null {
  const lines = text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  if (lines.length === 0) return null;
  // 多行 JSONL 或显式 .jsonl 后缀
  const looksMultiJsonl = lines.length >= 2 || /\.(?:jsonl|ndjson)$/i.test(fileName);
  if (!looksMultiJsonl) return null;
  try {
    const first = JSON.parse(lines[0]) as unknown;
    if (!isRecord(first)) return null;
    const isHeader =
      typeof first.user_name === 'string' ||
      typeof first.character_name === 'string' ||
      isRecord(first.chat_metadata);
    const isMsg = typeof first.mes === 'string' && typeof first.is_user === 'boolean';
    if (!isHeader && !isMsg) return null;
    const charName =
      typeof first.character_name === 'string'
        ? first.character_name.trim()
        : typeof first.name === 'string' && first.is_user === false
          ? first.name.trim()
          : '';
    const msgLines = isHeader ? Math.max(0, lines.length - 1) : lines.length;
    return {
      kind: 'chat_jsonl',
      fileName,
      lineCount: msgLines,
      charName,
      summary: `SillyTavern 聊天记录（约 ${msgLines} 条消息${charName ? `，角色：${charName}` : ''}；保留 swipes 与 metadata）`,
    };
  } catch {
    return null;
  }
}

/** 识别解析后的 JSON 对象/数组是否为独立 ST 资产（在 Kedai bundle 之后兜底判定） */
export function sniffStJsonAsset(data: unknown, fileName: string): StStandaloneAsset | null {
  // 1. 裸数组：ST 独立正则数组（与技能数组消歧：必须含 findRegex / find_regex）
  if (Array.isArray(data) && data.length > 0 && data.every(isRegexLike)) {
    return {
      kind: 'regex_scripts',
      fileName,
      items: data.filter(isRecord),
      summary: `SillyTavern 独立正则脚本（${data.length} 条；自动兼容 camelCase 字段）`,
    };
  }

  if (!isRecord(data)) return null;

  // 2. 单条 ST 独立正则对象
  if (isRegexLike(data)) {
    return {
      kind: 'regex_scripts',
      fileName,
      items: [data],
      summary: `SillyTavern 单条正则脚本「${String(data.scriptName ?? data.script_name ?? '未命名')}」`,
    };
  }

  // 3. ST QuickReplies v2（含 qrList 数组）
  if (Array.isArray(data.qrList)) {
    const items: StQuickReplyDraft[] = [];
    data.qrList.forEach((raw, idx) => {
      if (!isRecord(raw)) return;
      const content = String(raw.message ?? raw.content ?? '').trim();
      const label = String(raw.label ?? '').trim();
      const name = String(raw.title ?? raw.name ?? label).trim();
      if (!name && !content) return;
      items.push({
        name: name || `快捷词 ${idx + 1}`,
        label,
        content,
        enabled: raw.enabled !== undefined ? Boolean(raw.enabled) : !raw.isHidden && !raw.disabled,
        position: typeof raw.position === 'number' && Number.isInteger(raw.position) && raw.position >= 0 && raw.position <= 4 ? raw.position : 0,
        sort_order: idx + 1,
      });
    });
    if (items.length > 0) {
      return {
        kind: 'quick_replies',
        fileName,
        items,
        summary: `SillyTavern 快速回复包（${items.length} 条快捷回复）`,
      };
    }
  }

  // 4. ST Persona JSON（`personas_*.json` 或 `settings.json` 中的 `power_user`）
  const pu = isRecord(data.power_user) ? data.power_user : data;
  if (isRecord(pu.personas) || isRecord(pu.persona_descriptions)) {
    const personasMap = isRecord(pu.personas) ? pu.personas : {};
    const descMap = isRecord(pu.persona_descriptions) ? pu.persona_descriptions : {};
    const keys = new Set([...Object.keys(personasMap), ...Object.keys(descMap)]);
    let validCount = 0;
    for (const k of keys) {
      const n = typeof personasMap[k] === 'string' ? (personasMap[k] as string).trim() : '';
      const dObj = isRecord(descMap[k]) ? descMap[k] : null;
      const d = dObj && typeof dObj.description === 'string' ? dObj.description.trim() : '';
      if (n || d) validCount += 1;
    }
    if (validCount > 0) {
      return {
        kind: 'personas',
        fileName,
        count: validCount,
        raw: data,
        summary: `SillyTavern 人设面具（${validCount} 张有效面具，自动忽略幽灵空键）`,
      };
    }
  }

  // 5. ST 世界书 JSON（含 entries 对象或数组，且不是 Kedai bundle）
  if (isRecord(data.entries) || Array.isArray(data.entries)) {
    const entryCount = Array.isArray(data.entries)
      ? data.entries.length
      : Object.keys(data.entries).length;
    return {
      kind: 'worldbook',
      fileName,
      entryCount,
      summary: `SillyTavern 世界书（${entryCount} 条设定条目）`,
    };
  }

  // 6. ST 角色卡 JSON（V2/V3 spec 或具备 first_mes + description）
  const cardData = isRecord(data.data) ? data.data : data;
  const spec = typeof data.spec === 'string' ? data.spec : '';
  if (
    spec.startsWith('chara_card_') ||
    (typeof cardData.first_mes === 'string' && typeof cardData.description === 'string')
  ) {
    const name = String(cardData.name ?? data.name ?? fileName.replace(/\.json$/i, '')).trim();
    return {
      kind: 'character_json',
      fileName,
      name: name || '未命名角色',
      summary: `SillyTavern 角色卡 JSON「${name || '未命名角色'}」`,
    };
  }

  return null;
}
