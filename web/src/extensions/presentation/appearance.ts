import { imageType } from '../assets';
import type { ButtonSpec, PanelSpec, UiPresentation } from '../contract';

const FONT_FAMILIES = {
  system: 'system-ui, sans-serif',
  serif: '"Source Han Serif SC", "Noto Serif CJK SC", "Songti SC", "SimSun", serif',
  'sans-serif': '"PingFang SC", "Microsoft YaHei", sans-serif',
  monospace: 'ui-monospace, "Cascadia Mono", monospace',
};
const COLORS = ['background', 'surface', 'text', 'accent', 'button', 'buttonText'] as const;
const HEX = /^#[a-fA-F0-9]{6}$/;

/** 只渲染宿主从本包生成的图片。按同一资源规则复核声明与内容类型。 */
export function imageOf(item: UiPresentation, path?: string): string | undefined {
  if (!path || !Object.prototype.hasOwnProperty.call(item.assets, path)) return;
  const value = item.assets[path];
  if (typeof value !== 'string' || value.length > 2_796_240) return;
  const head = /^data:(image\/(?:png|jpeg|webp));base64,/.exec(value);
  if (head && imageType(path, value.slice(head[0].length)) === head[1]) return value;
}

/** 固定的属性集合和字体表。任何无效的必填颜色或字体都令整套样式退回原生。 */
export function paletteVars(item: UiPresentation, dark: boolean): Record<string, string> {
  const theme = item.view.theme;
  if (!theme || !Object.prototype.hasOwnProperty.call(FONT_FAMILIES, theme.font)) return {};
  const palette = dark ? theme.dark : theme.light;
  if (!palette || !COLORS.every(key => typeof palette[key] === 'string' && HEX.test(palette[key]))) return {};
  const image = imageOf(item, palette.image);
  const decoration = imageOf(item, palette.decoration);
  const radius = theme.radius;
  return {
    '--mp-bg': palette.background, '--mp-surface': palette.surface, '--mp-text': palette.text,
    '--mp-accent': palette.accent, '--mp-button': palette.button, '--mp-button-text': palette.buttonText,
    '--mp-font': FONT_FAMILIES[theme.font],
    '--mp-radius': typeof radius === 'number' && Number.isInteger(radius) && radius >= 0 && radius <= 32
      ? String(radius) + 'px' : '10px',
    '--mp-image': image ? 'url("' + image + '")' : 'none',
    '--mp-decoration': decoration ? 'url("' + decoration + '")' : 'none',
  };
}

export function distinctButtons(buttons: readonly ButtonSpec[]): ButtonSpec[] {
  const distinct = new Map<string, ButtonSpec>();
  for (const item of buttons) if (!distinct.has(item.id)) distinct.set(item.id, item);
  return [...distinct.values()];
}

export function availableButtons(item: UiPresentation, dialog?: PanelSpec): ButtonSpec[] {
  if (dialog) return distinctButtons(dialog.buttons ?? []);
  return distinctButtons([...item.view.buttons, ...item.view.shortcuts]);
}
