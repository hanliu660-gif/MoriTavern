// 综合设置导航元数据与模式过滤表（自 SettingsHub.vue 拆分；domains 本体保留在 SettingsHub.vue 以满足 check-tutorial.mjs 行契约）。
import type { HealthInfo } from '../../api/health';
import type { SettingsSectionKey } from '../../onboarding';

export type SectionKey = SettingsSectionKey;

export type HubItem =
  | { type: 'section'; key: SectionKey; label: string }
  | { type: 'action'; key: string; label: string; run: () => void };

export interface Domain {
  key: string;
  label: string;
  dot: string;
  items: HubItem[];
}

export const ROLEPLAY_ONLY: ReadonlySet<SectionKey> = new Set<SectionKey>([
  'prompt',
  'userPersona',
  'imageGen',
  'tts',
]);

export const TASK_ONLY: ReadonlySet<SectionKey> = new Set<SectionKey>([
  'agent',
  'flow',
  'mcp',
  'exec',
  'coding',
  'literary',
  'vision',
]);

export const ROLEPLAY_ONLY_ACTIONS: ReadonlySet<string> = new Set([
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

export const ACTION_DESCRIPTIONS: Partial<Record<string, string>> = {
  importBundle: '批量导入或导出技能、执行流程、世界书与配置包（任务模式自动过滤角色专属段）。',
  assets: '统一管理技能、自定义流程、插件与预设正则等资产。',
};

export const DEV_TOOL_KEYS: ReadonlySet<string> = new Set([
  'optimize',
  'prompts',
  'contracts',
  'macros',
  'events',
]);

export const DEV_TOOL_HINTS: Readonly<Record<string, string>> = {
  optimize: '底层上下文与性能调优参数',
  prompts: '兼容旧版 6 层静态提示词（新用户请用「提示词注入」）',
  contracts: '约束 AI 输出格式的底层规则（写卡/插件作者用）',
  macros: '测试 {{user}} / {{char}} 等模板变量替换结果',
  events: '实时查看前后端事件总线触发日志（排查故障用）',
};

export const RETIRED_SECTION_ALIAS: Partial<Record<string, SectionKey>> = { model: 'api' };

export function resolveSectionKey(key: string): string {
  return RETIRED_SECTION_ALIAS[key] ?? key;
}

export function formatBuildInfoText(b: HealthInfo | null): string {
  if (!b?.version) return '';
  const ver = b.web_patch_version ? `v${b.web_patch_version} (热补丁)` : `v${b.version}`;
  const time = b.build_time
    ? new Date(Number(b.build_time) * 1000).toLocaleString('zh-CN', { hour12: false })
    : '未知时间';
  return `${ver} · 构建 ${time} · 指纹 ${b.build_id ? b.build_id.slice(0, 8) : '--------'}`;
}
