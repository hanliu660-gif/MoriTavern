// @vitest-environment happy-dom
// 明暗档 × 六大世界观 × 动效档 的切换回归（2026-12-05 六大跨次元世界观升级）。
import { beforeEach, describe, expect, it } from 'vitest';
import {
  clearAutoDarkMode,
  isDark,
  motionMode,
  paletteId,
  selectPalette,
  setMotionMode,
  setPalette,
  setThemeMode,
  themeMode,
} from '../theme';
import { DEFAULT_PALETTE_ID, resolvePaletteId } from './palettes';
import { loadThemeWorldCss } from './worlds';

const html = (): HTMLElement => document.documentElement;

async function settle(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

describe('明暗档 × 六大世界观 × 动效档切换', () => {
  beforeEach(async () => {
    localStorage.clear();
    clearAutoDarkMode();
    setMotionMode('full');
    setPalette(DEFAULT_PALETTE_ID);
    setThemeMode('light');
    await settle();
  });

  it('默认世界观为森屿木屋(mori)，浅色下不挂 data-theme 与 data-palette', () => {
    expect(DEFAULT_PALETTE_ID).toBe('mori');
    expect(paletteId.value).toBe('mori');
    expect(html().hasAttribute('data-theme')).toBe(false);
    expect(html().hasAttribute('data-palette')).toBe(false);
  });

  it('浅色与深色下可自由切换任意非默认世界观(synth/clay/aqua/glass)', async () => {
    for (const id of ['synth', 'clay', 'aqua', 'glass']) {
      selectPalette(id);
      await settle();
      expect(html().getAttribute('data-palette')).toBe(id);
      expect(localStorage.getItem('kedai.palette.v1')).toBe(id);
    }

    setThemeMode('dark');
    await settle();
    expect(isDark.value).toBe(true);
    expect(html().getAttribute('data-theme')).toBe('dark');
    expect(html().getAttribute('data-palette')).toBe('glass');

    selectPalette('mori');
    await settle();
    expect(html().getAttribute('data-theme')).toBe('dark');
    expect(html().hasAttribute('data-palette')).toBe(false);
  });

  it('旧版本配色 ID 平滑迁移到新世界观', () => {
    expect(resolvePaletteId('default')).toBe('mori');
    expect(resolvePaletteId('aurora')).toBe('glass');
    expect(resolvePaletteId('mist')).toBe('glass');
    expect(resolvePaletteId('iris')).toBe('clay');
    expect(resolvePaletteId('celadon')).toBe('mori');
    expect(resolvePaletteId('sage')).toBe('mori');
    expect(resolvePaletteId('amber')).toBe('mori');
    expect(resolvePaletteId('oled')).toBe('synth');
    expect(resolvePaletteId('proun')).toBe('synth');
    expect(resolvePaletteId('unknown-xyz')).toBe('mori');
  });

  it('动效档位切换即时写入 data-motion 与 localStorage', () => {
    setMotionMode('reduced');
    expect(motionMode.value).toBe('reduced');
    expect(html().getAttribute('data-motion')).toBe('reduced');
    expect(localStorage.getItem('kedai.motion.v1')).toBe('reduced');

    setMotionMode('full');
    expect(html().hasAttribute('data-motion')).toBe(false);
    expect(localStorage.getItem('kedai.motion.v1')).toBe('full');
  });

  it('切回跟随系统在浅色环境下清掉 data-theme', async () => {
    setThemeMode('dark');
    await settle();
    expect(themeMode.value).toBe('dark');
    setThemeMode('system');
    await settle();
    expect(html().hasAttribute('data-theme')).toBe(false);
  });

  it('loadThemeWorldCss 对合法与未知世界观均安全幂等解析', async () => {
    await expect(loadThemeWorldCss('glass')).resolves.toBeUndefined();
    await expect(loadThemeWorldCss('proun')).resolves.toBeUndefined();
    await expect(loadThemeWorldCss('unknown-world')).resolves.toBeUndefined();
  });
});
