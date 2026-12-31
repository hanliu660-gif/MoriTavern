// 新手教程与设置导航共享的键和完成状态。

/** 首启引导完成标记键:无此键 = 第一次使用(损坏值按未走过处理,只会多弹一次) */
export const ONBOARDING_KEY = 'kedai.onboarding.v1';

/**
 * 设置分区键(单一来源,与阅读器的 settingsRoutes 对齐,由 `tools/check-tutorial.mjs` 校验)。
 */
export type SettingsSectionKey =
  | 'api' | 'connections' | 'quickReplies' | 'tutorial' | 'embedding'
  | 'prompt' | 'userPersona' | 'imageGen' | 'tts'
  | 'extensions'
  | 'data' | 'sync' | 'transfer' | 'storage'
  | 'ui'
  | 'updates' | 'about'
  /** 已退役分区键(2026-11-07 并入 api,保留联合以兼容旧深链接重定向) */
  | 'model';

/** 独立面板型跳转落点(由阅读器移交给 App 的独立弹窗) */
export type TutorialPanelKey = 'importBundle' | 'memory' | 'groupChat' | 'phoneSim' | 'scripts';

/** 一个跳转落点:分区 or 独立面板 */
export type SettingsNavRequest =
  | { readonly kind: 'section'; readonly section: SettingsSectionKey }
  | { readonly kind: 'panel'; readonly panel: TutorialPanelKey };

/**
 * panel 键 → 该独立面板在 store 里的开关名(与 `web/src/modals.ts` 同源,由 check-tutorial R7 校验)。
 */
export const PANEL_STORE_FLAG: Record<
  TutorialPanelKey,
  'importBundleOpen' | 'memoryOpen' | 'groupChatOpen' | 'phoneSimOpen' | 'scriptsOpen'
> = {
  importBundle: 'importBundleOpen',
  memory: 'memoryOpen',
  groupChat: 'groupChatOpen',
  phoneSim: 'phoneSimOpen',
  scripts: 'scriptsOpen',
};

export type TutorialStepId = 'r-card' | 's-api' | 'r-preset' | 'r-memory' | 's-sync';

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem?(key: string): void;
}

export interface OnboardingState {
  version: 1;
  done: true;
  completedAt: string;
}

export function readOnboarding(storage: StorageLike): OnboardingState | null {
  try {
    const stored: unknown = JSON.parse(storage.getItem(ONBOARDING_KEY) ?? 'null');
    if (!stored || typeof stored !== 'object') return null;
    const state = stored as Partial<OnboardingState>;
    if (state.done !== true) return null;
    return {
      version: 1,
      done: true,
      completedAt: typeof state.completedAt === 'string' ? state.completedAt : '',
    };
  } catch {
    return null;
  }
}

// 供浏览器用户主动回看，刷新普通入口时仍尊重之前的完成状态。
export function consumeTutorialLink(href: string, replace: (path: string) => void): boolean {
  const url = new URL(href);
  if (url.searchParams.get('tutorial') !== '1') return false;
  url.searchParams.delete('tutorial');
  try {
    replace(url.pathname + url.search + url.hash);
  } catch {
    // 隐私窗口可能限制地址改写，不影响用户此次查看。
  }
  return true;
}

export function shouldShowOnboarding(storage: StorageLike): boolean {
  return readOnboarding(storage) === null;
}

export function writeOnboarding(storage: StorageLike, options: { completedAt?: string } = {}): void {
  const state: OnboardingState = {
    version: 1,
    done: true,
    completedAt: options.completedAt ?? new Date().toISOString(),
  };
  try {
    storage.setItem(ONBOARDING_KEY, JSON.stringify(state));
  } catch {
    // 隐私浏览模式可能禁用本地存储，仍允许用户继续。
  }
}

export function buildTutorialPlan(): TutorialStepId[] {
  return ['r-card', 's-api'];
}

export const OPTIONAL_TUTORIAL = ['r-preset', 'r-memory', 's-sync'] as const satisfies readonly TutorialStepId[];
