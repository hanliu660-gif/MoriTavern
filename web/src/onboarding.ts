// 首启引导(新手教程 v2)的机制层:偏好/完成标记的存储层 + 精简 6 步启航步骤表纯函数。
// 单独成根级模块(L1,零依赖):
//   ① 判定与存储逻辑能在纯 node 环境单测(注入 StorageLike);
//   ② `SettingsSectionKey` 的单一来源放这里(L2/L3 共享,避免反向依赖)。
// 本文件不含面向用户的文案(文案单一来源在 `utils/tutorialCopy.ts`)。

/** 首启引导完成标记键:无此键 = 第一次使用(损坏值按未走过处理,只会多弹一次) */
export const ONBOARDING_KEY = 'kedai.onboarding.v1';
/** 启动默认模式锁定键（缺省 = 记住上次；升至 v2 以自动退役旧版首启引导留下的强锁） */
export const DEFAULT_APP_MODE_KEY = 'kedai.default-app-mode.v2';

/** 顶层运行模式(与 task store 的 appMode 同域) */
export type AppMode = 'roleplay' | 'task';

/**
 * 设置分区键(单一来源,与 SettingsHub 的 domains 导航表一致,由 `tools/check-tutorial.mjs` 校验)。
 */
export type SettingsSectionKey =
  | 'api' | 'connections' | 'routeGuard' | 'mcp' | 'embedding'
  | 'prompt' | 'userPersona' | 'imageGen' | 'tts'
  | 'agent' | 'flow' | 'exec' | 'coding' | 'literary' | 'vision'
  | 'data' | 'sync'
  | 'ui'
  | 'updates' | 'about'
  /** 已退役分区键(2026-11-07 并入 api,保留联合以兼容旧深链接重定向) */
  | 'model';

/** 教程覆盖范围:quickstart = 酒馆极速起飞5步;both = 双模式全览;preferred = 仅看所选模式;none = 跳过 */
export type TutorialScope = 'quickstart' | 'both' | 'preferred' | 'none';

/** 独立面板型跳转落点(与 SettingsHub action key 对齐) */
export type TutorialPanelKey = 'importBundle' | 'assets' | 'memory' | 'groupChat' | 'phoneSim' | 'scripts';

/** 一个跳转落点:分区 or 独立面板 */
export type SettingsNavRequest =
  | { readonly kind: 'section'; readonly section: SettingsSectionKey }
  | { readonly kind: 'panel'; readonly panel: TutorialPanelKey };

/**
 * panel 键 → 该独立面板在 store 里的开关名(与 `web/src/modals.ts` 同源,由 check-tutorial R7 校验)。
 */
export const PANEL_STORE_FLAG: Record<
  TutorialPanelKey,
  'importBundleOpen' | 'assetsOpen' | 'memoryOpen' | 'groupChatOpen' | 'phoneSimOpen' | 'scriptsOpen'
> = {
  importBundle: 'importBundleOpen',
  assets: 'assetsOpen',
  memory: 'memoryOpen',
  groupChat: 'groupChatOpen',
  phoneSim: 'phoneSimOpen',
  scripts: 'scriptsOpen',
};

/**
 * 精简启航教程步骤 id(2026-12 v2 重构 + 极速起飞 5 步):
 *   q-* 快速玩酒馆 5 步速通(导卡/导预设/填 API/插件/正则);
 *   r-* 角色扮演专属;t-* 任务模式专属;s-* 双模式共用的核心基座(仅在首条分支讲一次)。
 */
export type TutorialStepId =
  | 'q-card' | 'q-preset' | 'q-api' | 'q-plugin' | 'q-regex'
  | 'r-start' | 'r-display' | 'r-memory' | 'r-play'
  | 't-start' | 't-board' | 't-flow'
  | 's-api' | 's-sync' | 's-android-exec';

/** 存储接口(注入式;浏览器传 localStorage,单测传内存实现) */
export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem?(key: string): void;
}

/** 首启引导的落盘状态 */
export interface OnboardingState {
  version: 1;
  done: true;
  preferredMode: AppMode;
  tutorials: AppMode[];
  completedAt: string;
}

function isAppMode(v: unknown): v is AppMode {
  return v === 'roleplay' || v === 'task';
}

function mergeBranches(a: readonly AppMode[], b: readonly AppMode[]): AppMode[] {
  const out: AppMode[] = [];
  for (const v of [...a, ...b]) {
    if (!out.includes(v)) out.push(v);
  }
  return out;
}

export function readOnboarding(storage: StorageLike): OnboardingState | null {
  let raw: string | null;
  try {
    raw = storage.getItem(ONBOARDING_KEY);
  } catch {
    return null;
  }
  if (!raw) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== 'object') return null;
  const o = parsed as Partial<OnboardingState>;
  if (o.done !== true) return null;
  return {
    version: 1,
    done: true,
    preferredMode: isAppMode(o.preferredMode) ? o.preferredMode : 'roleplay',
    tutorials: Array.isArray(o.tutorials) ? mergeBranches([], o.tutorials.filter(isAppMode)) : [],
    completedAt: typeof o.completedAt === 'string' ? o.completedAt : '',
  };
}

export function shouldShowOnboarding(storage: StorageLike): boolean {
  return readOnboarding(storage) === null;
}

export function writeOnboarding(
  storage: StorageLike,
  patch: { preferredMode: AppMode; tutorials: readonly AppMode[]; completedAt?: string },
): void {
  const prev = readOnboarding(storage);
  const state: OnboardingState = {
    version: 1,
    done: true,
    preferredMode: patch.preferredMode,
    tutorials: mergeBranches(prev?.tutorials ?? [], patch.tutorials),
    completedAt: patch.completedAt ?? new Date().toISOString(),
  };
  try {
    storage.setItem(ONBOARDING_KEY, JSON.stringify(state));
  } catch {
    /* 忽略 */
  }
}

export function readDefaultAppMode(storage: StorageLike): AppMode | null {
  try {
    const v = storage.getItem(DEFAULT_APP_MODE_KEY);
    return isAppMode(v) ? v : null;
  } catch {
    return null;
  }
}

export function writeDefaultAppMode(storage: StorageLike, mode: AppMode | null): void {
  try {
    if (mode === null) {
      if (typeof storage.removeItem === 'function') storage.removeItem(DEFAULT_APP_MODE_KEY);
      else storage.setItem(DEFAULT_APP_MODE_KEY, '');
    } else {
      storage.setItem(DEFAULT_APP_MODE_KEY, mode);
    }
  } catch {
    /* 忽略 */
  }
}

export function resolveLaunchMode(preference: AppMode | null, stickyRaw: string | null): AppMode {
  if (preference === 'roleplay' || preference === 'task') return preference;
  return stickyRaw === 'task' ? 'task' : 'roleplay';
}

/** 共同基座段:连上主/副模型 + 多端同步(Android 额外释放执行器等级) */
function sharedSteps(isAndroid: boolean): TutorialStepId[] {
  const steps: TutorialStepId[] = ['s-api', 's-sync'];
  if (isAndroid) steps.push('s-android-exec');
  return steps;
}

/** 角色扮演精简启航(桌面 6 步 / Android 7 步) */
function roleplaySteps(includeShared: boolean, isAndroid: boolean): TutorialStepId[] {
  const steps: TutorialStepId[] = ['r-start'];
  if (includeShared) steps.push(...sharedSteps(isAndroid));
  steps.push('r-display', 'r-memory', 'r-play');
  return steps;
}

/** 任务模式精简启航(桌面 5 步 / Android 6 步) */
function taskSteps(includeShared: boolean, isAndroid: boolean): TutorialStepId[] {
  const steps: TutorialStepId[] = ['t-start'];
  if (includeShared) steps.push(...sharedSteps(isAndroid));
  steps.push('t-board', 't-flow');
  return steps;
}

/** 快速玩酒馆 5 步起飞（只讲导卡、导预设、填 API、插件在哪装、正则在哪改） */
const QUICKSTART_STEPS: readonly TutorialStepId[] = [
  'q-card',
  'q-preset',
  'q-api',
  'q-plugin',
  'q-regex',
];

export function buildTutorialPlan(opts: {
  preference: AppMode;
  scope: TutorialScope;
  isAndroid: boolean;
}): TutorialStepId[] {
  if (opts.scope === 'none') return [];
  if (opts.scope === 'quickstart') return [...QUICKSTART_STEPS];
  const roleplayFirst = opts.preference === 'roleplay';
  const first = roleplayFirst
    ? roleplaySteps(true, opts.isAndroid)
    : taskSteps(true, opts.isAndroid);
  if (opts.scope === 'preferred') return first;
  const second = roleplayFirst
    ? taskSteps(false, opts.isAndroid)
    : roleplaySteps(false, opts.isAndroid);
  return [...first, ...second];
}

export function planBranches(scope: TutorialScope, preference: AppMode): AppMode[] {
  if (scope === 'none') return [];
  if (scope === 'quickstart') return ['roleplay'];
  if (scope === 'preferred') return [preference];
  return [preference, preference === 'roleplay' ? 'task' : 'roleplay'];
}
