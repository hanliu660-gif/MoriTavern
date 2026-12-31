// @vitest-environment happy-dom
// 明暗档 × 四套插画主题 × 动效档 的切换回归。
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

describe('明暗档 × 四套插画主题 × 动效档切换', () => {
  beforeEach(async () => {
    localStorage.clear();
    clearAutoDarkMode();
    setMotionMode('full');
    setPalette(DEFAULT_PALETTE_ID);
    setThemeMode('light');
    await settle();
  });

  it('默认使用暮海，浅色也挂载插画材质', () => {
    expect(DEFAULT_PALETTE_ID).toBe('dusk');
    expect(paletteId.value).toBe('dusk');
    expect(html().hasAttribute('data-theme')).toBe(false);
    expect(html().getAttribute('data-palette')).toBe('dusk');
    expect(html().hasAttribute('data-illustrated')).toBe(true);
  });

  it('从五个旧主题切换到对应插画主题，只保存新标识，保持明暗偏好', async () => {
    for (const mode of ['light', 'dark'] as const) {
      setThemeMode(mode);
      for (const [legacy, id] of Object.entries({
        mori: 'lodge', synth: 'dusk', clay: 'celadon-matte', aqua: 'lagoon', glass: 'lagoon',
      })) {
        selectPalette(legacy);
        await settle();
        expect(paletteId.value).toBe(id);
        expect(html().getAttribute('data-palette')).toBe(id);
        expect(html().hasAttribute('data-illustrated')).toBe(true);
        expect(localStorage.getItem('kedai.palette.v1')).toBe(id);
        expect(isDark.value).toBe(mode === 'dark');
      }
    }
  });

  it('更早版本的配色直接迁移，未知值回退到暮海', () => {
    expect(resolvePaletteId('default')).toBe('lodge');
    expect(resolvePaletteId('aurora')).toBe('lagoon');
    expect(resolvePaletteId('mist')).toBe('lagoon');
    expect(resolvePaletteId('iris')).toBe('celadon-matte');
    expect(resolvePaletteId('celadon')).toBe('celadon-matte');
    expect(resolvePaletteId('sage')).toBe('celadon-matte');
    expect(resolvePaletteId('amber')).toBe('lodge');
    expect(resolvePaletteId('oled')).toBe('dusk');
    expect(resolvePaletteId('proun')).toBe('dusk');
    expect(resolvePaletteId('unknown-xyz')).toBe('dusk');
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

  it('四套主题共用同一份材质，切换无需重新加载', async () => {
    const first = loadThemeWorldCss();
    selectPalette('lodge');
    expect(loadThemeWorldCss()).toBe(first);
    await expect(first).resolves.toBeUndefined();
  });
});

describe('四套插画主题', () => {
  it('八种明暗组合都能选择、保存并加载材质', async () => {
    for (const id of ['dusk', 'lagoon', 'lodge', 'celadon-matte']) {
      for (const mode of ['light', 'dark'] as const) {
        setThemeMode(mode);
        selectPalette(id);
        await settle();
        expect(html().getAttribute('data-palette')).toBe(id);
        expect(localStorage.getItem('kedai.palette.v1')).toBe(id);
        expect(isDark.value).toBe(mode === 'dark');
        await expect(loadThemeWorldCss()).resolves.toBeUndefined();
      }
    }
    setPalette(DEFAULT_PALETTE_ID);
    setThemeMode('light');
  });
});
