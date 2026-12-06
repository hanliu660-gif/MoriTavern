// darkTokens.ts — 暗黑模式设计令牌单一真相源（SSOT）
//
// 契约保证（R3 主题声明层并轨 + 2026-12-05 六大世界观默认液态玻璃深海夜光）：
// 1. 本字典是暗黑模式所有 CSS 变量（--sv-* / --shadow-*）的唯一事实源；
// 2. web/src/styles/tokens.css 中的 :root[data-theme='dark'] 由 tools/generate-tokens.mjs 同源生成；
// 3. styles/darkContrast.test.ts 维持同源双向与 WCAG AA 对比度校验。

export const DARK_THEME_TOKENS: Record<string, string> = {
  /* ===== 基底:森屿深夜松林(默认暗色) ===== */
  '--sv-paper': '#0f1613',
  '--sv-surface': '#15201c',
  '--sv-surface-elevated': '#1c2924',
  '--sv-white': '#21312b',
  /* 重块(代码块/暗底标识) */
  '--sv-block-bg': '#18241f',
  '--sv-block-fg': '#eef4ef',

  /* ===== 结构:温润月雾浅字 ===== */
  '--sv-ink': '#edf3ee',
  '--sv-ink-supreme': '#f8fbf8',
  '--sv-ink-soft': '#c7d6cc',
  '--sv-ink-dim': '#9ab0a2',
  '--sv-ink-faint': '#89a092',
  '--sv-line': '#24352e',
  '--sv-line-strong': '#344c42',
  '--sv-line-soft': '#1c2a24',

  /* ===== 强调色阶:森屿玉绿微光 + 方案 D 语义三元组 ===== */
  '--sv-pink': '#1e3a2f',
  '--sv-pink-light': '#172d24',
  '--sv-pink-medium': '#2e5948',
  '--sv-pink-deep': '#62c29d',
  '--sv-pink-dark': '#8dd9bc',
  '--sv-pink-deep-rgb': '98, 194, 157',
  '--sv-accent-fg': '#081912',
  '--sv-user-bg': '#1a3328',
  '--sv-user-fg': '#edf7f1',
  '--sv-user-border': '#2e5745',

  /* ===== 语义色:明度抬至深底高可读 ===== */
  '--sv-red': '#f05a54',
  '--sv-red-deep': '#ff8580',
  '--sv-blue': '#6ea0f5',
  '--sv-yellow': '#eab93c',
  '--sv-yellow-deep': '#f4c95d',
  '--sv-green': '#34c471',
  '--sv-green-deep': '#52d68a',
  '--sv-purple': '#b882eb',
  '--sv-orange': '#ee9848',
  '--sv-amber': '#eea848',

  /* ===== 色块底:压暗配浅字 ===== */
  '--sv-chip-blue': '#7fa8f5',
  '--sv-chip-gray': '#95a5bd',
  '--sv-chip-yellow': '#6b4f00',
  '--sv-chip-green': '#14663a',
  '--sv-mark-bg': '#6b4f00',

  /* ===== 层次投影:深海弥散暗影 + 清晰浮层感 ===== */
  '--shadow-sm': '0 2px 6px rgba(2, 6, 18, 0.36)',
  '--shadow-card': '0 6px 20px rgba(2, 6, 18, 0.42)',
  '--shadow-pink': '0 4px 16px rgba(var(--sv-pink-deep-rgb), 0.28)',
  '--shadow-pink-strong': '0 0 0 3px rgba(var(--sv-pink-deep-rgb), 0.24)',
  '--shadow-hover': '0 10px 26px rgba(2, 6, 18, 0.5)',
  '--shadow-raise': '0 8px 20px rgba(2, 6, 18, 0.46)',
  '--shadow-sunk': 'inset 0 1px 2px rgba(2, 6, 18, 0.44)',
  '--shadow-card-soft': '0 4px 14px rgba(2, 6, 18, 0.36)',
  '--shadow-modal': '0 28px 64px rgba(2, 6, 18, 0.72)',
  '--shadow-ctx': '0 16px 36px rgba(2, 6, 18, 0.6)',

  /* ===== 一身二职令牌配套 ===== */
  '--sv-on-ink-soft': 'rgba(15, 23, 42, 0.78)',
};
