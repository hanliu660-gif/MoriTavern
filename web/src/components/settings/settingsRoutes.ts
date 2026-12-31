import type { HealthInfo } from '../../api/health';
import type { SettingsSectionKey } from '../../onboarding';

export type SectionKey = SettingsSectionKey;

// 旧的同步链接和导入面板仍可直接定位。外层导航只显示父项。
export const dataTabs = {
  data: '本机备份', sync: '多端同步', transfer: '导入导出', storage: '存储管理',
} as const satisfies Partial<Record<SectionKey, string>>;
export type DataTab = keyof typeof dataTabs;
export function isDataTab(key: string): key is DataTab {
  return Object.prototype.hasOwnProperty.call(dataTabs, key);
}

// 可挂载业务分区的白名单。目录中另有不对应表单的按钮，不能直接用全部菜单项校验。
export const sectionItems = {
  api: 'connections', connections: 'connections', model: 'connections',
  quickReplies: 'quickReplies', tutorial: 'tutorial', embedding: 'embedding', prompt: 'preset', userPersona: 'mask',
  imageGen: 'imageGen', tts: 'voice', extensions: 'extensions',
  data: 'data', sync: 'data', transfer: 'data', storage: 'data',
  ui: 'ui', updates: 'updates', about: 'about',
} as const satisfies Record<SectionKey, string>;
export function isModelTab(key: string): key is 'api' | 'connections' {
  return key === 'api' || key === 'connections';
}
export function resolveSectionKey(key: string): SectionKey | null {
  if (!Object.hasOwn(sectionItems, key)) return null;
  return key === 'model' ? 'api' : key as SectionKey;
}

export function formatBuildInfoText(b: HealthInfo | null): string {
  if (!b?.version) return '';
  const ver = b.web_patch_version ? `v${b.web_patch_version} (热补丁)` : `v${b.version}`;
  const time = b.build_time
    ? new Date(Number(b.build_time) * 1000).toLocaleString('zh-CN', { hour12: false })
    : '未知时间';
  return `${ver} · 构建 ${time} · 指纹 ${b.build_id ? b.build_id.slice(0, 8) : '--------'}`;
}
