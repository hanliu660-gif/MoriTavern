// darkTokens.ts — 暗黑模式设计令牌单一真相源（SSOT）
//
// 契约保证（R3 主题声明层并轨 + 2026-12-05 方案 A/D 升级）：
// 1. 本字典是暗黑模式所有 CSS 变量（--sv-* / --shadow-*）的唯一事实源；
// 2. web/src/styles/tokens.css 中的 :root[data-theme='dark'] 由 tools/generate-tokens.mjs 同源生成；
// 3. styles/darkContrast.test.ts 维持同源双向与 WCAG AA 对比度校验。

export const DARK_THEME_TOKENS: Record<string, string> = {
  /* ===== 基底:丝绒暖炭(方案 A 默认暗色 —— 告别冷青灰与暖铜打架) ===== */
  '--sv-paper': '#191918',
  '--sv-surface': '#141413',
  '--sv-surface-elevated': '#22211f',
  '--sv-white': '#262522',
  /* 重块(代码块/暗底标识) */
  '--sv-block-bg': '#2c2a27',
  '--sv-block-fg': '#f3f0ea',

  /* ===== 结构:温润暖炭浅字 ===== */
  '--sv-ink': '#ebe8e1',
  '--sv-ink-supreme': '#ffffff',
  '--sv-ink-soft': '#ccc7bd',
  '--sv-ink-dim': '#a6a095',
  '--sv-ink-faint': '#9c968b',
  '--sv-line': '#2d2b28',
  '--sv-line-strong': '#3e3b36',
  '--sv-line-soft': '#242220',

  /* ===== 强调色阶:温润琥珀暖陶 + 方案 D 语义三元组 ===== */
  '--sv-pink': '#352721',
  '--sv-pink-light': '#2b201b',
  '--sv-pink-medium': '#4d372e',
  '--sv-pink-deep': '#da7756',
  '--sv-pink-dark': '#e69173',
  '--sv-pink-deep-rgb': '218, 119, 86',
  '--sv-accent-fg': '#181310',
  '--sv-user-bg': '#2c231e',
  '--sv-user-fg': '#f2ece5',
  '--sv-user-border': '#4a372e',

  /* ===== 语义色:明度抬至深底高可读 ===== */
  '--sv-red': '#e25249',
  '--sv-red-deep': '#f47b73',
  '--sv-blue': '#6386e8',
  '--sv-yellow': '#e8b93c',
  '--sv-yellow-deep': '#f2c65c',
  '--sv-green': '#32b364',
  '--sv-green-deep': '#48ca7b',
  '--sv-purple': '#b374d4',
  '--sv-orange': '#e8903c',
  '--sv-amber': '#e8a33c',

  /* ===== 色块底:压暗配浅字 ===== */
  '--sv-chip-blue': '#7b9cf2',
  '--sv-chip-gray': '#9c968b',
  '--sv-chip-yellow': '#6b4f00',
  '--sv-chip-green': '#14663a',
  '--sv-mark-bg': '#6b4f00',

  /* ===== 层次投影:深色弥散暗影 + 清晰浮层感 ===== */
  '--shadow-sm': '0 1px 2px rgba(0, 0, 0, 0.36)',
  '--shadow-card': '0 2px 8px rgba(0, 0, 0, 0.40)',
  '--shadow-pink': '0 2px 10px rgba(var(--sv-pink-deep-rgb), 0.24)',
  '--shadow-pink-strong': '0 0 0 3px rgba(var(--sv-pink-deep-rgb), 0.22)',
  '--shadow-hover': '0 8px 20px rgba(0, 0, 0, 0.46)',
  '--shadow-raise': '0 6px 14px rgba(0, 0, 0, 0.42)',
  '--shadow-sunk': 'inset 0 1px 2px rgba(0, 0, 0, 0.44)',
  '--shadow-card-soft': '0 2px 8px rgba(0, 0, 0, 0.34)',
  '--shadow-modal': '0 24px 60px rgba(0, 0, 0, 0.66)',
  '--shadow-ctx': '0 14px 32px rgba(0, 0, 0, 0.56)',

  /* ===== 一身二职令牌配套 ===== */
  '--sv-on-ink-soft': 'rgba(20, 20, 22, 0.74)',
};
