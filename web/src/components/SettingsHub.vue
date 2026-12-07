<script setup lang="ts">
// 综合设置弹窗:左侧两级导航(功能域 → 分区/工具) + 右侧内容区(嵌入 SettingsModal 全部功能)
// 2026-09 入口整合:侧边栏底部原 4 个工具按钮(脚本管理/宏调试/记忆库/仓库索引)全部收进
// 「界面与工具」功能域,与既有 quickActions 去重;左栏由「9 分区 + 14 快速操作」共 23 项
// 压平列表改为「5 功能域 → 二级项」两层结构,降低视觉密度。
import { ref, computed, watch, nextTick, onMounted, onUnmounted, type Component } from 'vue';
import { useAppStore } from '../store';
import { health, type HealthInfo } from '../api/health';
// 独立面板组件与 flag 均复用弹窗注册表(web/src/modals.ts 单点定义,零重复打包)
import { MODALS, type ModalFlag } from '../modals';
import type { SettingsSectionKey } from '../onboarding';
import SettingsModal from './SettingsModal.vue';
import { useDialogFocus } from '../composables/useDialogFocus';
import { useSlidingIndicator } from '../composables/useSlidingIndicator';

const store = useAppStore();

// 版本与构建指纹:展示在导航底部,测试版/便携版的指纹一致即两版同步(服务端编译期注入)
const buildInfo = ref<HealthInfo | null>(null);
onMounted(async () => {
  try {
    buildInfo.value = await health();
  } catch {
    buildInfo.value = null; // 服务不可达时不显示,不影响设置功能
  }
});

const buildInfoText = computed(() => {
  const b = buildInfo.value;
  if (!b?.version) return '';
  const ver = b.web_patch_version ? `v${b.web_patch_version} (热补丁)` : `v${b.version}`;
  const time = b.build_time
    ? new Date(Number(b.build_time) * 1000).toLocaleString('zh-CN', { hour12: false })
    : '未知时间';
  return `${ver} · 构建 ${time} · 指纹 ${b.build_id ? b.build_id.slice(0, 8) : '--------'}`;
});

const close = (): void => {
  store.settingsOpen = false;
};
const dialogEl = ref<HTMLElement | null>(null);
useDialogFocus(dialogEl, close);

/** 设置分区键(与 SettingsModal 的 activeSection 一一对应)。
 *  字面量联合的单一来源在 `web/src/onboarding.ts`(L1):该键同时被 stores(L2) 的
 *  openSettingsAt 使用,定义若留在本组件(L3)会让 L2 反向依赖 L3(check-arch 规则 J)。 */
type SectionKey = SettingsSectionKey;

/** 二级项:section 切右侧内容区;action 打开独立面板/执行操作后关闭 */
type HubItem =
  | { type: 'section'; key: SectionKey; label: string }
  | { type: 'action'; key: string; label: string; run: () => void };

interface Domain {
  key: string;
  label: string;
  dot: string;
  items: HubItem[];
}

/** 打开面板：在综合设置内统一改为右侧原地内嵌展示，彻底消灭「关设置 → 二次弹窗 → 关窗再弹回设置」的割裂感。 */
const INLINE_PANEL_FLAG: Record<string, ModalFlag> = {
  imageGallery: 'imageGalleryOpen',
  groupChat: 'groupChatOpen',
  phoneSim: 'phoneSimOpen',
  worldbooks: 'worldBooksOpen',
  prompts: 'promptsOpen',
  scripts: 'scriptsOpen',
  quickReplies: 'quickRepliesOpen',
  contracts: 'contractsOpen',
  memory: 'memoryOpen',
  records: 'chatRecordsOpen',
  importBundle: 'importBundleOpen',
  assets: 'assetsOpen',
  macros: 'macrosOpen',
  events: 'eventsOpen',
  optimize: 'optimizeOpen',
  repoIndex: 'repoIndexOpen',
};

const MODAL_COMPONENT_BY_FLAG: Partial<Record<ModalFlag, Component>> = Object.fromEntries(
  MODALS.map((m) => [m.flag, m.component]),
);

const activeInlineKey = ref<string | null>(null);
const activeInlineComponent = computed<Component | null>(() => {
  if (!activeInlineKey.value) return null;
  const flag = INLINE_PANEL_FLAG[activeInlineKey.value];
  return flag ? (MODAL_COMPONENT_BY_FLAG[flag] ?? null) : null;
});
/** 仅保留带真实「保存」按钮的页脚（其余纯「完成/关闭」页脚在内嵌态隐藏） */
const keepInlineFooter = computed(
  () => activeInlineKey.value === 'prompts' || activeInlineKey.value === 'scripts',
);

function openPanel(flag: ModalFlag): () => void {
  return () => {
    const matched = Object.entries(INLINE_PANEL_FLAG).find(([, f]) => f === flag)?.[0] ?? null;
    if (matched) {
      activeInlineKey.value = matched;
      return;
    }
    store.openPanelFromSettings(flag, activeDomain.value, activeSection.value, true);
  };
}

/**
 * 五大功能域(左栏一级;dot 用 .sv-supreme 几何色块,与至上主义黑白风格一致)。
 *
 * **解析契约(`tools/check-tutorial.mjs` 依赖,改格式先改那个脚本)**:
 *   功能域头写成单独一行 `key: '…', label: '…', dot: '…',`;
 *   二级项写成单独一行 `{ type: 'section', key: '…', label: '…' }` 或
 *   `{ type: 'action', key: '…', label: '…', run: … }`。
 *   门禁按行解析本表来校验「新手教程的每个跳转落点与位置名是否还存在」——
 *   拆成多行、换引号或换字段顺序都会让教程防漂移机检失明。
 */
const domains: Domain[] = [
  {
    key: 'conn', label: '连接与模型', dot: 'red',
    items: [
      { type: 'section', key: 'connections', label: '连接配置' },
      { type: 'section', key: 'api', label: '生成与预算' },
      { type: 'section', key: 'routeGuard', label: '防止谷歌PG路由' },
    ],
  },
  {
    key: 'appearance', label: '外观与体验', dot: 'blue',
    items: [
      { type: 'section', key: 'ui', label: '界面' },
      { type: 'action', key: 'assets', label: '扩展与插件', run: openPanel('assetsOpen') },
      { type: 'section', key: 'tts', label: '语音朗读 TTS' },
    ],
  },
  {
    key: 'dialog', label: '酒馆与创作', dot: 'orange',
    items: [
      { type: 'section', key: 'prompt', label: '提示词注入' },
      { type: 'section', key: 'userPersona', label: '用户设定与面具' },
      { type: 'action', key: 'worldbooks', label: '世界书', run: openPanel('worldBooksOpen') },
      { type: 'action', key: 'quickReplies', label: '快速回复', run: openPanel('quickRepliesOpen') },
      { type: 'action', key: 'scripts', label: '正则与脚本', run: openPanel('scriptsOpen') },
      { type: 'section', key: 'imageGen', label: '生图工作台' },
      { type: 'action', key: 'imageGallery', label: '艺术画廊', run: openPanel('imageGalleryOpen') },
      { type: 'action', key: 'groupChat', label: '多角色群聊', run: openPanel('groupChatOpen') },
      { type: 'action', key: 'phoneSim', label: '剧情小手机', run: openPanel('phoneSimOpen') },
    ],
  },
  {
    key: 'agent', label: 'Agent 与任务', dot: 'blue',
    items: [
      { type: 'section', key: 'agent', label: 'Agent 设置' },
      { type: 'section', key: 'flow', label: '执行流程' },
      { type: 'section', key: 'mcp', label: 'MCP 服务' },
      { type: 'section', key: 'exec', label: '授权与命令执行' },
      { type: 'section', key: 'coding', label: '编码能力包' },
      { type: 'section', key: 'literary', label: '文学能力包' },
      { type: 'section', key: 'vision', label: '视觉与截图' },
    ],
  },
  {
    key: 'data', label: '数据与记忆', dot: 'yellow',
    items: [
      { type: 'section', key: 'data', label: '数据管理' },
      { type: 'section', key: 'sync', label: '多端同步' },
      { type: 'section', key: 'embedding', label: '向量化模型' },
      { type: 'action', key: 'memory', label: '记忆库与压缩', run: openPanel('memoryOpen') },
      { type: 'action', key: 'records', label: '聊天记录', run: openPanel('chatRecordsOpen') },
      { type: 'action', key: 'importBundle', label: '综合导入 / 导出', run: openPanel('importBundleOpen') },
    ],
  },
  {
    key: 'about', label: '高级与关于', dot: 'red',
    items: [
      { type: 'section', key: 'updates', label: '版本与更新' },
      { type: 'section', key: 'about', label: '关于与教程' },
      { type: 'action', key: 'optimize', label: '优化面板', run: openPanel('optimizeOpen') },
      { type: 'action', key: 'prompts', label: '提示词管理（旧版6层）', run: openPanel('promptsOpen') },
      { type: 'action', key: 'contracts', label: '契约编辑', run: openPanel('contractsOpen') },
      { type: 'action', key: 'macros', label: '宏调试', run: openPanel('macrosOpen') },
      { type: 'action', key: 'events', label: '事件监控', run: openPanel('eventsOpen') },
    ],
  },
];

/** 角色扮演专属分区:任务模式下隐藏。'flow'(执行流程)不在此列——任务模式的 custom 依赖
 *  流程库(后端 TaskFlowAccess::current_flow 读不到已启用流程即报错),必须两种模式下都可见
 *  (IFW-3 入口错位修复,见 docs/遗留.md §九 已封堵项索引)。
 *  'preset'(预设导入)随 IMPHUB 步骤 C 删除:能力并入「综合导入」①;「对话与提示词」
 *  域的 action(综合导入/导出)两模式可见,故任务模式下本域不再整域隐藏。 */
const ROLEPLAY_ONLY: ReadonlySet<SectionKey> = new Set<SectionKey>(['prompt', 'userPersona', 'imageGen', 'tts']);

/** 任务模式专属分区:角色扮演模式下隐藏（如编码能力包仅作用于任务模式执行者，不影响聊天）。 */
const TASK_ONLY: ReadonlySet<SectionKey> = new Set<SectionKey>(['coding']);

/** 角色扮演专属 action:任务模式下隐藏（含世界书与聊天记忆库，使「酒馆与创作」在任务模式下整域净空隐藏） */
const ROLEPLAY_ONLY_ACTIONS: ReadonlySet<string> = new Set([
  'worldbooks',
  'memory',
  'records',
  'contracts',
  'prompts',
  'scripts',
  'quickReplies',
  'imageGallery',
  'groupChat',
  'phoneSim',
  'macros',
  'events',
  'optimize',
  'clear',
]);

const ACTION_DESCRIPTIONS: Partial<Record<string, string>> = {
  importBundle: '批量导入或导出技能、执行流程、世界书与配置包（任务模式自动过滤角色专属段）。',
  assets: '统一管理技能、自定义流程、插件与预设正则等资产。',
};

/** 旧版与底层开发者调试工具：默认折叠在「高级与关于 → 开发者调试工具」下，避免干扰普通玩家 */
const DEV_TOOL_KEYS: ReadonlySet<string> = new Set([
  'optimize',
  'prompts',
  'contracts',
  'macros',
  'events',
]);

const DEV_TOOL_HINTS: Readonly<Record<string, string>> = {
  optimize: '底层上下文与性能调优参数',
  prompts: '兼容旧版 6 层静态提示词（新用户请用「提示词注入」）',
  contracts: '约束 AI 输出格式的底层规则（写卡/插件作者用）',
  macros: '测试 {{user}} / {{char}} 等模板变量替换结果',
  events: '实时查看前后端事件总线触发日志（排查故障用）',
};

const showDevTools = ref(false);

/** 按顶层模式过滤二级 section 与 action 项;过滤后为空的功能域整域隐藏 */
const visibleDomains = computed<Domain[]>(() =>
  domains
    .map((d) => ({
      ...d,
      items: d.items.filter((it) => {
        if (store.appMode === 'task') {
          if (it.type === 'section') return !ROLEPLAY_ONLY.has(it.key);
          return !ROLEPLAY_ONLY_ACTIONS.has(it.key);
        }
        if (it.type === 'section') return !TASK_ONLY.has(it.key);
        return true;
      }),
    }))
    .filter((d) => d.items.length > 0),
);

const activeDomain = ref<string>('conn');
const activeSection = ref<SectionKey>('connections');
const modeSwitchRef = ref<HTMLElement | null>(null);
const { thumbStyle: modeThumbStyle, hasThumb: modeHasThumb } = useSlidingIndicator(
  modeSwitchRef,
  () => store.appMode,
  { selector: '.sv-btn-on' },
);
const activeDomainLabel = computed(() => visibleDomains.value.find((d) => d.key === activeDomain.value)?.label ?? '设置分区');
const switchingMode = computed(
  () => store.settingsMode !== null && store.settingsMode !== store.appMode,
);
const targetModeLabel = computed(() => (store.appMode === 'task' ? '任务模式' : '角色扮演模式'));

/**
 * 已并入其他分区的**旧分区键** → 现分区键。
 *
 * `model`(旧「模型与生成」)重定向到 `api`(现名「生成与预算」，仅承载生成参数与安全预算；
 * 所有 API 连接与默认模型统一收归 `connections`「连接配置」管理，消除重复表单)。
 */
const RETIRED_SECTION_ALIAS: Partial<Record<string, SectionKey>> = { model: 'api' };

/** 把(可能已退役的)分区键解析成现分区键;未知键原样返回,交由可达性判定处理 */
function resolveSectionKey(key: string): string {
  return RETIRED_SECTION_ALIAS[key] ?? key;
}

/** 当前功能域的二级项(左栏下半部分渲染) */
const currentItems = computed<HubItem[]>(
  () => visibleDomains.value.find((d) => d.key === activeDomain.value)?.items ?? [],
);

/** 当前功能域的常规二级项（不含默认折叠的底层开发者工具） */
const currentNormalItems = computed<HubItem[]>(() =>
  currentItems.value.filter((it) => !DEV_TOOL_KEYS.has(it.key)),
);

/** 当前功能域的底层开发者调试工具（默认折叠，供写卡/排障使用） */
const currentDevItems = computed<HubItem[]>(() =>
  currentItems.value.filter((it) => DEV_TOOL_KEYS.has(it.key)),
);

function normalItemsOf(d: Domain): HubItem[] {
  return d.items.filter((it) => !DEV_TOOL_KEYS.has(it.key));
}

function devItemsOf(d: Domain): HubItem[] {
  return d.items.filter((it) => DEV_TOOL_KEYS.has(it.key));
}

/** 当前功能域是否存在内嵌 section(纯 action 域不显示上一个域的 SettingsModal，防止图文错位) */
const activeDomainHasSection = computed(() =>
  currentItems.value.some((it) => it.type === 'section'),
);

/** 纯 action 域的动作列表(供右侧动作引导卡展示) */
const currentActionItems = computed(() =>
  currentItems.value.filter((it): it is Extract<HubItem, { type: 'action' }> => it.type === 'action'),
);

/** 弹窗内切模式预览与配置(仅改当前工作模式，不改写 defaultAppMode 启动偏好) */
function switchSettingsMode(mode: 'roleplay' | 'task'): void {
  store.setAppMode(mode);
}

/** 一级切换:优先落到该域第一个 section 项;若该域在当前模式下仅有工具项则直接内嵌第一项 */
function selectDomain(key: string): void {
  activeDomain.value = key;
  const items = visibleDomains.value.find((d) => d.key === key)?.items ?? [];
  const firstSection = items.find((it) => it.type === 'section');
  if (firstSection && firstSection.type === 'section') {
    activeSection.value = firstSection.key;
    activeInlineKey.value = null;
    return;
  }
  const firstAction = items.find((it) => it.type === 'action');
  activeInlineKey.value = firstAction ? firstAction.key : null;
}

/** 二级项点击:全部在右侧内容区原地平滑切换（不再关闭设置窗或二次弹出独立弹窗） */
function onItemClick(item: HubItem): void {
  if (item.type === 'section') {
    activeSection.value = item.key;
    activeInlineKey.value = null;
  } else {
    item.run();
  }
}

function onInlinePanelEvent(ev: Event): void {
  const key = (ev as CustomEvent<string>).detail;
  if (!key || !INLINE_PANEL_FLAG[key]) return;
  const domain = visibleDomains.value.find((d) =>
    d.items.some((it) => it.type === 'action' && it.key === key),
  );
  if (domain) activeDomain.value = domain.key;
  if (DEV_TOOL_KEYS.has(key)) showDevTools.value = true;
  activeInlineKey.value = key;
}

onMounted(() => {
  window.addEventListener('kedai:settings-inline', onInlinePanelEvent);
});
onUnmounted(() => {
  window.removeEventListener('kedai:settings-inline', onInlinePanelEvent);
});

// 切换模式后若当前功能域或激活项被隐藏,立即回退到当前域/首个可见域的首项(避免残留空主菜单或空内容区)
watch(
  () => store.appMode,
  () => {
    const visible = visibleDomains.value;
    if (!visible.length) return;
    const curDomain = visible.find((d) => d.key === activeDomain.value);
    if (!curDomain) {
      selectDomain(visible[0].key);
      return;
    }
    if (activeInlineKey.value) {
      const stillInline = curDomain.items.some(
        (it) => it.type === 'action' && it.key === activeInlineKey.value,
      );
      if (stillInline) return;
      activeInlineKey.value = null;
    }
    const stillVisibleInCurDomain = curDomain.items.some(
      (it) => it.type === 'section' && it.key === activeSection.value,
    );
    if (!stillVisibleInCurDomain) {
      selectDomain(curDomain.key);
    }
  },
);

/**
 * 「带我去设置」定位请求(新手教程,2026-09-27;action 型目标见 TUTSYNC OB-9,2026-10-10):
 * 把请求里的落点落到本组件的两级导航状态上。
 *
 * **必须 `immediate: true` 且应用后消费掉请求**:设置弹窗是 `v-if` + 懒加载,首次点
 * 「带我去设置」时请求先于本组件挂载(点击 → 置开关 + 置请求 → chunk 加载完才 mount),
 * 不带 immediate 的 watch 在挂载时不会触发,表现为「设置打开了但没定位」。
 * 消费(清空)则避免用户日后手动打开综合设置又被上一次的请求带着跳分区。
 *
 * 两类落点:
 *   - `section`:反查所属功能域后切内容区;目标分区在当前模式下不可见(如任务模式下的
 *     「提示词注入」是角色扮演专属)时**保持原分区、不报错**——教程只是指路,定位失败不该
 *     把设置弹窗弄成异常态。
 *   - `panel`:执行同名 action 项(`item.run()` = 打开独立面板 + 关掉 Hub),复用 `openPanel`
 *     的既有语义,不另开一条通往 store 开关的路;找不到时同样什么都不做。
 */
// 从子面板关闭返回综合设置时还原原停留的功能域与分区(先于 settingsNav 执行,确保显式深链接优先)
watch(
  () => store.settingsRestore,
  (target) => {
    if (!target) return;
    store.consumeSettingsRestore();
    const domain = visibleDomains.value.find((d) => d.key === target.domain);
    if (!domain) return;
    activeDomain.value = domain.key;
    const resolved = resolveSectionKey(target.section);
    const matched = domain.items.find((it) => it.type === 'section' && it.key === resolved);
    if (matched && matched.type === 'section') {
      activeSection.value = matched.key;
      return;
    }
    const firstSection = domain.items.find((it) => it.type === 'section');
    if (firstSection && firstSection.type === 'section') {
      activeSection.value = firstSection.key;
    }
  },
  { immediate: true },
);

watch(
  () => store.settingsNav,
  (req) => {
    if (!req) return;
    const request = req.request;
    store.clearSettingsNav();
    if (request.kind === 'panel') {
      const domain = visibleDomains.value.find((d) =>
        d.items.some((it) => it.type === 'action' && it.key === request.panel),
      );
      if (domain) {
        activeDomain.value = domain.key;
        if (DEV_TOOL_KEYS.has(request.panel)) showDevTools.value = true;
        activeInlineKey.value = request.panel;
      }
      return;
    }
    const domain = visibleDomains.value.find((d) =>
      d.items.some((it) => it.type === 'section' && it.key === resolveSectionKey(request.section)),
    );
    if (!domain) return;
    activeDomain.value = domain.key;
    activeSection.value = resolveSectionKey(request.section) as SectionKey;
    activeInlineKey.value = null;
  },
  { immediate: true },
);

/** 右侧标题:功能域 · 分区/工具名(让用户清楚知道自己在哪一层) */
const activeLabel = computed(() => {
  const domain = visibleDomains.value.find((d) => d.key === activeDomain.value);
  if (!domain) return '';
  if (activeInlineKey.value) {
    const act = currentItems.value.find(
      (it) => it.type === 'action' && it.key === activeInlineKey.value,
    );
    return act ? `${domain.label} · ${act.label}` : domain.label;
  }
  const item = currentItems.value.find(
    (it) => it.type === 'section' && it.key === activeSection.value,
  );
  return item ? `${domain.label} · ${item.label}` : domain.label;
});

/** 手机端「全部目录」抽屉开关 & 自定义快捷菜单（跨分类高频直达，持久化到 localStorage） */
const mobileCatalogOpen = ref(false);
const editingQuickMenu = ref(false);
const hubSubRef = ref<HTMLElement | null>(null);
const mobileQuickBarRef = ref<HTMLElement | null>(null);

const QUICK_MENU_STORAGE_KEY = 'kedai.settings-quick-menu.v1';
const DEFAULT_QUICK_MENU_IDS: readonly string[] = [
  'section:connections',
  'section:prompt',
  'action:worldbooks',
  'action:assets',
  'section:ui',
  'action:importBundle',
  'section:updates',
];

function quickItemId(item: HubItem): string {
  return `${item.type}:${item.key}`;
}

function loadQuickMenuIds(): string[] {
  try {
    const raw = window.localStorage.getItem(QUICK_MENU_STORAGE_KEY);
    if (!raw) return [...DEFAULT_QUICK_MENU_IDS];
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed) && parsed.every((x) => typeof x === 'string')) {
      return parsed;
    }
  } catch {
    // 存储不可用或损坏时回退默认常用项
  }
  return [...DEFAULT_QUICK_MENU_IDS];
}

const quickMenuIds = ref<string[]>(loadQuickMenuIds());

function persistQuickMenuIds(): void {
  try {
    window.localStorage.setItem(QUICK_MENU_STORAGE_KEY, JSON.stringify(quickMenuIds.value));
  } catch {
    // 隐私模式忽略
  }
}

interface QuickMenuEntry {
  id: string;
  domainKey: string;
  item: HubItem;
}

/** 当前模式下全部可达项索引，用于按 ID 解析自定义快捷菜单 */
const visibleEntryMap = computed<Map<string, QuickMenuEntry>>(() => {
  const map = new Map<string, QuickMenuEntry>();
  for (const d of visibleDomains.value) {
    for (const item of d.items) {
      const id = quickItemId(item);
      map.set(id, { id, domainKey: d.key, item });
    }
  }
  return map;
});

/** 手机端顶部自定义快捷栏：按用户自定义顺序展示已固定项 */
const quickMenuEntries = computed<QuickMenuEntry[]>(() => {
  const map = visibleEntryMap.value;
  const list: QuickMenuEntry[] = [];
  for (const id of quickMenuIds.value) {
    const entry = map.get(id);
    if (entry) list.push(entry);
  }
  return list;
});

/** 当前激活项若未固定到快捷栏，临时在快捷栏最左侧高亮展示以便确认当前位置 */
const activeEntryIfUnpinned = computed<QuickMenuEntry | null>(() => {
  const curId = activeInlineKey.value ? `action:${activeInlineKey.value}` : `section:${activeSection.value}`;
  if (quickMenuIds.value.includes(curId)) return null;
  return visibleEntryMap.value.get(curId) ?? null;
});

function isPinnedInQuickMenu(item: HubItem): boolean {
  return quickMenuIds.value.includes(quickItemId(item));
}

function toggleQuickMenuItem(item: HubItem): void {
  const id = quickItemId(item);
  const idx = quickMenuIds.value.indexOf(id);
  if (idx >= 0) {
    quickMenuIds.value = quickMenuIds.value.filter((k) => k !== id);
  } else {
    quickMenuIds.value = [...quickMenuIds.value, id];
  }
  persistQuickMenuIds();
}

function moveQuickMenuItem(id: string, delta: -1 | 1): void {
  const list = [...quickMenuIds.value];
  const idx = list.indexOf(id);
  if (idx < 0) return;
  const target = idx + delta;
  if (target < 0 || target >= list.length) return;
  [list[idx], list[target]] = [list[target], list[idx]];
  quickMenuIds.value = list;
  persistQuickMenuIds();
}

function resetQuickMenuDefault(): void {
  quickMenuIds.value = [...DEFAULT_QUICK_MENU_IDS];
  persistQuickMenuIds();
}

function openQuickMenuEditor(): void {
  mobileCatalogOpen.value = true;
  editingQuickMenu.value = true;
}

function isItemActive(domainKey: string, it: HubItem): boolean {
  return (
    activeDomain.value === domainKey &&
    ((it.type === 'section' && !activeInlineKey.value && activeSection.value === it.key) ||
      (it.type === 'action' && activeInlineKey.value === it.key))
  );
}

/** 当前激活子项的短标题（手机顶栏居中展示，避免 390px 屏幕被「域 · 项」截断） */
const activeShortTitle = computed(() => {
  if (activeInlineKey.value) {
    const act = currentItems.value.find(
      (it) => it.type === 'action' && it.key === activeInlineKey.value,
    );
    if (act) return act.label;
  }
  const item = currentItems.value.find(
    (it) => it.type === 'section' && it.key === activeSection.value,
  );
  return item?.label ?? activeDomainLabel.value;
});

function scrollActiveSubIntoView(): void {
  void nextTick(() => {
    const el =
      mobileQuickBarRef.value?.querySelector<HTMLElement>('.sv-hub-mq-chip.active') ??
      hubSubRef.value?.querySelector<HTMLElement>('.hub-sub-item.active');
    if (el && typeof el.scrollIntoView === 'function') {
      el.scrollIntoView({ inline: 'center', block: 'nearest', behavior: 'auto' });
    }
  });
}

function selectFromMobileCatalog(domainKey: string, item: HubItem): void {
  if (editingQuickMenu.value) {
    toggleQuickMenuItem(item);
    return;
  }
  activeDomain.value = domainKey;
  onItemClick(item);
  mobileCatalogOpen.value = false;
}

function selectFromQuickBar(entry: QuickMenuEntry): void {
  activeDomain.value = entry.domainKey;
  onItemClick(entry.item);
  mobileCatalogOpen.value = false;
  editingQuickMenu.value = false;
}

/** 右侧长内容区一键回到顶部（放在弹窗右上角，不遮挡内容且所有设置分区通用） */
const contentEl = ref<HTMLElement | null>(null);
const showScrollTop = ref(false);
function onContentScroll(): void {
  showScrollTop.value = (contentEl.value?.scrollTop ?? 0) > 120;
}
function scrollContentToTop(): void {
  contentEl.value?.scrollTo({ top: 0, behavior: 'smooth' });
}
watch(
  [activeDomain, activeSection, activeInlineKey],
  () => {
    if (contentEl.value) contentEl.value.scrollTop = 0;
    showScrollTop.value = false;
    scrollActiveSubIntoView();
  },
  { immediate: true },
);
</script>

<template>
  <div class="sv-modal-mask" @click.self="close">
    <div ref="dialogEl" class="sv-modal sv-hub-modal" role="dialog" aria-modal="true" aria-labelledby="sv-settings-title" tabindex="-1">
      <div class="sv-modal-head sv-hub-head">
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm sv-hub-mobile-dir-btn"
          :aria-expanded="mobileCatalogOpen"
          @click="mobileCatalogOpen = !mobileCatalogOpen"
        >
          <span>☰ 全部目录</span>
          <span class="sv-hub-dir-count">{{ visibleDomains.length }}</span>
        </button>
        <h2 id="sv-settings-title" class="flex items-center gap-2 sv-hub-desktop-title">
          <span class="sv-supreme pink" /> 综合设置
        </h2>
        <span class="sv-hub-mobile-title" :title="activeLabel">{{ activeShortTitle }}</span>
        <div class="sv-hub-head-actions">
          <button
            v-show="showScrollTop"
            type="button"
            class="sv-btn ghost sv-btn-sm sv-hub-top-btn"
            aria-label="回到顶部"
            title="回到当前设置页顶部"
            @click="scrollContentToTop"
          >↑<span class="sv-hub-top-label"> 回到顶部</span></button>
          <button class="sv-btn ghost sv-btn-square" aria-label="关闭综合设置" @click="close">✕</button>
        </div>
      </div>

      <!-- 手机端「全部目录 / 自定义快捷菜单」折叠抽屉（桌面端隐藏） -->
      <div v-if="mobileCatalogOpen" class="sv-hub-mobile-catalog" role="dialog" aria-label="全部设置目录与自定义快捷菜单">
        <div class="sv-hub-mc-sticky">
          <div class="sv-hub-mc-mode">
            <div class="sv-hub-mc-seg" role="group" aria-label="切换配置模式">
              <button
                type="button"
                class="sv-btn ghost sv-btn-sm"
                :class="{ 'sv-btn-on': store.appMode === 'roleplay' }"
                @click="switchSettingsMode('roleplay')"
              >角色扮演</button>
              <button
                type="button"
                class="sv-btn ghost sv-btn-sm"
                :class="{ 'sv-btn-on': store.appMode === 'task' }"
                @click="switchSettingsMode('task')"
              >任务</button>
            </div>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :class="{ 'sv-btn-on': editingQuickMenu }"
              @click="editingQuickMenu = !editingQuickMenu"
            >{{ editingQuickMenu ? '✓ 完成' : '★ 自定义快捷栏' }}</button>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              @click="mobileCatalogOpen = false; editingQuickMenu = false"
            >收起</button>
          </div>
        </div>

        <!-- 自定义快捷菜单编辑区 -->
        <div v-if="editingQuickMenu" class="sv-hub-mc-editor">
          <div class="sv-hub-mc-editor-head">
            <span>★ 我的快捷栏（{{ quickMenuEntries.length }} 项 · 点下方目录增减）</span>
            <button type="button" class="sv-btn ghost sv-btn-sm" @click="resetQuickMenuDefault">恢复默认</button>
          </div>
          <div v-if="quickMenuEntries.length === 0" class="sv-hub-mc-editor-empty">
            还没有固定快捷项，点下方任意设置即可添加到顶部快捷栏。
          </div>
          <div v-else class="sv-hub-mc-pinned-list">
            <div v-for="(entry, idx) in quickMenuEntries" :key="entry.id" class="sv-hub-mc-pinned-pill">
              <span class="sv-hub-mc-pinned-name">{{ entry.item.label }}</span>
              <button
                type="button"
                class="sv-hub-mc-mini-btn"
                aria-label="左移"
                :disabled="idx === 0"
                @click="moveQuickMenuItem(entry.id, -1)"
              >‹</button>
              <button
                type="button"
                class="sv-hub-mc-mini-btn"
                aria-label="右移"
                :disabled="idx === quickMenuEntries.length - 1"
                @click="moveQuickMenuItem(entry.id, 1)"
              >›</button>
              <button
                type="button"
                class="sv-hub-mc-mini-btn"
                aria-label="移出快捷栏"
                @click="toggleQuickMenuItem(entry.item)"
              >×</button>
            </div>
          </div>
        </div>

        <div class="sv-hub-mc-groups">
          <div v-for="d in visibleDomains" :key="d.key" class="sv-hub-mc-group">
            <div class="sv-hub-mc-head">
              <span class="sv-supreme" :class="d.dot" style="width: 8px; height: 8px; flex: none" />
              <span>{{ d.label }}</span>
            </div>
            <div class="sv-hub-mc-items">
              <button
                v-for="it in normalItemsOf(d)"
                :key="`${d.key}-${it.type}-${it.key}`"
                type="button"
                class="sv-hub-mc-chip"
                :class="{
                  active: !editingQuickMenu && isItemActive(d.key, it),
                  pinned: editingQuickMenu && isPinnedInQuickMenu(it),
                }"
                @click="selectFromMobileCatalog(d.key, it)"
              >
                <span v-if="editingQuickMenu" class="sv-hub-mc-pin-mark">{{ isPinnedInQuickMenu(it) ? '★' : '+' }}</span>
                <span>{{ it.label }}</span>
              </button>
              <button
                v-if="devItemsOf(d).length > 0"
                type="button"
                class="sv-hub-mc-chip sv-hub-mc-dev-toggle"
                :aria-expanded="showDevTools"
                @click="showDevTools = !showDevTools"
              >{{ showDevTools ? '▾' : '▸' }} 开发者调试 ({{ devItemsOf(d).length }})</button>
              <template v-if="showDevTools">
                <button
                  v-for="it in devItemsOf(d)"
                  :key="`${d.key}-dev-${it.type}-${it.key}`"
                  type="button"
                  class="sv-hub-mc-chip sv-hub-mc-dev-chip"
                  :title="DEV_TOOL_HINTS[it.key] || it.label"
                  :class="{
                    active: !editingQuickMenu && isItemActive(d.key, it),
                    pinned: editingQuickMenu && isPinnedInQuickMenu(it),
                  }"
                  @click="selectFromMobileCatalog(d.key, it)"
                >
                  <span v-if="editingQuickMenu" class="sv-hub-mc-pin-mark">{{ isPinnedInQuickMenu(it) ? '★' : '+' }}</span>
                  <span>{{ it.label }}</span>
                </button>
              </template>
            </div>
          </div>
        </div>
      </div>

      <!-- 手机端自定义快捷菜单条（横滑直达常用项，末尾可一键自定义增减排序；桌面端隐藏） -->
      <div ref="mobileQuickBarRef" class="sv-hub-mobile-quickbar" role="navigation" aria-label="常用设置快捷菜单">
        <button
          v-if="activeEntryIfUnpinned"
          type="button"
          class="sv-hub-mq-chip active"
          @click="selectFromQuickBar(activeEntryIfUnpinned)"
        >{{ activeEntryIfUnpinned.item.label }}</button>
        <button
          v-for="entry in quickMenuEntries"
          :key="entry.id"
          type="button"
          class="sv-hub-mq-chip"
          :class="{ active: isItemActive(entry.domainKey, entry.item) }"
          @click="selectFromQuickBar(entry)"
        >{{ entry.item.label }}</button>
        <button
          type="button"
          class="sv-hub-mq-chip sv-hub-mq-edit"
          title="自定义顶部快捷菜单"
          @click="openQuickMenuEditor"
        >⚙ 自定义</button>
      </div>

      <!-- 模式上下文条(P1-2):放在头部之后，既保证首个可聚焦元素仍是关闭键，又让当前编辑模式一目了然 -->
      <div class="sv-hub-context-bar" role="region" aria-label="设置编辑模式">
        <span class="sv-hub-context-label">当前配置模式</span>
        <div ref="modeSwitchRef" class="sv-hub-mode-switch" :class="{ 'has-thumb': modeHasThumb }" role="group" aria-label="切换配置模式">
          <span class="sv-seg-thumb sv-hub-mode-thumb" :style="modeThumbStyle" aria-hidden="true" />
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm sv-hub-mode-btn"
            :class="{ 'sv-btn-on': store.appMode === 'roleplay' }"
            :aria-pressed="store.appMode === 'roleplay'"
            @click="switchSettingsMode('roleplay')"
          >角色扮演</button>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm sv-hub-mode-btn"
            :class="{ 'sv-btn-on': store.appMode === 'task' }"
            :aria-pressed="store.appMode === 'task'"
            @click="switchSettingsMode('task')"
          >任务</button>
        </div>
        <span class="sv-hub-context-hint">切换仅用于预览与配置该模式设置，不修改启动默认模式</span>
      </div>

      <div class="sv-hub-body">
        <!-- 左侧导航:一级功能域 + 二级分区/工具(2026-09 两层结构) -->
        <div class="sv-hub-nav">
          <button
            v-for="(d, idx) in visibleDomains"
            :key="d.key"
            class="sv-hub-nav-item"
            :class="{ active: activeDomain === d.key }"
            @click="selectDomain(d.key)"
          >
            <span class="sv-hub-nav-idx">{{ String(idx + 1).padStart(2, '0') }}</span>
            <span class="sv-supreme" :class="d.dot" style="width: 10px; height: 10px; flex: none" />
            <span class="sv-hub-nav-label">{{ d.label }}</span>
          </button>

          <!-- 二级:当前功能域下的分区与工具(缩进区分层级) -->
          <div ref="hubSubRef" class="hub-sub">
            <div class="hub-sub-label">{{ activeDomainLabel }}</div>
            <button
              v-for="it in currentNormalItems"
              :key="`${it.type}-${it.key}`"
              class="hub-sub-item"
              :class="{
                active: (it.type === 'section' && !activeInlineKey && activeSection === it.key) || (it.type === 'action' && activeInlineKey === it.key),
              }"
              @click="onItemClick(it)"
            >
              <span class="hub-sub-mark" />
              <span>{{ it.label }}</span>
            </button>
            <button
              v-if="currentDevItems.length > 0"
              type="button"
              class="hub-dev-toggle"
              :class="{ open: showDevTools }"
              :aria-expanded="showDevTools"
              title="供写卡与排查故障使用的底层工具，普通游玩无需调整"
              @click="showDevTools = !showDevTools"
            >
              <span class="hub-dev-caret">{{ showDevTools ? '▾' : '▸' }}</span>
              <span>开发者调试工具</span>
              <span class="hub-dev-count">{{ currentDevItems.length }}</span>
            </button>
            <template v-if="showDevTools">
              <button
                v-for="it in currentDevItems"
                :key="`dev-${it.type}-${it.key}`"
                class="hub-sub-item hub-dev-item"
                :title="DEV_TOOL_HINTS[it.key] || it.label"
                :class="{
                  active: (it.type === 'section' && !activeInlineKey && activeSection === it.key) || (it.type === 'action' && activeInlineKey === it.key),
                }"
                @click="onItemClick(it)"
              >
                <span class="hub-sub-mark" />
                <span class="hub-dev-text">
                  <span>{{ it.label }}</span>
                  <span v-if="DEV_TOOL_HINTS[it.key]" class="hub-dev-hint">{{ DEV_TOOL_HINTS[it.key] }}</span>
                </span>
              </button>
            </template>
          </div>

          <!-- 版本与构建指纹:测试版/便携版指纹一致即两版同步 -->
          <div
            v-if="buildInfoText"
            class="hub-build-stamp"
            :title="'构建指纹 = 内嵌前端的内容哈希;两端一致即同步'"
          >{{ buildInfoText }}</div>
        </div>

        <!-- 右侧内容区:嵌入 SettingsModal(完整设置功能) -->
        <div ref="contentEl" class="sv-hub-content" @scroll="onContentScroll">
          <div v-if="switchingMode" class="sv-feedback info sv-hub-status" role="status">
            正在切换为{{ targetModeLabel }}…当前显示的可能仍是上一模式的设置。
          </div>
          <div v-if="store.settingsError" class="sv-feedback err sv-hub-status" role="alert">
            {{ store.settingsError }}
          </div>
          <h3 class="sv-hub-content-title">{{ activeLabel }}</h3>

          <!-- 原地内嵌工具面板（原 14 个二次弹窗全部无缝融入右侧工作区，不再跳出关闭综合设置） -->
          <div
            v-if="activeInlineComponent"
            class="sv-hub-inline-panel"
            :class="{ 'keep-foot': keepInlineFooter }"
          >
            <component :is="activeInlineComponent" :key="activeInlineKey" />
          </div>

          <!-- 纯动作域兜底引导视图 -->
          <div v-else-if="!activeDomainHasSection" class="sv-hub-action-stage">
            <p class="sv-note">
              当前模式（{{ targetModeLabel }}）下本分区包含以下工具入口；如需调整角色专属的提示词注入或用户设定，可点击上方切回「角色扮演」。
            </p>
            <div class="sv-hub-action-cards">
              <button
                v-for="act in currentActionItems"
                :key="act.key"
                type="button"
                class="sv-hub-action-card"
                @click="onItemClick(act)"
              >
                <span class="sv-hub-action-card-head">
                  <b>{{ act.label }}</b>
                </span>
                <span v-if="ACTION_DESCRIPTIONS[act.key]" class="sv-hub-action-card-desc">
                  {{ ACTION_DESCRIPTIONS[act.key] }}
                </span>
              </button>
            </div>
          </div>

          <!-- 嵌入原 SettingsModal 全部内容(单模式壳,按 activeSection 切换分区) -->
          <SettingsModal v-show="!activeInlineComponent && activeDomainHasSection" :active-section="activeSection" />
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.hub-sub-label { padding: var(--space-1-5) var(--space-2-5) var(--space-1); color: var(--sv-ink-faint); font-size: var(--text-xs); }
@media (max-width: 767px) { .hub-sub-label { display: none; } }
.sv-hub-nav { display: flex; flex-direction: column; }
.sv-hub-content-title { color: var(--sv-ink); }
.hub-build-stamp { margin-top: auto; flex: none; padding: var(--space-2) var(--space-2-5) var(--space-1); font-size: var(--text-2xs); line-height: 1.45; color: var(--sv-ink-faint); letter-spacing: 0.02em; user-select: text; word-break: break-all; border-top: var(--bw-thin) solid var(--sv-line); }
/* 二级导航(2026-09 两级结构):缩进 + 左侧细线区分层级。
   样式写在 scoped 内(MAINTENANCE D-5:新增组件样式禁止进 style.css)。 */
.hub-sub {
  margin: 2px 0 var(--space-2) var(--space-3);
  padding-left: var(--space-2-5);
  border-left: var(--bw-thin) solid var(--sv-line);
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: none;
}
.hub-sub-item {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  width: 100%;
  padding: 5px var(--space-2-5);
  border: var(--bw-thin) solid transparent;
  background: transparent;
  font-size: var(--text-sm);
  color: var(--sv-ink-dim);
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
  transition: background var(--dur-fast) var(--ease-standard), color var(--dur-fast) var(--ease-standard),
    border-color var(--dur-fast) var(--ease-standard);
}
.hub-sub-item:hover {
  background: var(--sv-white);
  border-color: var(--sv-pink);
  color: var(--sv-ink);
}
/* 当前分区用浅底与左侧标线，区别于一级功能域的整块深底。 */
.hub-sub-item.active {
  background: var(--sv-pink-light);
  color: var(--sv-ink);
  border-color: var(--sv-line-strong);
  box-shadow: inset 3px 0 0 var(--sv-pink-dark);
  font-weight: 700;
}
/* 工具项:虚线段标记 + 尾部箭头,提示「点开是独立面板」而非切换内容区 */
.hub-sub-mark {
  width: 8px;
  height: 2px;
  flex: none;
  background: var(--sv-ink-faint);
}
.hub-sub-item.active .hub-sub-mark { background: var(--sv-red); }
.hub-sub-item.tool .hub-sub-mark {
  background: repeating-linear-gradient(
    90deg,
    var(--sv-ink-faint) 0 2px,
    transparent 2px 4px
  );
}
.hub-sub-arrow {
  margin-left: auto;
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.hub-sub-badge {
  padding: 0 var(--space-1);
  border: var(--bw-thin) solid var(--sv-line-strong);
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.hub-dev-toggle {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  width: 100%;
  margin-top: var(--space-1-5);
  padding: 5px var(--space-2-5);
  border: var(--bw-thin) solid transparent;
  border-radius: var(--radius);
  background: transparent;
  color: var(--sv-ink-dim);
  font-size: var(--text-sm);
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
  position: relative;
  transition: background var(--dur-fast) var(--ease-standard), color var(--dur-fast) var(--ease-standard),
    border-color var(--dur-fast) var(--ease-standard);
}
.hub-dev-toggle::before {
  content: '';
  position: absolute;
  left: var(--space-2);
  right: var(--space-2);
  top: calc(var(--space-1) * -1);
  height: 1px;
  background: var(--sv-line);
  pointer-events: none;
}
.hub-dev-toggle:hover,
.hub-dev-toggle.open {
  background: var(--sv-white);
  border-color: var(--sv-pink);
  color: var(--sv-ink);
}
.hub-dev-caret {
  width: 8px;
  text-align: center;
  flex: none;
  font-size: 10px;
  line-height: 1;
  color: var(--sv-ink-faint);
}
.hub-dev-count {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: 10px;
  font-weight: 800;
}
.hub-dev-item {
  align-items: flex-start;
  padding-top: 6px;
  padding-bottom: 6px;
}
.hub-dev-item .hub-sub-mark {
  margin-top: 7px;
}
.hub-dev-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  white-space: normal;
}
.hub-dev-hint {
  font-size: 11px;
  line-height: 1.35;
  color: var(--sv-ink-faint);
  font-weight: 400;
}
.sv-hub-head-actions {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
}
.sv-hub-context-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-4);
  border-bottom: 1px solid var(--sv-line);
  background: var(--sv-surface-elevated);
}
.sv-hub-context-label {
  font-size: var(--text-2xs);
  font-weight: 800;
  letter-spacing: 0.08em;
  color: var(--sv-ink-soft);
}
.sv-hub-mode-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: var(--space-1);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
}
.sv-hub-mode-thumb {
  border-radius: calc(var(--radius) - 2px);
  background: var(--sv-pink-deep);
}
.sv-hub-mode-btn {
  position: relative;
  z-index: 1;
}
.sv-hub-mode-switch.has-thumb .sv-hub-mode-btn.sv-btn-on {
  background: transparent;
  border-color: transparent;
  color: var(--sv-accent-fg);
}
.sv-hub-inline-panel {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.sv-hub-inline-panel :deep(.sv-modal-mask) {
  position: static;
  inset: auto;
  z-index: auto;
  display: block;
  padding: 0;
  background: transparent;
  backdrop-filter: none;
  -webkit-backdrop-filter: none;
}
.sv-hub-inline-panel :deep(.sv-modal),
.sv-hub-inline-panel :deep(.sv-modal.sm),
.sv-hub-inline-panel :deep(.sv-modal.md),
.sv-hub-inline-panel :deep(.sv-modal.lg),
.sv-hub-inline-panel :deep(.sv-modal.pm-edit),
.sv-hub-inline-panel :deep(.sv-modal.macros-modal),
.sv-hub-inline-panel :deep(.wb-modal),
.sv-hub-inline-panel :deep(.kd-gal-shell) {
  position: static;
  width: 100%;
  max-width: none;
  height: auto;
  max-height: none;
  min-height: 0;
  border: 0;
  border-radius: 0;
  box-shadow: none;
  background: transparent;
  overflow: visible;
  padding: 0;
}
.sv-hub-inline-panel :deep(.sv-modal-head) {
  position: static;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
  padding: 0 0 var(--space-3);
  border-bottom: var(--bw-thin) solid var(--sv-line);
  margin-bottom: var(--space-3);
  background: transparent;
}
.sv-hub-inline-panel :deep(.sv-modal-head > h2),
.sv-hub-inline-panel :deep(.sv-modal-head > .sv-btn-square),
.sv-hub-inline-panel :deep(.kd-gal-head .kd-gal-title),
.sv-hub-inline-panel :deep(.kd-gal-head .kd-gal-close) {
  display: none;
}
.sv-hub-inline-panel :deep(.sv-modal-head:not(:has(> :not(h2):not(.sv-btn-square)))) {
  display: none;
}
.sv-hub-inline-panel :deep(.kd-gal-head) {
  padding: 0 0 var(--space-3);
  background: transparent;
}
.sv-hub-inline-panel :deep(.sv-modal-body) {
  padding: 0;
  overflow: visible;
  max-height: none;
}
.sv-hub-inline-panel:not(.keep-foot) :deep(.sv-modal-foot) {
  display: none;
}
.sv-hub-inline-panel.keep-foot :deep(.sv-modal-foot) {
  padding: var(--space-3) 0 0;
  margin-top: var(--space-3);
  border-top: var(--bw-thin) solid var(--sv-line);
  background: transparent;
}
.sv-hub-inline-panel.keep-foot :deep(.sv-modal-foot > .sv-btn.ghost) {
  display: none;
}
.sv-hub-context-hint {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.sv-hub-status {
  margin-bottom: var(--space-3);
}
.sv-hub-action-stage {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.sv-hub-action-cards {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
  gap: var(--space-3);
}
.sv-hub-action-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  padding: var(--space-3);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-white);
  text-align: left;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.sv-hub-action-card:hover {
  border-color: var(--sv-ink);
  background: var(--sv-pink-light);
}
.sv-hub-action-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.sv-hub-action-card-desc {
  font-size: var(--text-xs);
  line-height: var(--lh-body);
  color: var(--sv-ink-dim);
}
.sv-hub-mobile-dir-btn,
.sv-hub-mobile-title,
.sv-hub-mobile-catalog,
.sv-hub-mobile-quickbar {
  display: none;
}
.sv-hub-dir-count {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: 10px;
  font-weight: 800;
}
@media (max-width: 767px) {
  .sv-hub-head {
    gap: var(--space-2);
    padding: var(--space-2) var(--space-2-5);
  }
  .sv-hub-desktop-title,
  .sv-hub-context-bar,
  .sv-hub-context-hint,
  .sv-hub-top-label,
  .sv-hub-content-title,
  .sv-hub-nav > .sv-hub-nav-item,
  .hub-build-stamp {
    display: none !important;
  }
  .sv-hub-mobile-dir-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: none;
    white-space: nowrap;
    padding: 5px 10px;
    border-radius: 999px;
  }
  .sv-hub-mobile-title {
    display: block;
    flex: 1;
    min-width: 0;
    text-align: center;
    font-size: var(--text-sm);
    font-weight: 800;
    color: var(--sv-ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sv-hub-top-btn {
    padding: 5px 9px;
    min-width: 32px;
  }
  /* 手机端隐藏旧 .sv-hub-nav，改由上方自定义快捷菜单条承载高频直达 */
  .sv-hub-nav {
    display: none !important;
  }
  .sv-hub-mobile-quickbar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: var(--space-1-5) var(--space-2-5);
    border-bottom: var(--bw-thin) solid var(--sv-line);
    background: var(--sv-surface);
    overflow-x: auto;
    -webkit-overflow-scrolling: touch;
    scrollbar-width: none;
    flex: none;
  }
  .sv-hub-mobile-quickbar::-webkit-scrollbar {
    display: none;
  }
  .sv-hub-mq-chip {
    flex: none;
    white-space: nowrap;
    border-radius: 999px;
    padding: 5px 12px;
    font-size: var(--text-xs);
    border: var(--bw-thin) solid var(--sv-line-strong);
    background: var(--sv-surface-elevated);
    color: var(--sv-ink);
    cursor: pointer;
  }
  .sv-hub-mq-chip.active {
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg);
    border-color: var(--sv-pink-deep);
    font-weight: 700;
  }
  .sv-hub-mq-edit {
    color: var(--sv-ink-soft);
    background: transparent;
    border-style: dashed;
  }
  .sv-hub-content {
    padding: var(--space-3);
  }
  .sv-hub-mobile-catalog {
    display: flex;
    flex-direction: column;
    gap: var(--space-2-5);
    padding: 0 var(--space-3) var(--space-3);
    border-bottom: var(--bw-thin) solid var(--sv-line-strong);
    background: var(--sv-surface);
    max-height: 62vh;
    overflow-y: auto;
    flex: none;
  }
  .sv-hub-mc-sticky {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--sv-surface);
    padding: var(--space-2-5) 0 var(--space-2);
    border-bottom: var(--bw-thin) solid var(--sv-line);
  }
  .sv-hub-mc-mode {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .sv-hub-mc-seg {
    display: inline-flex;
    gap: 4px;
    margin-right: auto;
  }
  .sv-hub-mc-seg .sv-btn-on,
  .sv-hub-mc-mode > .sv-btn-on {
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg);
    border-color: var(--sv-pink-deep);
  }
  .sv-hub-mc-editor {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: var(--space-2) var(--space-2-5);
    border-radius: var(--radius);
    border: var(--bw-thin) solid var(--sv-line-strong);
    background: var(--sv-surface-elevated);
  }
  .sv-hub-mc-editor-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: var(--text-xs);
    font-weight: 700;
    color: var(--sv-ink);
  }
  .sv-hub-mc-editor-empty {
    font-size: var(--text-xs);
    color: var(--sv-ink-faint);
  }
  .sv-hub-mc-pinned-list {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .sv-hub-mc-pinned-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 6px 3px 10px;
    border-radius: 999px;
    background: var(--sv-pink-light);
    border: var(--bw-thin) solid var(--sv-pink-medium);
    font-size: var(--text-xs);
    color: var(--sv-ink);
  }
  .sv-hub-mc-pinned-name {
    font-weight: 700;
  }
  .sv-hub-mc-mini-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 999px;
    background: var(--sv-surface-elevated);
    color: var(--sv-ink);
    font-size: 12px;
    cursor: pointer;
  }
  .sv-hub-mc-mini-btn:disabled {
    opacity: 0.35;
  }
  .sv-hub-mc-groups {
    display: flex;
    flex-direction: column;
    gap: var(--space-2-5);
    padding-top: 2px;
  }
  .sv-hub-mc-head {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--text-xs);
    font-weight: 800;
    color: var(--sv-ink-soft);
    margin-bottom: 6px;
  }
  .sv-hub-mc-items {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .sv-hub-mc-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 5px 11px;
    border-radius: 999px;
    border: var(--bw-thin) solid var(--sv-line-strong);
    background: var(--sv-surface-elevated);
    color: var(--sv-ink);
    font-size: var(--text-xs);
    cursor: pointer;
  }
  .sv-hub-mc-chip.active,
  .sv-hub-mc-chip.pinned {
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg);
    border-color: var(--sv-pink-deep);
    font-weight: 700;
  }
  .sv-hub-mc-pin-mark {
    font-size: 11px;
    line-height: 1;
  }
}
</style>
