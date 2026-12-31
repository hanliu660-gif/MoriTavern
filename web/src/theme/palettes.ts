// 四套插画主题。明暗配色由 tools/generate-tokens.mjs 同步到 styles/palettes.css。
// 工作台材质见 worlds/illustrated.css，阅读页在独立文档中绘制。

/** 配色令牌:与 tokens.css 基底同名、随世界观整体替换的 22 个。 */
export const PALETTE_TOKEN_KEYS = [
  '--sv-paper',
  '--sv-surface',
  '--sv-surface-elevated',
  '--sv-white',
  '--sv-ink',
  '--sv-ink-soft',
  '--sv-ink-dim',
  '--sv-ink-faint',
  '--sv-line',
  '--sv-line-strong',
  '--sv-pink',
  '--sv-pink-light',
  '--sv-pink-medium',
  '--sv-pink-deep',
  '--sv-pink-dark',
  '--sv-pink-deep-rgb',
  '--sv-accent-fg',
  '--sv-user-bg',
  '--sv-user-fg',
  '--sv-user-border',
  '--sv-block-bg',
  '--sv-block-fg',
] as const;

export type PaletteTokenKey = (typeof PALETTE_TOKEN_KEYS)[number];

/** 深色档额外覆盖的令牌(保留结构扩展位)。 */
export const PALETTE_EXTRA_TOKEN_KEYS = [
  '--sv-ink-supreme',
  '--sv-red',
  '--sv-red-deep',
  '--sv-yellow',
  '--sv-yellow-deep',
  '--sv-green',
  '--sv-green-deep',
  '--sv-orange',
  '--sv-purple',
] as const;

export type PaletteExtraTokenKey = (typeof PALETTE_EXTRA_TOKEN_KEYS)[number];

/** 一套世界观的明/暗配色令牌。 */
export interface PaletteTokenSet {
  light?: Record<PaletteTokenKey, string>;
  dark: Record<PaletteTokenKey, string>;
  darkExtras?: Partial<Record<PaletteExtraTokenKey, string>>;
}

/** 一套世界观主题定义。id 用于 data-palette 属性,必须匹配 /^[a-z][a-z0-9-]*$/。 */
export interface PaletteDefinition {
  /** 插画主题的封面与材质标识。经典配色不带此字段。 */
  artwork?: 'dusk' | 'glass' | 'wood' | 'sage';
  id: string;
  /** 中文名(设置页展示) */
  name: string;
  /** 风格短标签(卡片右上角角标) */
  tag: string;
  /** 专属动效标签(卡片底部提示) */
  motionLabel: string;
  /** 一句话材质与场景说明 */
  hint: string;
  /** 预览三色圆点:[基底, 层次/副色, 强调色] */
  swatch: readonly [string, string, string];
  /** 生成 CSS 时打印在块上方的说明 */
  note: string;
  /** 若为 true 表示仅支持深色(当前 4 套全部明暗双态精调) */
  darkOnly?: boolean;
  /** 令牌值;每套都需要日间与夜间两组 */
  tokens: PaletteTokenSet;
}

export const DEFAULT_PALETTE_ID = 'dusk';

/** 只在读取旧偏好时转换，不改变明暗档。首屏脚本使用同一份映射。 */
export const PALETTE_LEGACY_ALIASES: Readonly<Record<string, string>> = {
  mori: 'lodge',
  synth: 'dusk',
  clay: 'celadon-matte',
  aqua: 'lagoon',
  glass: 'lagoon',
  default: 'lodge',
  book: 'lodge',
  cathedral: 'lodge',
  sage: 'celadon-matte',
  celadon: 'celadon-matte',
  amber: 'lodge',
  oat: 'lodge',
  proun: 'dusk',
  zen: 'dusk',
  oled: 'dusk',
  iris: 'celadon-matte',
  mauve: 'celadon-matte',
  aurora: 'lagoon',
  mist: 'lagoon',
};

export const PALETTES: readonly PaletteDefinition[] = [
  {
    id: 'dusk',
    name: '暮海',
    tag: '月照雾港',
    motionLabel: '星轨',
    hint: '雾紫与星金',
    swatch: ['#f6f6fc', '#131526', '#d4c3ff'],
    note: '暮海 · 月照雾港',
    artwork: 'dusk',
    tokens: {
      light: {
        '--sv-paper': '#f6f6fc',
        '--sv-surface': '#fcfbff',
        '--sv-surface-elevated': '#ffffff',
        '--sv-white': '#ffffff',
        '--sv-ink': '#302843',
        '--sv-ink-soft': '#4e4769',
        '--sv-ink-dim': '#534b6b',
        '--sv-ink-faint': '#534b6b',
        '--sv-line': '#d9d4e6',
        '--sv-line-strong': '#b3a9c8',
        '--sv-pink': '#eae4fb',
        '--sv-pink-light': '#eae4fb',
        '--sv-pink-medium': '#b3a9c8',
        '--sv-pink-deep': '#5730a4',
        '--sv-pink-dark': '#3d2276',
        '--sv-pink-deep-rgb': '87, 48, 164',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#eae4fb',
        '--sv-user-fg': '#302843',
        '--sv-user-border': '#d9d4e6',
        '--sv-block-bg': '#302843',
        '--sv-block-fg': '#f6f6fc',
      },
      dark: {
        '--sv-paper': '#131526',
        '--sv-surface': '#1c1e32',
        '--sv-surface-elevated': '#242641',
        '--sv-white': '#242641',
        '--sv-ink': '#eeeaff',
        '--sv-ink-soft': '#d1cce9',
        '--sv-ink-dim': '#bebed9',
        '--sv-ink-faint': '#bebed9',
        '--sv-line': '#393951',
        '--sv-line-strong': '#6e6888',
        '--sv-pink': '#302950',
        '--sv-pink-light': '#302950',
        '--sv-pink-medium': '#6e6888',
        '--sv-pink-deep': '#d4c3ff',
        '--sv-pink-dark': '#e6dcff',
        '--sv-pink-deep-rgb': '212, 195, 255',
        '--sv-accent-fg': '#131526',
        '--sv-user-bg': '#302950',
        '--sv-user-fg': '#eeeaff',
        '--sv-user-border': '#393951',
        '--sv-block-bg': '#eeeaff',
        '--sv-block-fg': '#131526',
      },
    },
  },
  {
    id: 'lagoon',
    name: '深海液态玻璃',
    tag: '鲸游深蓝',
    motionLabel: '折射',
    hint: '水光与波纹',
    swatch: ['#e3f1fe', '#0a192d', '#89e3ff'],
    note: '深海液态玻璃 · 鲸游深蓝',
    artwork: 'glass',
    tokens: {
      light: {
        '--sv-paper': '#e3f1fe',
        '--sv-surface': '#f0faff',
        '--sv-surface-elevated': '#fcfeff',
        '--sv-white': '#fcfeff',
        '--sv-ink': '#142f4c',
        '--sv-ink-soft': '#2f536e',
        '--sv-ink-dim': '#335670',
        '--sv-ink-faint': '#335670',
        '--sv-line': '#c4deeb',
        '--sv-line-strong': '#88b2cb',
        '--sv-pink': '#d4edfa',
        '--sv-pink-light': '#d4edfa',
        '--sv-pink-medium': '#88b2cb',
        '--sv-pink-deep': '#075578',
        '--sv-pink-dark': '#063854',
        '--sv-pink-deep-rgb': '7, 85, 120',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#d4edfa',
        '--sv-user-fg': '#142f4c',
        '--sv-user-border': '#c4deeb',
        '--sv-block-bg': '#142f4c',
        '--sv-block-fg': '#e3f1fe',
      },
      dark: {
        '--sv-paper': '#0a192d',
        '--sv-surface': '#0d2b42',
        '--sv-surface-elevated': '#163650',
        '--sv-white': '#163650',
        '--sv-ink': '#effaff',
        '--sv-ink-soft': '#c7e0ed',
        '--sv-ink-dim': '#b2d1e5',
        '--sv-ink-faint': '#b2d1e5',
        '--sv-line': '#284862',
        '--sv-line-strong': '#58859d',
        '--sv-pink': '#103956',
        '--sv-pink-light': '#103956',
        '--sv-pink-medium': '#58859d',
        '--sv-pink-deep': '#89e3ff',
        '--sv-pink-dark': '#c3f7ff',
        '--sv-pink-deep-rgb': '137, 227, 255',
        '--sv-accent-fg': '#0a192d',
        '--sv-user-bg': '#103956',
        '--sv-user-fg': '#effaff',
        '--sv-user-border': '#284862',
        '--sv-block-bg': '#effaff',
        '--sv-block-fg': '#0a192d',
      },
    },
  },
  {
    id: 'lodge',
    name: '森屿木屋',
    tag: '炉火藏书',
    motionLabel: '压纹',
    hint: '胡桃木与黄铜',
    swatch: ['#f7ecd6', '#211915', '#ffd08a'],
    note: '森屿木屋 · 炉火藏书',
    artwork: 'wood',
    tokens: {
      light: {
        '--sv-paper': '#f7ecd6',
        '--sv-surface': '#f5e8d2',
        '--sv-surface-elevated': '#fff9ee',
        '--sv-white': '#fff9ee',
        '--sv-ink': '#3a2117',
        '--sv-ink-soft': '#654630',
        '--sv-ink-dim': '#735438',
        '--sv-ink-faint': '#735438',
        '--sv-line': '#dec5a0',
        '--sv-line-strong': '#b79c78',
        '--sv-pink': '#f5dfc1',
        '--sv-pink-light': '#f5dfc1',
        '--sv-pink-medium': '#b79c78',
        '--sv-pink-deep': '#873c14',
        '--sv-pink-dark': '#682e0c',
        '--sv-pink-deep-rgb': '135, 60, 20',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#f5dfc1',
        '--sv-user-fg': '#3a2117',
        '--sv-user-border': '#dec5a0',
        '--sv-block-bg': '#3a2117',
        '--sv-block-fg': '#f7ecd6',
      },
      dark: {
        '--sv-paper': '#211915',
        '--sv-surface': '#2b201b',
        '--sv-surface-elevated': '#392720',
        '--sv-white': '#392720',
        '--sv-ink': '#fff0d3',
        '--sv-ink-soft': '#e1ccb4',
        '--sv-ink-dim': '#d2b69a',
        '--sv-ink-faint': '#d2b69a',
        '--sv-line': '#4c3728',
        '--sv-line-strong': '#845e42',
        '--sv-pink': '#49301c',
        '--sv-pink-light': '#49301c',
        '--sv-pink-medium': '#845e42',
        '--sv-pink-deep': '#ffd08a',
        '--sv-pink-dark': '#ffe4b8',
        '--sv-pink-deep-rgb': '255, 208, 138',
        '--sv-accent-fg': '#211915',
        '--sv-user-bg': '#49301c',
        '--sv-user-fg': '#fff0d3',
        '--sv-user-border': '#4c3728',
        '--sv-block-bg': '#fff0d3',
        '--sv-block-fg': '#211915',
      },
    },
  },
  {
    id: 'celadon-matte',
    name: '鼠尾草陶瓷',
    tag: '林间溪谷',
    motionLabel: '浮雕',
    hint: '细砂与哑光釉',
    swatch: ['#e8eee3', '#1b2c28', '#baecc0'],
    note: '鼠尾草陶瓷 · 林间溪谷',
    artwork: 'sage',
    tokens: {
      light: {
        '--sv-paper': '#e8eee3',
        '--sv-surface': '#eff4eb',
        '--sv-surface-elevated': '#fbfcf7',
        '--sv-white': '#fbfcf7',
        '--sv-ink': '#203625',
        '--sv-ink-soft': '#3a513d',
        '--sv-ink-dim': '#3a543e',
        '--sv-ink-faint': '#3a543e',
        '--sv-line': '#c3d4c0',
        '--sv-line-strong': '#8ca888',
        '--sv-pink': '#d1e5cd',
        '--sv-pink-light': '#d1e5cd',
        '--sv-pink-medium': '#8ca888',
        '--sv-pink-deep': '#245331',
        '--sv-pink-dark': '#193b21',
        '--sv-pink-deep-rgb': '36, 83, 49',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#d1e5cd',
        '--sv-user-fg': '#203625',
        '--sv-user-border': '#c3d4c0',
        '--sv-block-bg': '#203625',
        '--sv-block-fg': '#e8eee3',
      },
      dark: {
        '--sv-paper': '#1b2c28',
        '--sv-surface': '#21352f',
        '--sv-surface-elevated': '#294339',
        '--sv-white': '#294339',
        '--sv-ink': '#f1f7eb',
        '--sv-ink-soft': '#d2e8da',
        '--sv-ink-dim': '#c4ddce',
        '--sv-ink-faint': '#c4ddce',
        '--sv-line': '#3d5b4d',
        '--sv-line-strong': '#698e79',
        '--sv-pink': '#314b3e',
        '--sv-pink-light': '#314b3e',
        '--sv-pink-medium': '#698e79',
        '--sv-pink-deep': '#baecc0',
        '--sv-pink-dark': '#def8db',
        '--sv-pink-deep-rgb': '186, 236, 192',
        '--sv-accent-fg': '#1b2c28',
        '--sv-user-bg': '#314b3e',
        '--sv-user-fg': '#f1f7eb',
        '--sv-user-border': '#3d5b4d',
        '--sv-block-bg': '#f1f7eb',
        '--sv-block-fg': '#1b2c28',
      },
    },
  },
];

/** 按 id 查配色;兼容旧版本配色 id 迁移,找不到回落暮海。 */
export function resolvePaletteId(id: string | null | undefined): string {
  if (!id) return DEFAULT_PALETTE_ID;
  const mapped = PALETTE_LEGACY_ALIASES[id] ?? id;
  return PALETTES.some((p) => p.id === mapped) ? mapped : DEFAULT_PALETTE_ID;
}

export function paletteById(id: string | null | undefined): PaletteDefinition {
  const resolved = resolvePaletteId(id);
  return PALETTES.find((p) => p.id === resolved) ?? PALETTES[0];
}
