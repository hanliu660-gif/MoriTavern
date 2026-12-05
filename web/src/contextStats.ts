// 上下文健康度与按模式智能推荐纯函数（优化面板）：
// 缓存命中率计算（ChatTopbar 与 OptimizeModal 共用）+ 按模式动态上下文体检推荐。
import type { TokenUsage, RuntimeSettingsPatch } from './api';

/**
 * 当前请求的 prompt 缓存命中率:缓存命中 token ÷ prompt token(DeepSeek 等提供商);
 * 无缓存字段(prompt_tokens 为 0 或未返回)时为 null(不显示)。
 */
export function computeHitRate(u: TokenUsage | null | undefined): number | null {
  if (!u || !u.prompt_tokens) return null;
  const hit = u.prompt_cache_hit_tokens ?? 0;
  const miss = u.prompt_cache_miss_tokens ?? 0;
  // 上游未返回缓存字段(hit=0 且 miss=0)时返回 null,避免显示误导性的 0%
  if (hit <= 0 && miss <= 0) return null;
  return Math.min(100, Math.round((hit / u.prompt_tokens) * 100));
}

/** 推荐设置项(一键套用:勾选后合并进 RuntimeSettingsPatch) */
export interface RecommendedSetting {
  key: keyof RuntimeSettingsPatch;
  label: string;
  value: RuntimeSettingsPatch[keyof RuntimeSettingsPatch];
  desc: string;
}

/** 动态智能体检项：区分角色扮演 vs 任务模式，并标明当前是否已达标 */
export interface SmartRecommendationItem {
  id: string;
  /** 对应的 RuntimeSettingsPatch 键；缓存护盾项为 null（走专用 /api/diagnostics/cache-guard） */
  settingKey: keyof RuntimeSettingsPatch | null;
  value?: RuntimeSettingsPatch[keyof RuntimeSettingsPatch];
  label: string;
  desc: string;
  alreadyOptimal: boolean;
  currentHint: string;
}

export interface SmartRecommendSnapshot {
  cacheGuardEnabled: boolean;
  mvuVarsPosition: string;
  maxContextTokens: number;
  authorizationMode: string;
  maxToolRounds: number;
}

/** 兼容保留的静态推荐项（移除了会把大窗口砍小的 64K 项） */
export const RECOMMENDED_SETTINGS: RecommendedSetting[] = [
  {
    key: 'mvu_vars_position',
    label: '变量状态注入用户消息尾部',
    value: 'user_tail',
    desc: 'mvu 状态块放到最新用户消息尾部，变量更新不污染 system + 早期历史，前缀缓存友好',
  },
  {
    key: 'authorization_mode',
    label: '授权模式：宽松',
    value: 'loose',
    desc: '严格=读/写/删文件都需授权；宽松=读/写放行、删需授权；放行=仅系统路径写删需授权',
  },
  {
    key: 'max_tool_rounds',
    label: '聊天 AGENT 工具轮次上限 32',
    value: 32,
    desc: '聊天 AGENT 模式工具循环轮次上限（默认 32）；任务模式已取消默认轮次限制',
  },
  {
    key: 'max_context_tokens',
    label: '上下文窗口提升至 128K',
    value: 131072,
    desc: '避免过早截断长剧情上下文（仅在当前窗口小于 128K 时建议提升，绝不缩减更大窗口）',
  },
];

/** 按当前模式实时体检，只给出真正相关的建议，并标明已达标项 */
export function buildSmartRecommendations(
  appMode: 'roleplay' | 'task',
  snap: SmartRecommendSnapshot,
): SmartRecommendationItem[] {
  if (appMode === 'roleplay') {
    const ctxK = Math.round((snap.maxContextTokens || 0) / 1024);
    return [
      {
        id: 'cache_guard',
        settingKey: null,
        label: '开启通用缓存护盾（全预设前缀保护）',
        desc: '自动将动态触发世界书尾置、滑动深度正则按步长分桶，避免每轮打穿 DeepSeek/Gemini 前缀缓存',
        alreadyOptimal: snap.cacheGuardEnabled,
        currentHint: snap.cacheGuardEnabled ? '已开启' : '未开启',
      },
      {
        id: 'mvu_vars_position',
        settingKey: 'mvu_vars_position',
        value: 'user_tail',
        label: '变量状态注入用户消息尾部',
        desc: '角色卡带 MVU 状态变量时放尾部，避免每轮变量变化污染 system 前缀缓存',
        alreadyOptimal: snap.mvuVarsPosition === 'user_tail',
        currentHint: snap.mvuVarsPosition === 'user_tail' ? '已在尾部' : '当前在 system 头部',
      },
      {
        id: 'max_context_tokens',
        settingKey: 'max_context_tokens',
        value: 131072,
        label: '上下文窗口至少 128K',
        desc: '长剧情不易被提前裁剪；若你已设为 200K / 1M 则保持不变，绝不往下缩减',
        alreadyOptimal: snap.maxContextTokens >= 131072,
        currentHint: ctxK > 0 ? `当前 ${ctxK}K` : '未设置',
      },
    ];
  }
  const ctxK = Math.round((snap.maxContextTokens || 0) / 1024);
  return [
    {
      id: 'authorization_mode',
      settingKey: 'authorization_mode',
      value: 'loose',
      label: '任务授权模式：宽松',
      desc: '读/写自动放行，仅删除文件需人工确认，减少反复弹窗打断',
      alreadyOptimal: snap.authorizationMode !== 'strict',
      currentHint: `当前：${snap.authorizationMode || '未设'}`,
    },
    {
      id: 'max_tool_rounds',
      settingKey: 'max_tool_rounds',
      value: 32,
      label: '聊天 AGENT 工具轮次上限 ≥ 32',
      desc: '避免复杂多步工具调用过早触达轮次上限',
      alreadyOptimal: snap.maxToolRounds >= 32,
      currentHint: `当前 ${snap.maxToolRounds} 轮`,
    },
    {
      id: 'max_context_tokens',
      settingKey: 'max_context_tokens',
      value: 131072,
      label: '上下文窗口至少 128K',
      desc: '代码检索与长任务输出更从容（不会缩减已有的更大窗口）',
      alreadyOptimal: snap.maxContextTokens >= 131072,
      currentHint: ctxK > 0 ? `当前 ${ctxK}K` : '未设置',
    },
  ];
}

/** 勾选项合并为设置 patch:仅含勾选键,值取推荐值(按数组顺序,重复键后者覆盖) */
export function buildRecommendedPatch(selected: RecommendedSetting[]): RuntimeSettingsPatch {
  const patch: RuntimeSettingsPatch = {};
  for (const s of selected) {
    (patch as Record<string, unknown>)[s.key] = s.value;
  }
  return patch;
}

/** 压缩触发判定结果:占比 + 是否需要压缩 */
export interface CompactionNeed {
  ratio: number | null;
  shouldCompress: boolean;
}

export function computeCompactionNeed(
  contextTokens: number,
  maxContextTokens: number,
  threshold: number,
): CompactionNeed {
  if (!maxContextTokens || !contextTokens || contextTokens < 0) {
    return { ratio: null, shouldCompress: false };
  }
  const ratio = Math.min(1, contextTokens / maxContextTokens);
  const within = threshold >= 0.5 && threshold <= 0.95;
  return { ratio, shouldCompress: within && ratio >= threshold };
}
