import { declaredScriptIcon, scriptPanelIcon } from './utils/scriptPanelIcon';

// cardScripts.ts — 角色卡内嵌酒馆助手「卡级脚本」收集器
//
// 卡级脚本与消息内嵌 regex 脚本不同:它随角色选中常驻运行(监听事件流、读写世界书),
// 数据存于 data_raw.extensions.tavern_helper。ST/酒馆助手导出时数组常被对象化为
// {"0":{"1":{"0":{type:"script",...}}}} 嵌套形态(舰娘卡实测如此),故收集器递归拉平
// 对象/数组,而非只认顶层数组(后端 read_tavern_helper 只认数组,会静默丢弃该形态)。

/** 卡级脚本声明的按钮项(酒馆助手 script.button.buttons) */
export interface CardScriptButton {
  name: string;
  visible: boolean;
  scriptName?: string;
  scriptId?: string;
}

/** 卡级脚本节点(酒馆助手 script 库条目) */
export interface CardScript {
  id: string;
  name: string;
  content: string;
  enabled: boolean;
  /** 脚本说明文案（供 getScriptInfo() 返回） */
  info?: string;
  icon?: string;
  /** 静态声明的脚本按钮(可选;未声明或 button.enabled===false 时省略) */
  buttons?: CardScriptButton[];
}

/** 判定节点是否像脚本:显式 type:'script',或 name+content 字符串对且带脚本特征键
 *  (enabled/disabled/id)——防 tavern_helper.variables 变量树里的同名键对被误判 */
function isScriptNode(v: unknown): v is Record<string, unknown> {
  if (!v || typeof v !== 'object' || Array.isArray(v)) return false;
  const o = v as Record<string, unknown>;
  if (o.type === 'script' && typeof o.content === 'string') return true;
  const hasScriptKeys = 'enabled' in o || 'disabled' in o || 'id' in o;
  return hasScriptKeys && typeof o.name === 'string' && typeof o.content === 'string' && o.content.length > 0;
}

/** 提取脚本节点静态声明的按钮列表(button.enabled !== false && Array.isArray(button.buttons)) */
function extractButtons(o: Record<string, unknown>, scriptName: string): CardScriptButton[] | undefined {
  const btn = o.button;
  if (!btn || typeof btn !== 'object' || Array.isArray(btn)) return undefined;
  const b = btn as { enabled?: unknown; buttons?: unknown };
  if (b.enabled === false || !Array.isArray(b.buttons)) return undefined;
  const out: CardScriptButton[] = [];
  for (const item of b.buttons) {
    if (!item || typeof item !== 'object') continue;
    const rec = item as { name?: unknown; visible?: unknown };
    const name = typeof rec.name === 'string' ? rec.name.trim() : '';
    if (!name) continue;
    out.push({ name, visible: rec.visible !== false, scriptName: scriptName || undefined });
  }
  return out.length > 0 ? out : undefined;
}

/** 递归拉平嵌套对象/数组(含 folder/script 树),按键序稳定输出(数字键按数值序,与数组序一致) */
function flatten(node: unknown, out: CardScript[], depth: number, parentEnabled = true): void {
  if (depth > 8 || node === null || node === undefined) return;
  if (typeof node === 'object' && !Array.isArray(node)) {
    const o = node as Record<string, unknown>;
    if (o.type === 'folder') {
      const folderOn = parentEnabled && o.enabled !== false && o.disabled !== true;
      flatten(o.scripts, out, depth + 1, folderOn);
      return;
    }
  }
  if (isScriptNode(node)) {
    const o = node as Record<string, unknown>;
    const id = typeof o.id === 'string' && o.id.trim() ? o.id : `cs-${out.length}`;
    const name = typeof o.name === 'string' ? o.name : '';
    const buttons = extractButtons(o, name);
    const script: CardScript = {
      id,
      name,
      content: String(o.content),
      enabled: parentEnabled && o.enabled !== false && (o as { disabled?: unknown }).disabled !== true,
    };
    if (typeof o.info === 'string' && o.info) script.info = o.info;
    const icon = scriptPanelIcon(o, o.data) ?? declaredScriptIcon(script.content);
    if (icon) script.icon = icon;
    if (buttons) script.buttons = buttons;
    out.push(script);
    return;
  }
  if (Array.isArray(node)) {
    for (const item of node) flatten(item, out, depth + 1, parentEnabled);
    return;
  }
  if (typeof node === 'object') {
    const entries = Object.entries(node as Record<string, unknown>);
    // 数字键按数值排序(对象化数组的键是 "0","1",...;Object.entries 对整数键已按升序,显式排防御)
    entries.sort(([a], [b]) => {
      const na = Number(a);
      const nb = Number(b);
      if (Number.isInteger(na) && Number.isInteger(nb)) return na - nb;
      return a < b ? -1 : a > b ? 1 : 0;
    });
    for (const [, v] of entries) flatten(v, out, depth + 1, parentEnabled);
  }
}

/** 去重收集脚本树中的全部脚本(按 id 保留首次出现) */
function dedupScripts(list: CardScript[]): CardScript[] {
  const seen = new Set<string>();
  const out: CardScript[] = [];
  for (const s of list) {
    if (seen.has(s.id)) continue;
    seen.add(s.id);
    out.push(s);
  }
  return out;
}

/** 将脚本树(含 folder/script)拉平为 CardScript[] */
export function flattenScriptTree(tree: unknown): CardScript[] {
  if (!tree) return [];
  const out: CardScript[] = [];
  flatten(tree, out, 0, true);
  return dedupScripts(out);
}

/** JSR v4.13.0 世界书绑定脚本条目固定 uid 与标记 comment */
export const WORLDBOOK_BINDING_UID = 1_000_001;
const WORLDBOOK_BINDING_COMMENT_RE = /(?:\[TavernHelper\]\s*Worldbook\s*Scripts|酒馆助手绑定数据)/i;

function isWorldbookBindingEntry(raw: Record<string, unknown>): boolean {
  const uid = Number(raw.uid ?? raw.id);
  if (uid === WORLDBOOK_BINDING_UID) return true;
  const comment = String(raw.comment ?? raw.name ?? '');
  if (WORLDBOOK_BINDING_COMMENT_RE.test(comment)) return true;
  const extra = raw.extra && typeof raw.extra === 'object' ? (raw.extra as Record<string, unknown>) : null;
  if (extra && ('tavern_helper' in extra || 'tavern_helper_scripts' in extra)) return true;
  return 'tavern_helper_scripts' in raw;
}

/**
 * 解析 JSR v4.13.0 世界书绑定脚本:
 * 识别 uid === 1000001 / comment `[TavernHelper] Worldbook Scripts` / `酒馆助手绑定数据（勿删）` /
 * `extra.tavern_helper.scripts` / 旧版 `tavern_helper_scripts`，拉平 folder/script 树并按 id 去重。
 */
export function worldbookBoundScriptsOf(entries: unknown): CardScript[] {
  if (!entries) return [];
  const rawSource =
    typeof entries === 'object' && !Array.isArray(entries) && 'entries' in (entries as Record<string, unknown>)
      ? (entries as Record<string, unknown>).entries
      : entries;
  const list: Record<string, unknown>[] = Array.isArray(rawSource)
    ? rawSource.filter((x): x is Record<string, unknown> => Boolean(x && typeof x === 'object'))
    : rawSource && typeof rawSource === 'object'
      ? Object.values(rawSource as Record<string, unknown>).filter((x): x is Record<string, unknown> =>
          Boolean(x && typeof x === 'object'),
        )
      : [];
  const binding = list
    .filter(isWorldbookBindingEntry)
    .sort((a, b) => (Number(a.uid ?? a.id) === WORLDBOOK_BINDING_UID ? 0 : 1) - (Number(b.uid ?? b.id) === WORLDBOOK_BINDING_UID ? 0 : 1));
  if (binding.length === 0) return [];

  const collected: CardScript[] = [];
  for (const e of binding) {
    const extra = e.extra && typeof e.extra === 'object' ? (e.extra as Record<string, unknown>) : null;
    const th = extra?.tavern_helper;
    const target =
      (th && typeof th === 'object' && 'scripts' in (th as Record<string, unknown>)
        ? (th as Record<string, unknown>).scripts
        : th) ??
      extra?.tavern_helper_scripts ??
      e.tavern_helper_scripts;
    if (target) {
      flatten(target, collected, 0, true);
      continue;
    }
    if (typeof e.content === 'string' && e.content.trim().startsWith('[') || (typeof e.content === 'string' && e.content.trim().startsWith('{'))) {
      try {
        const parsed = JSON.parse(e.content) as unknown;
        flatten(parsed, collected, 0, true);
      } catch {
        /* 普通说明文本(如 BINDING_ENTRY_CONTENT):忽略 */
      }
    }
  }
  return dedupScripts(collected);
}

/** 解析当前激活预设内嵌的 `extensions.tavern_helper.scripts` (兼容 StPresetDocument.raw_extra 包装) */
export function presetScriptsOf(preset: unknown): CardScript[] {
  if (!preset || typeof preset !== 'object') return [];
  const p = preset as Record<string, unknown>;
  const rawExtra = p.raw_extra && typeof p.raw_extra === 'object' ? (p.raw_extra as Record<string, unknown>) : null;
  const doc = p.document && typeof p.document === 'object' ? (p.document as Record<string, unknown>) : null;
  const docExtra = doc?.raw_extra && typeof doc.raw_extra === 'object' ? (doc.raw_extra as Record<string, unknown>) : null;
  const ext =
    (p.extensions as Record<string, unknown> | undefined) ??
    (rawExtra?.extensions as Record<string, unknown> | undefined) ??
    (doc?.extensions as Record<string, unknown> | undefined) ??
    (docExtra?.extensions as Record<string, unknown> | undefined);
  const th = ext?.tavern_helper ?? rawExtra?.tavern_helper ?? docExtra?.tavern_helper;
  if (!th || typeof th !== 'object') return [];
  const target = 'scripts' in (th as Record<string, unknown>) ? (th as Record<string, unknown>).scripts : th;
  const icon = scriptPanelIcon(th, ext, rawExtra, docExtra, p, doc);
  const scripts = flattenScriptTree(target);
  return icon ? scripts.map(s => s.icon ? s : { ...s, icon }) : scripts;
}

export const GLOBAL_TAVERN_SCRIPTS_KEY = 'kedai.global-tavern-scripts';

/** 读取用户安装的全局 tavern_helper 脚本(支持 localStorage 或直接传入已解析树) */
export function globalScriptsOf(source?: Storage | { getItem(key: string): string | null } | unknown): CardScript[] {
  try {
    if (Array.isArray(source)) return flattenScriptTree(source);
    const storage =
      source && typeof source === 'object' && typeof (source as { getItem?: unknown }).getItem === 'function'
        ? (source as { getItem(key: string): string | null })
        : typeof localStorage !== 'undefined'
          ? localStorage
          : null;
    if (!storage) return [];
    const raw = storage.getItem(GLOBAL_TAVERN_SCRIPTS_KEY);
    if (!raw) return [];
    return flattenScriptTree(JSON.parse(raw) as unknown);
  } catch {
    return [];
  }
}

/** 按 global → preset → worldbook-bound → character 顺序合并全部已启用非空脚本并按 id 去重 */
export function mergeEnabledCardScripts(...groups: ReadonlyArray<readonly CardScript[]>): CardScript[] {
  const seen = new Set<string>();
  const out: CardScript[] = [];
  for (const group of groups) {
    for (const s of group) {
      if (!s.enabled || !s.content.trim() || seen.has(s.id)) continue;
      seen.add(s.id);
      out.push(s);
    }
  }
  return out;
}

/**
 * 从角色卡 data_raw 收集卡级脚本(启用态优先由调用方过滤,这里全量返回)。
 * 兼容 V2 顶层 extensions 与 V3 data.extensions 两种布局。
 */
export function collectCardScripts(dataRaw: Record<string, unknown> | undefined | null): CardScript[] {
  if (!dataRaw || typeof dataRaw !== 'object') return [];
  const dataObj = dataRaw.data as Record<string, unknown> | undefined;
  const ext =
    (dataRaw.extensions as Record<string, unknown> | undefined) ??
    (dataObj?.extensions as Record<string, unknown> | undefined);
  const th = ext?.tavern_helper;
  if (!th || typeof th !== 'object') return [];
  const out: CardScript[] = [];
  flatten(th, out, 0);
  return out;
}

/** 卡级脚本内容指纹:并入授权哈希的 canonical 形态(字段裁剪与 RegexScript 同款) */
export function cardScriptCanonical(scripts: CardScript[]): Array<Record<string, unknown>> {
  return scripts.map((s) => ({
    kind: 'th-script',
    id: s.id,
    name: s.name,
    content: s.content,
    enabled: s.enabled,
  }));
}

/** 便捷:从角色详情(列表项无 data_raw,详情有)收集启用中的卡级脚本 */
export function enabledCardScriptsOf(detail: { data_raw?: unknown } | null | undefined): CardScript[] {
  const raw = detail?.data_raw as Record<string, unknown> | undefined;
  return collectCardScripts(raw).filter((s) => s.enabled && s.content.trim().length > 0);
}

/** 收集启用卡级脚本静态声明的可见按钮(按脚本和按钮名去重) */
export function visibleCardScriptButtonsOf(scripts: readonly CardScript[]): CardScriptButton[] {
  const seen = new Set<string>();
  const out: CardScriptButton[] = [];
  for (const s of scripts) {
    if (!s.enabled || !s.buttons) continue;
    for (const b of s.buttons) {
      const key = JSON.stringify([s.id, b.name]);
      if (!b.visible || seen.has(key)) continue;
      seen.add(key);
      out.push({ ...b, scriptId: s.id });
    }
  }
  return out;
}
