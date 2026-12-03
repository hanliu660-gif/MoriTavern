// darkTokens.ts — 暗黑模式设计令牌单一真相源（SSOT）
//
// 契约保证（R3 主题声明层并轨）：
// 1. 本字典是暗黑模式所有 CSS 变量（--sv-* / --shadow-*）的唯一事实源；
// 2. web/src/theme/builtin.ts 中的 DARK_THEME.tokens 直接消费本字典；
// 3. web/src/styles/tokens.css 中的 :root[data-theme='dark'] 与本字典保持逐键逐值 100% 同步；
// 4. styles/darkContrast.test.ts 维持同源双向校验，防漂移断言覆盖全量令牌。

export const DARK_THEME_TOKENS: Record<string, string> = {
  /* ===== 基底:墨曜石深灰画布(Atelier Obsidian),控件靠静谧明度差分层 ===== */
  '--sv-paper': '#111214',
  '--sv-surface': '#181a1e',
  '--sv-surface-elevated': '#1f2227',
  '--sv-white': '#24282e',
  /* 重块(弹窗头/主按钮/激活页签/用户气泡):暗色下保持温润深炭块 */
  '--sv-block-bg': '#2b3038',
  '--sv-block-fg': '#f3f4f6',

  /* ===== 结构:深底浅字 ===== */
  '--sv-ink': '#f1f2f4',
  '--sv-ink-supreme': '#ffffff',
  '--sv-ink-soft': '#d5d8de',
  '--sv-ink-dim': '#a4a9b2',
  '--sv-ink-faint': '#9096a0',
  '--sv-line': '#2a2e35',
  '--sv-line-strong': '#383d47',
  '--sv-line-soft': '#22262c',

  /* ===== 强调色阶:暗底暖铜赤陶印记 ===== */
  '--sv-pink': '#2b2724',
  '--sv-pink-light': '#201e1c',
  '--sv-pink-medium': '#3c3530',
  '--sv-pink-deep': '#d4846a',
  '--sv-pink-dark': '#e09a82',
  '--sv-pink-deep-rgb': '212, 132, 106',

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
  '--sv-chip-gray': '#9096a0',
  '--sv-chip-yellow': '#6b4f00',
  '--sv-chip-green': '#14663a',
  '--sv-mark-bg': '#6b4f00',

  /* ===== 层次投影:深色编辑室弥散暗影 + 微弱高光边 ===== */
  '--shadow-sm': '0 1px 2px rgba(0, 0, 0, 0.32)',
  '--shadow-card': '0 2px 6px rgba(0, 0, 0, 0.36)',
  '--shadow-pink': '0 2px 10px rgba(var(--sv-pink-deep-rgb), 0.24)',
  '--shadow-pink-strong': '0 0 0 3px rgba(var(--sv-pink-deep-rgb), 0.22)',
  '--shadow-hover': '0 8px 20px rgba(0, 0, 0, 0.44)',
  '--shadow-raise': '0 6px 14px rgba(0, 0, 0, 0.40)',
  '--shadow-sunk': 'inset 0 1px 2px rgba(0, 0, 0, 0.42)',
  '--shadow-card-soft': '0 2px 8px rgba(0, 0, 0, 0.30)',
  '--shadow-modal': '0 24px 60px rgba(0, 0, 0, 0.62)',
  '--shadow-ctx': '0 14px 32px rgba(0, 0, 0, 0.52)',

  /* ===== 一身二职令牌配套 ===== */
  '--sv-on-ink-soft': 'rgba(20, 20, 22, 0.74)',
};
