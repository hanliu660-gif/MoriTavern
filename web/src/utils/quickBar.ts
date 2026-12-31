// quickBar.ts — 可自定义快捷栏（Quick Bar / QR Bar）统一注册表与本地持久化（L1）。
//
// 职责：
// - 管理用户可开关、可排序、可显隐、可自由添加的快捷栏按钮配置（localStorage 按设备独立存储，不改动后端）；
// - 统一抽象 3 类按钮来源：
//     1. builtin    — 森屿酒馆内置高频面板/动作（小手机、世界书、记忆表、作者注、画廊、透视镜等）；
//     2. prompt     — 自定义常用语 / 斜杠命令（支持填入输入框或点击直发）；
//     3. runtime    — 酒馆脚本和已启用插件的运行时按钮。
// - 支持两种展示形态：
//     - 'always'      常驻单行横滑胶囊条（输入框正上方）
//     - 'collapsible' 折叠按需弹出（输入条旁小按钮一键展合，点完自动收起）
import { computed, ref, toRaw, type ComputedRef } from 'vue';

export const QUICK_BAR_STORAGE_KEY = 'mori.quick-bar.v1';
export const QUICK_BAR_OPEN_MANAGER_EVENT = 'kedai:open-quickbar-manager';

export type QuickBarDisplayMode = 'always' | 'collapsible';

export type BuiltinQuickBarActionId =
  | 'phoneSim'
  | 'worldBooks'
  | 'memory'
  | 'authorNote'
  | 'imageGallery'
  | 'imageGen'
  | 'attachFile'
  | 'scripts'
  | 'promptInspector'
  | 'quickReplies'
  | 'groupChat'
  | 'branchTree'
  | 'assets'
  | 'audio'
  | 'toggleTheme'
  | 'newSession'
  | 'settings';

export type QuickBarItemKind = 'builtin' | 'prompt';

export interface QuickBarItem {
  id: string;
  kind: QuickBarItemKind;
  label: string;
  icon?: string;
  visible: boolean;
  /** kind === 'builtin' 时指向 BUILTIN_QUICK_BAR_CATALOG 中的 id */
  builtinAction?: BuiltinQuickBarActionId;
  /** kind === 'prompt' 时的填入/发送内容（支持 /slash 命令） */
  payload?: string;
  /** kind === 'prompt' 时是否点击直接发送（false 则填入输入框） */
  autoSend?: boolean;
}

export interface QuickBarConfig {
  enabled: boolean;
  displayMode: QuickBarDisplayMode;
  includeCardScripts: boolean;
  items: QuickBarItem[];
}

export interface QuickBarRuntimeAction {
  id: string;
  label: string;
  icon?: string;
  title?: string;
  onClick: () => void;
}

export interface BuiltinQuickBarMeta {
  id: BuiltinQuickBarActionId;
  label: string;
  icon: string;
  description: string;
  requiresSession?: boolean;
}

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

/** 全部可钉入快捷栏的内置功能目录 */
export const BUILTIN_QUICK_BAR_CATALOG: readonly BuiltinQuickBarMeta[] = [
  { id: 'phoneSim', label: '剧情小手机', icon: '📱', description: '朋友圈 / 角色日记 / 小剧场', requiresSession: true },
  { id: 'worldBooks', label: '世界书', icon: '📖', description: '世界书词条与包含组' },
  { id: 'memory', label: '记忆与压缩', icon: '🧠', description: '记忆表格与会话总结' },
  { id: 'authorNote', label: '作者注', icon: '✍️', description: '当前会话深度注入', requiresSession: true },
  { id: 'imageGallery', label: '艺术画廊', icon: '🖼️', description: '查看配图与书页导出' },
  { id: 'imageGen', label: '生图工作台', icon: '🎨', description: '引擎 / 画风 / 角色 DNA' },
  { id: 'attachFile', label: '上传附件', icon: '📎', description: '选择图片或文本文件随消息发送' },
  { id: 'scripts', label: '脚本与正则', icon: '⚙️', description: '酒馆正则与 MVU 变量' },
  { id: 'promptInspector', label: '请求透视镜', icon: '🔍', description: '查看真实发往模型的消息树', requiresSession: true },
  { id: 'quickReplies', label: '快速回复', icon: '💬', description: '使用或编辑常用回复' },
  { id: 'groupChat', label: '多角色群聊', icon: '👥', description: '建群与点将策略' },
  { id: 'branchTree', label: '剧情分支树', icon: '🌿', description: '浏览与切换当前角色所有分支' },
  { id: 'assets', label: '扩展管理', icon: '🧩', description: '安装、配置和制作酒馆插件' },
  { id: 'audio', label: '音频播放器', icon: '🎵', description: '开关 BGM 与音效悬浮窗' },
  { id: 'toggleTheme', label: '切黑夜/浅色', icon: '🌓', description: '一键切换夜间与浅色模式' },
  { id: 'newSession', label: '新建会话', icon: '✨', description: '为当前角色开启新剧情线' },
  { id: 'settings', label: '综合设置', icon: '🛠️', description: 'API 连接、外观与热更新' },
];

const BUILTIN_ID_SET: ReadonlySet<string> = new Set(BUILTIN_QUICK_BAR_CATALOG.map((b) => b.id));

export function createDefaultQuickBarConfig(): QuickBarConfig {
  return {
    enabled: false,
    displayMode: 'collapsible',
    includeCardScripts: true,
    items: [
      { id: 'builtin:phoneSim', kind: 'builtin', builtinAction: 'phoneSim', label: '剧情小手机', icon: '📱', visible: true },
      { id: 'builtin:worldBooks', kind: 'builtin', builtinAction: 'worldBooks', label: '世界书', icon: '📖', visible: true },
      { id: 'builtin:memory', kind: 'builtin', builtinAction: 'memory', label: '记忆与压缩', icon: '🧠', visible: true },
      { id: 'builtin:authorNote', kind: 'builtin', builtinAction: 'authorNote', label: '作者注', icon: '✍️', visible: true },
      { id: 'builtin:imageGallery', kind: 'builtin', builtinAction: 'imageGallery', label: '艺术画廊', icon: '🖼️', visible: true },
    ],
  };
}

function sanitizeItem(raw: unknown): QuickBarItem | null {
  if (!raw || typeof raw !== 'object') return null;
  const o = raw as Record<string, unknown>;
  const id = typeof o.id === 'string' ? o.id.trim() : '';
  const kind = o.kind;
  const label = typeof o.label === 'string' ? o.label.trim() : '';
  if (!id || !label) return null;
  const icon = typeof o.icon === 'string' && o.icon.trim() ? o.icon.trim().slice(0, 8) : undefined;
  const visible = o.visible !== false;

  if (kind === 'builtin') {
    const act = typeof o.builtinAction === 'string' ? o.builtinAction : '';
    if (!BUILTIN_ID_SET.has(act)) return null;
    return { id, kind: 'builtin', builtinAction: act as BuiltinQuickBarActionId, label, icon, visible };
  }
  if (kind === 'prompt') {
    const payload = typeof o.payload === 'string' ? o.payload : '';
    if (!payload.trim()) return null;
    return { id, kind: 'prompt', label, icon, visible, payload, autoSend: Boolean(o.autoSend) };
  }
  return null;
}

export function loadQuickBarConfig(storage?: StorageLike | null): QuickBarConfig {
  const fallback = createDefaultQuickBarConfig();
  const s = storage === undefined ? (typeof localStorage !== 'undefined' ? localStorage : null) : storage;
  if (!s) return fallback;
  try {
    const raw = s.getItem(QUICK_BAR_STORAGE_KEY);
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    if (!parsed || typeof parsed !== 'object') return fallback;
    const displayMode: QuickBarDisplayMode = parsed.displayMode === 'always' ? 'always' : 'collapsible';
    const items = Array.isArray(parsed.items)
      ? parsed.items.map(sanitizeItem).filter((x): x is QuickBarItem => x !== null)
      : fallback.items;
    return {
      enabled: Boolean(parsed.enabled),
      displayMode,
      includeCardScripts: parsed.includeCardScripts !== false,
      items,
    };
  } catch {
    return fallback;
  }
}

export function saveQuickBarConfig(cfg: QuickBarConfig, storage?: StorageLike | null): void {
  const s = storage === undefined ? (typeof localStorage !== 'undefined' ? localStorage : null) : storage;
  if (!s) return;
  try {
    s.setItem(QUICK_BAR_STORAGE_KEY, JSON.stringify(cfg));
  } catch {
    /* 存储配额或隐私模式忽略 */
  }
}

// ===== 单例响应式状态（跨组件共享：QuickBar / QuickBarManagerModal / SDK） =====
const configRef = ref<QuickBarConfig>(loadQuickBarConfig());
const runtimeActionsRef = ref<QuickBarRuntimeAction[]>([]);

// 首次遇到主动注册的入口时临时合并到常驻栏，不把自动选择写入用户偏好。
function hasQuickBarPreference(storage?: StorageLike | null): boolean {
  try {
    const source = storage === undefined ? localStorage : storage;
    return Boolean(source?.getItem(QUICK_BAR_STORAGE_KEY));
  } catch {
    return false;
  }
}
let hasPreference = hasQuickBarPreference();

export function syncDefaultScriptBar(hasScripts: boolean, illustrated = false): void {
  const hasEntries = illustrated || hasScripts;
  if (hasPreference || configRef.value.enabled === hasEntries) return;
  configRef.value = {
    ...configRef.value, enabled: hasEntries, displayMode: hasEntries ? 'always' : 'collapsible',
  };
}

function commit(next: QuickBarConfig): void {
  hasPreference = true;
  configRef.value = next;
  saveQuickBarConfig(next);
}

/** 从存储重新载入（主要用于单测隔离与恢复） */
export function reloadQuickBarConfig(storage?: StorageLike | null): void {
  hasPreference = hasQuickBarPreference(storage);
  configRef.value = loadQuickBarConfig(storage);
}

export function setQuickBarEnabled(enabled: boolean): void {
  commit({ ...configRef.value, enabled });
}

export function setQuickBarDisplayMode(displayMode: QuickBarDisplayMode): void {
  commit({ ...configRef.value, displayMode });
}

export function setQuickBarIncludeCardScripts(includeCardScripts: boolean): void {
  commit({ ...configRef.value, includeCardScripts });
}

export function toggleQuickBarItemVisible(id: string): void {
  const items = configRef.value.items.map((item) =>
    item.id === id ? { ...item, visible: !item.visible } : item,
  );
  commit({ ...configRef.value, items });
}

export function moveQuickBarItem(id: string, delta: -1 | 1): void {
  const items = [...configRef.value.items];
  const idx = items.findIndex((item) => item.id === id);
  const target = idx + delta;
  if (idx < 0 || target < 0 || target >= items.length) return;
  const [picked] = items.splice(idx, 1);
  items.splice(target, 0, picked);
  commit({ ...configRef.value, items });
}

export function addQuickBarItem(item: QuickBarItem): boolean {
  const clean = sanitizeItem(item);
  if (!clean) return false;
  if (configRef.value.items.some((x) => x.id === clean.id)) return false;
  commit({ ...configRef.value, items: [...configRef.value.items, clean] });
  return true;
}

export function updateQuickBarItem(id: string, patch: Partial<Pick<QuickBarItem, 'label' | 'icon' | 'payload' | 'autoSend' | 'visible'>>): void {
  const items = configRef.value.items.map((item) => {
    if (item.id !== id) return item;
    const merged: QuickBarItem = { ...item, ...patch };
    return sanitizeItem(merged) ?? item;
  });
  commit({ ...configRef.value, items });
}

export function removeQuickBarItem(id: string): void {
  const items = configRef.value.items.filter((item) => item.id !== id);
  commit({ ...configRef.value, items });
}

export function resetQuickBarDefaults(): void {
  const def = createDefaultQuickBarConfig();
  commit({ ...def, enabled: configRef.value.enabled, displayMode: configRef.value.displayMode });
}

// ===== 第三方扩展 / 宿主 SDK 运行期注册接口 =====
export function registerQuickBarAction(action: QuickBarRuntimeAction): () => void {
  const id = typeof action?.id === 'string' ? action.id.trim() : '';
  const label = typeof action?.label === 'string' ? action.label.trim() : '';
  if (!id || !label || typeof action.onClick !== 'function') return () => {};
  const entry: QuickBarRuntimeAction = {
    id,
    label,
    icon: typeof action.icon === 'string' && action.icon.trim() ? action.icon.trim().slice(0, 8) : undefined,
    title: typeof action.title === 'string' ? action.title : undefined,
    onClick: action.onClick,
  };
  const rest = runtimeActionsRef.value.filter((a) => a.id !== id);
  runtimeActionsRef.value = [...rest, entry];
  return () => {
    // 卸载旧版本只清理这一次注册，保留已重载的同名按钮。
    const current = runtimeActionsRef.value.find(item => item.id === id);
    if (current && toRaw(current) === entry) unregisterQuickBarAction(id);
  };
}

export function unregisterQuickBarAction(id: string): boolean {
  const before = runtimeActionsRef.value.length;
  runtimeActionsRef.value = runtimeActionsRef.value.filter((a) => a.id !== id);
  return runtimeActionsRef.value.length !== before;
}

export function listQuickBarRuntimeActions(): QuickBarRuntimeAction[] {
  return [...runtimeActionsRef.value];
}

export function clearQuickBarRuntimeActions(): void {
  runtimeActionsRef.value = [];
}

/** 触发打开快捷栏管理弹窗（跨组件统一入口，避免直改 store） */
export function openQuickBarManager(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new Event(QUICK_BAR_OPEN_MANAGER_EVENT));
  }
}

export function useQuickBar(): {
  config: typeof configRef;
  visibleItems: ComputedRef<QuickBarItem[]>;
  runtimeActions: typeof runtimeActionsRef;
  setEnabled: typeof setQuickBarEnabled;
  setDisplayMode: typeof setQuickBarDisplayMode;
  setIncludeCardScripts: typeof setQuickBarIncludeCardScripts;
  toggleItemVisible: typeof toggleQuickBarItemVisible;
  moveItem: typeof moveQuickBarItem;
  addItem: typeof addQuickBarItem;
  updateItem: typeof updateQuickBarItem;
  removeItem: typeof removeQuickBarItem;
  resetDefaults: typeof resetQuickBarDefaults;
  openManager: typeof openQuickBarManager;
} {
  const visibleItems = computed(() => configRef.value.items.filter((x) => x.visible));
  return {
    config: configRef,
    visibleItems,
    runtimeActions: runtimeActionsRef,
    setEnabled: setQuickBarEnabled,
    setDisplayMode: setQuickBarDisplayMode,
    setIncludeCardScripts: setQuickBarIncludeCardScripts,
    toggleItemVisible: toggleQuickBarItemVisible,
    moveItem: moveQuickBarItem,
    addItem: addQuickBarItem,
    updateItem: updateQuickBarItem,
    removeItem: removeQuickBarItem,
    resetDefaults: resetQuickBarDefaults,
    openManager: openQuickBarManager,
  };
}
