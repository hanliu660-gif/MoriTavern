/** bundle 版本键(`kedai_import_bundle` 的值;后端 IMPORT_BUNDLE_VERSION 同一契约) */
export const IMPORT_BUNDLE_KEY = 'kedai_import_bundle';
export const IMPORT_BUNDLE_VERSION = 1;

export type InjectFileShape = 'st' | 'kedai' | 'unknown';

/** 优先识别酒馆预设。旧文件只提取其中独立保存的预设。 */
export function detectInjectFileShape(data: unknown): InjectFileShape {
  if (!data || typeof data !== 'object') return 'unknown';
  const d = data as Record<string, unknown>;
  if (Array.isArray(d.prompts)) return 'st';
  if (typeof d.mode === 'string' && d.simple !== undefined) return 'kedai';
  return 'unknown';
}

export type ImportSectionKey = 'preset_entries' | 'prompts' | 'regex_scripts';

export const SECTION_LABELS: Record<ImportSectionKey, string> = {
  preset_entries: '预设条目',
  prompts: '角色系统提示词',
  regex_scripts: '全局正则',
};

export type SectionOptionKind = 'preset' | 'regex';

export type PresetEntriesPayload = { format: 'st_preset'; fileName: string; text: string };

export interface PromptsPayload {
  system: string;
}

export type ImportSection =
  | { key: 'preset_entries'; label: string; summary: string; count: number; option: SectionOptionKind; payload: PresetEntriesPayload }
  | { key: 'prompts'; label: string; summary: string; count: number; option: null; payload: PromptsPayload }
  // 正则条目**宽进**:kedai snake_case 与酒馆 camelCase 都由后端 normalize_script 归一,
  // 故前端不替后端挑形状(只数条目),避免两套归一实现漂移。
  | { key: 'regex_scripts'; label: string; summary: string; count: number; option: SectionOptionKind; payload: Record<string, unknown>[] };

export interface SkippedSection {
  key: string;
  label: string;
  reason: string;
}

export interface ParsedBundle {
  /** 来源描述(预览头部;如「综合导出件 v1」「酒馆预设」) */
  source: string;
  sections: ImportSection[];
  skipped: SkippedSection[];
}

/** 段序契约(与后端 BundleSections 字段声明序一致;前端预览与执行都按此序) */
export const SECTION_KEYS: readonly ImportSectionKey[] = [
  'preset_entries',
  'prompts',
  'regex_scripts',
];

// ==================== 段内归一工具(纯函数,单测锁定) ====================

// 配置包 v1 中的 ST 文档按宿主内部结构保存。只还原原生字段，
// 不复制旧附加规则、当前激活 ID 或用户原有的全局设置。
function unpackPreset(raw: Record<string, unknown>): string | null {
  if (raw.format === 'st_preset' && typeof raw.text === 'string') return raw.text;
  const doc = raw.st_preset;
  if (!isObject(doc) || !Array.isArray(doc.prompts) || !doc.prompts.every(isObject)) return null;
  if (!Array.isArray(doc.prompt_order) || !doc.prompt_order.every(isObject)) return null;
  const prompts = doc.prompts.map(({ extra, ...item }) => ({
    ...(isObject(extra) ? extra : {}), ...item,
  }));
  const order = doc.prompt_order;
  return JSON.stringify({
    ...(isObject(doc.raw_extra) ? doc.raw_extra : {}),
    ...(isObject(doc.sampling) ? doc.sampling : {}),
    name: doc.name, prompts,
    prompt_order: order.some(entry => Array.isArray(entry.order))
      ? order : [{ character_id: 100001, order }],
  });
}

/** 正则条目的去重键:兼容 kedai snake_case 与酒馆 camelCase 两套键名(与后端宽进口径对称) */
export function regexDedupeKey(entry: unknown): string {
  const obj = entry && typeof entry === 'object' ? (entry as Record<string, unknown>) : {};
  const str = (v: unknown): string => (typeof v === 'string' ? v.trim() : '');
  const name = str(obj.script_name) || str(obj.scriptName);
  const find = str(obj.find_regex) || str(obj.findRegex);
  return `${name}\u0000${find}`;
}

/**
 * 正则**追加**合并:按 name+find_regex 去重(本机已有同键条目时不重复导入);
 * 返回 (合并后全量, 实际新增数)。替换策略走整体 PUT,不经本函数。
 * 入参取 `unknown`(本机库的 `RegexScript` 与文件里的任意键名形态都要能进来)。
 */
export function mergeRegexEntries(
  current: readonly unknown[],
  incoming: readonly unknown[],
): { merged: unknown[]; added: number } {
  const seen = new Set(current.map(regexDedupeKey));
  const merged = [...current];
  let added = 0;
  for (const entry of incoming) {
    const key = regexDedupeKey(entry);
    if (key !== '\u0000' && seen.has(key)) continue;
    seen.add(key);
    merged.push(entry);
    added += 1;
  }
  return { merged, added };
}

// ==================== 主入口:parseImportBundle ====================

function isObject(v: unknown): v is Record<string, unknown> {
  return !!v && typeof v === 'object' && !Array.isArray(v);
}

function parseBundleSections(
  sectionsObj: Record<string, unknown>,
): { sections: ImportSection[]; skipped: SkippedSection[] } {
  const sections: ImportSection[] = [];
  const skipped: SkippedSection[] = [];
  for (const key of SECTION_KEYS) {
    const raw = sectionsObj[key];
    if (raw === undefined) continue; // 缺省 = 该段不导入(不回退任何默认值)
    const parsed = parseBundleSection(key, raw);
    if (!parsed) {
      skipped.push({ key, label: SECTION_LABELS[key], reason: '段内容为空或形状不合法' });
      continue;
    }
    if ('error' in parsed) {
      skipped.push({ key, label: SECTION_LABELS[key], reason: parsed.error });
      continue;
    }
    if (parsed.entry.key !== key) {
      // 理论上不可达(各分支自洽);留断言防回归时静默错段
      throw new Error(`段 ${key} 解析结果错位:${parsed.entry.key}`);
    }
    sections.push(parsed.entry);
    skipped.push(...parsed.skipped);
  }
  // sections 内的未知段键:忽略并计入回执(前向兼容)
  for (const key of Object.keys(sectionsObj)) {
    if (!(SECTION_KEYS as string[]).includes(key)) {
      skipped.push({ key, label: key, reason: '未知段或不受支持的旧内容，已忽略' });
    }
  }
  return { sections, skipped };
}

/** 单段解析结果:成功给 entry;失败给 error(登记 skipped,不阻断其它段) */
type SectionParseResult =
  | { entry: ImportSection; skipped: SkippedSection[] }
  | { error: string };

/** 单段解析:null/error = 段整体视为空/不合法(登记 skipped,不阻断其它段) */
function parseBundleSection(key: ImportSectionKey, raw: unknown): SectionParseResult | null {
  const skipped: SkippedSection[] = [];
  switch (key) {
    case 'preset_entries': {
      if (!isObject(raw)) return null;
      const text = unpackPreset(raw);
      if (!text) return { error: '未找到酒馆预设，已跳过旧配置，保留当前设置。' };
      return {
        entry: {
          key, label: SECTION_LABELS[key], count: 1,
          summary: '酒馆预设文件', option: 'preset',
          payload: { format: 'st_preset', fileName: 'preset.json', text },
        },
        skipped,
      };
    }
    case 'prompts': {
      if (!isObject(raw)) return null;
      // 旧备份将酒馆提示词放在 system.roleplay，其他内容一律不带入当前设置。
      const system = isObject(raw.system) ? raw.system.roleplay : raw.system;
      if (typeof system !== 'string' || !system.trim()) return null;
      return {
        entry: {
          key, label: SECTION_LABELS[key], count: 1,
          summary: '替换当前角色系统提示词', option: null, payload: { system },
        },
        skipped,
      };
    }
    case 'regex_scripts': {
      const items = Array.isArray(raw) ? raw : null;
      if (!items || items.length === 0) return null;
      const scripts = items.filter(isObject) as Record<string, unknown>[];
      if (!scripts.length) return null;
      return {
        entry: {
          key,
          label: SECTION_LABELS[key],
          count: scripts.length,
          summary: `${scripts.length} 条正则(显示层正则;替换 / 追加可选)`,
          option: 'regex',
          payload: scripts,
        },
        skipped,
      };
    }
  }
}

/** 酒馆配置包、预设或注入配置，统一先预览再确认写入。 */
export function parseImportBundle(
  data: unknown,
  opts: { fileName?: string } = {},
): ParsedBundle {
  if (!isObject(data)) throw new Error('无法识别文件内容，请选择酒馆配置包或预设。');
  const obj = data as Record<string, unknown>;

  // 2. bundle v1
  if (obj[IMPORT_BUNDLE_KEY] !== undefined) {
    const v = obj[IMPORT_BUNDLE_KEY];
    if (typeof v !== 'number' || !Number.isInteger(v)) {
      throw new Error(`不是有效的综合导出件:${IMPORT_BUNDLE_KEY} 应为整数`);
    }
    if (v > IMPORT_BUNDLE_VERSION) {
      throw new Error(`文件由更新版本的 MoriTavern 导出(bundle v${v}),请升级后再导入`);
    }
    const sectionsObj = obj.sections;
    if (!isObject(sectionsObj)) {
      throw new Error('综合导出件缺少 sections 对象');
    }
    const { sections, skipped } = parseBundleSections(sectionsObj);
    return { source: `酒馆配置包 v${v}`, sections, skipped };
  }

  // 原文件交给预设库。全局复制是单独的可选操作。
  if (Array.isArray(obj.prompts)) {
    const prompts = obj.prompts;
    const sections: ImportSection[] = [];
    const skipped: SkippedSection[] = [];
    sections.push({
      key: 'preset_entries',
      label: SECTION_LABELS.preset_entries,
      count: prompts.length,
      summary: `预设（${prompts.length} 个条目，保留 12 个锚点）`,
      option: 'preset',
      payload: {
        format: 'st_preset',
        fileName: opts.fileName ?? 'preset.json',
        text: JSON.stringify(data),
      },
    });
    // ST 预设内嵌正则(优先 extensions.regex_scripts,兜底顶层 regex_scripts;非空才成段)
    const ext = isObject((data as Record<string, unknown>).extensions)
      ? ((data as Record<string, unknown>).extensions as Record<string, unknown>)
      : {};
    const rawRegex = Array.isArray(ext.regex_scripts)
      ? ext.regex_scripts
      : Array.isArray(obj.regex_scripts)
        ? obj.regex_scripts
        : [];
    const stRegex = rawRegex.filter(isObject) as Record<string, unknown>[];
    if (stRegex.length > 0) {
      sections.push({
        key: 'regex_scripts',
        label: SECTION_LABELS.regex_scripts,
        count: stRegex.length,
        summary: `预设内嵌正则 ${stRegex.length} 条。勾选后另存到全局库，取消勾选时仍随预设启停。`,
        option: 'regex',
        payload: stRegex,
      });
    }
    return { source: '酒馆预设(原文件)', sections, skipped };
  }

  if (detectInjectFileShape(obj) === 'kedai') {
    return { source: '旧版配置包', ...parseBundleSections({ preset_entries: obj }) };
  }

  throw new Error(
    '无法识别此 JSON 文件。请检查文件类型和内容。',
  );
}
