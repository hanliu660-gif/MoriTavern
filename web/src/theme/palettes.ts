// palettes.ts —— A+B 精选 6 套配色 + 方案 D 底座(单一事实源 SSOT)
//
// 职责:本文件是配色令牌的**唯一事实源**。`web/src/styles/palettes.css` 由
// `tools/generate-tokens.mjs` 从这里自动生成(门禁 `web: tokens-sync` 用 --check 防漂移),
// **不要手改 palettes.css**。
//
// 2026-12-05 大改造:
// - 告别「全屏染色脏滤镜」,全系底色回归透亮中性/纯净书房,靠高质感强调色与清晰层级区分气质;
// - 新增方案 D 五枚语义令牌(--sv-accent-fg / --sv-user-bg / --sv-user-fg / --sv-user-border / --sv-pink-deep-rgb),
//   彻底根除深色强调色叠白字低对比、用户黑炭砖气泡压抑、以及切换配色后聚焦光晕仍发砖红的互搏问题。

/** 配色令牌:与 tokens.css 基底同名、随配色整体替换的 22 个。 */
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

/** 深色档额外覆盖的令牌(功能色/装饰色),只有 darkOnly 配色需要。 */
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

/** 一套配色的令牌:light 缺省即"无浅色档";dark 必填。 */
export interface PaletteTokenSet {
  light?: Record<PaletteTokenKey, string>;
  dark: Record<PaletteTokenKey, string>;
  /** 深色档额外覆盖(仅 darkOnly 配色用;键必须属于 PALETTE_EXTRA_TOKEN_KEYS) */
  darkExtras?: Partial<Record<PaletteExtraTokenKey, string>>;
}

/** 一套配色。id 用于 data-palette 属性,必须匹配 /^[a-z][a-z0-9-]*$/。 */
export interface PaletteDefinition {
  id: string;
  /** 中文名(设置页展示) */
  name: string;
  /** 一句话说明适用场景(设置页副标题) */
  hint: string;
  /** 预览色卡:[画布, 面板, 强调色],取浅色档的值(darkOnly 取深色档) */
  swatch: readonly [string, string, string];
  /** 生成 CSS 时打印在该配色块上方的设计说明 */
  note: string;
  /** 只提供深色档(点选自动切深色,切浅色自动回落默认) */
  darkOnly?: boolean;
  /** 令牌值;默认配色走 tokens.css 基底,不挂 data-palette。 */
  tokens?: PaletteTokenSet;
}

/** 默认配色 = 原纸·暖陶(方案 A 基底,不挂 data-palette,走 tokens.css)。 */
export const DEFAULT_PALETTE_ID = 'default';

/** 旧配色 ID 平滑迁移映射(2026-12-05 换代后老用户 localStorage 零感升级)。 */
export const PALETTE_LEGACY_ALIASES: Readonly<Record<string, string>> = {
  mist: 'aurora',
  sage: 'celadon',
  oat: 'amber',
  mauve: 'iris',
};

export const PALETTES: readonly PaletteDefinition[] = [
  {
    id: DEFAULT_PALETTE_ID,
    name: '原纸 · 暖陶',
    hint: '现代书房编辑室:透亮暖白/丝绒暖炭 + 暖陶橘，长篇阅读最耐看',
    swatch: ['#faf9f6', '#ede9e1', '#ad4525'],
    note: '原纸·暖陶:方案 A 现代书房基底(不挂 data-palette,走 tokens.css)',
  },
  {
    id: 'aurora',
    name: '极光 · 蓝',
    hint: '现代旗舰风格:纯净冷白/深空灰 + 清澈极光蓝，干净利落',
    swatch: ['#ffffff', '#f4f6f9', '#2563eb'],
    note: '极光·蓝:方案 B 极净中性基底 + 极光蓝强调',
    tokens: {
      light: {
        '--sv-paper': '#ffffff',
        '--sv-surface': '#f4f6f9',
        '--sv-surface-elevated': '#ffffff',
        '--sv-white': '#ffffff',
        '--sv-ink': '#111827',
        '--sv-ink-soft': '#374151',
        '--sv-ink-dim': '#525b6a',
        '--sv-ink-faint': '#5c6676',
        '--sv-line': '#e5e9f0',
        '--sv-line-strong': '#cfd6e2',
        '--sv-pink': '#dbeafe',
        '--sv-pink-light': '#eff5ff',
        '--sv-pink-medium': '#93c5fd',
        '--sv-pink-deep': '#2563eb',
        '--sv-pink-dark': '#1d4ed8',
        '--sv-pink-deep-rgb': '37, 99, 235',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#edf4ff',
        '--sv-user-fg': '#172554',
        '--sv-user-border': '#c7ddfe',
        '--sv-block-bg': '#1e2430',
        '--sv-block-fg': '#f3f6fb',
      },
      dark: {
        '--sv-paper': '#0e1014',
        '--sv-surface': '#090b0f',
        '--sv-surface-elevated': '#151820',
        '--sv-white': '#191d26',
        '--sv-ink': '#edf1f7',
        '--sv-ink-soft': '#c6ceda',
        '--sv-ink-dim': '#9aa4b5',
        '--sv-ink-faint': '#8e98aa',
        '--sv-line': '#222733',
        '--sv-line-strong': '#313847',
        '--sv-pink': '#1b2942',
        '--sv-pink-light': '#152034',
        '--sv-pink-medium': '#284068',
        '--sv-pink-deep': '#60a5fa',
        '--sv-pink-dark': '#93c5fd',
        '--sv-pink-deep-rgb': '96, 165, 250',
        '--sv-accent-fg': '#081224',
        '--sv-user-bg': '#162236',
        '--sv-user-fg': '#ebf3ff',
        '--sv-user-border': '#283f66',
        '--sv-block-bg': '#1f2530',
        '--sv-block-fg': '#eef3fa',
      },
    },
  },
  {
    id: 'iris',
    name: '鸢尾 · 紫',
    hint: '纯净中性基底 + 鸢尾靛紫，优雅有辨识度且不发灰',
    swatch: ['#ffffff', '#f5f5f9', '#6342e8'],
    note: '鸢尾·紫:方案 B 极净中性基底 + 鸢尾紫强调',
    tokens: {
      light: {
        '--sv-paper': '#ffffff',
        '--sv-surface': '#f5f5f9',
        '--sv-surface-elevated': '#ffffff',
        '--sv-white': '#ffffff',
        '--sv-ink': '#161421',
        '--sv-ink-soft': '#3c384d',
        '--sv-ink-dim': '#59536d',
        '--sv-ink-faint': '#625c78',
        '--sv-line': '#e7e5f0',
        '--sv-line-strong': '#d3d0e2',
        '--sv-pink': '#e5dffe',
        '--sv-pink-light': '#f3f0ff',
        '--sv-pink-medium': '#c4b5fd',
        '--sv-pink-deep': '#6342e8',
        '--sv-pink-dark': '#4f2fd1',
        '--sv-pink-deep-rgb': '99, 66, 232',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#f3efff',
        '--sv-user-fg': '#23144d',
        '--sv-user-border': '#dcd2fd',
        '--sv-block-bg': '#221f2e',
        '--sv-block-fg': '#f6f5fb',
      },
      dark: {
        '--sv-paper': '#0f0e14',
        '--sv-surface': '#0a090e',
        '--sv-surface-elevated': '#161520',
        '--sv-white': '#1b1926',
        '--sv-ink': '#efedf7',
        '--sv-ink-soft': '#cbc7db',
        '--sv-ink-dim': '#a19bb5',
        '--sv-ink-faint': '#958faa',
        '--sv-line': '#252333',
        '--sv-line-strong': '#36334a',
        '--sv-pink': '#272042',
        '--sv-pink-light': '#1f1934',
        '--sv-pink-medium': '#3f326b',
        '--sv-pink-deep': '#a78bfa',
        '--sv-pink-dark': '#c4b5fd',
        '--sv-pink-deep-rgb': '167, 139, 250',
        '--sv-accent-fg': '#120a24',
        '--sv-user-bg': '#201a34',
        '--sv-user-fg': '#f2eeff',
        '--sv-user-border': '#3b2f61',
        '--sv-block-bg': '#232030',
        '--sv-block-fg': '#f2f0fa',
      },
    },
  },
  {
    id: 'celadon',
    name: '青瓷 · 翡翠',
    hint: '清爽冷白/玄墨 + 黛青翡翠，通透护眼告别发霉绿',
    swatch: ['#ffffff', '#f3f7f6', '#0c7c72'],
    note: '青瓷·翡翠:方案 B 极净冷白/玄墨 + 翡翠青强调',
    tokens: {
      light: {
        '--sv-paper': '#ffffff',
        '--sv-surface': '#f3f7f6',
        '--sv-surface-elevated': '#ffffff',
        '--sv-white': '#ffffff',
        '--sv-ink': '#13201e',
        '--sv-ink-soft': '#344744',
        '--sv-ink-dim': '#4d635f',
        '--sv-ink-faint': '#546b67',
        '--sv-line': '#e0eae7',
        '--sv-line-strong': '#c8dad5',
        '--sv-pink': '#cceee8',
        '--sv-pink-light': '#eaf7f5',
        '--sv-pink-medium': '#86d6c9',
        '--sv-pink-deep': '#0c7c72',
        '--sv-pink-dark': '#09635b',
        '--sv-pink-deep-rgb': '12, 124, 114',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#e7f5f2',
        '--sv-user-fg': '#0f2e2b',
        '--sv-user-border': '#bfe3dc',
        '--sv-block-bg': '#1b2927',
        '--sv-block-fg': '#f1f8f6',
      },
      dark: {
        '--sv-paper': '#0d1211',
        '--sv-surface': '#080c0b',
        '--sv-surface-elevated': '#141b1a',
        '--sv-white': '#18211f',
        '--sv-ink': '#e8f0ee',
        '--sv-ink-soft': '#c0d1cd',
        '--sv-ink-dim': '#92a8a3',
        '--sv-ink-faint': '#889e99',
        '--sv-line': '#202c2a',
        '--sv-line-strong': '#2f403d',
        '--sv-pink': '#15332f',
        '--sv-pink-light': '#112825',
        '--sv-pink-medium': '#204f49',
        '--sv-pink-deep': '#38cbb7',
        '--sv-pink-dark': '#6ee2d2',
        '--sv-pink-deep-rgb': '56, 203, 183',
        '--sv-accent-fg': '#051a17',
        '--sv-user-bg': '#122926',
        '--sv-user-fg': '#e6f8f5',
        '--sv-user-border': '#224c46',
        '--sv-block-bg': '#1c2826',
        '--sv-block-fg': '#ecf6f4',
      },
    },
  },
  {
    id: 'amber',
    name: '书房 · 古铜金',
    hint: '羊皮书页/胡桃暗炭 + 琥珀古铜金，深夜文字 RP 极沉浸',
    swatch: ['#f7f3ea', '#eee8da', '#8f5e21'],
    note: '书房·古铜金:方案 A 沉浸书房羊皮纸/胡桃炭 + 古铜金',
    tokens: {
      light: {
        '--sv-paper': '#f7f3ea',
        '--sv-surface': '#eee8da',
        '--sv-surface-elevated': '#fcf9f2',
        '--sv-white': '#ffffff',
        '--sv-ink': '#241f18',
        '--sv-ink-soft': '#4a4134',
        '--sv-ink-dim': '#615647',
        '--sv-ink-faint': '#665b4b',
        '--sv-line': '#e2d9c8',
        '--sv-line-strong': '#d0c4ae',
        '--sv-pink': '#ebdcc2',
        '--sv-pink-light': '#f5ecdd',
        '--sv-pink-medium': '#d6bc90',
        '--sv-pink-deep': '#8f5e21',
        '--sv-pink-dark': '#734a18',
        '--sv-pink-deep-rgb': '143, 94, 33',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#f2e8d6',
        '--sv-user-fg': '#2b2012',
        '--sv-user-border': '#dfcca9',
        '--sv-block-bg': '#2b241c',
        '--sv-block-fg': '#faf6ee',
      },
      dark: {
        '--sv-paper': '#151310',
        '--sv-surface': '#100e0c',
        '--sv-surface-elevated': '#1e1b16',
        '--sv-white': '#231f19',
        '--sv-ink': '#ede7dc',
        '--sv-ink-soft': '#c9c0b2',
        '--sv-ink-dim': '#a19788',
        '--sv-ink-faint': '#978d7e',
        '--sv-line': '#2b261f',
        '--sv-line-strong': '#3d362c',
        '--sv-pink': '#332718',
        '--sv-pink-light': '#292014',
        '--sv-pink-medium': '#4f3c23',
        '--sv-pink-deep': '#d8a25e',
        '--sv-pink-dark': '#e5ba82',
        '--sv-pink-deep-rgb': '216, 162, 94',
        '--sv-accent-fg': '#171108',
        '--sv-user-bg': '#282117',
        '--sv-user-fg': '#f5eee3',
        '--sv-user-border': '#483a26',
        '--sv-block-bg': '#29241d',
        '--sv-block-fg': '#f3ede3',
      },
    },
  },
  {
    id: 'oled',
    name: '曜黑 · OLED',
    hint: '真黑省电画布 + 微浮卡片 + 克制冰蓝点缀，夜间护眼不死灰（仅深色）',
    swatch: ['#000000', '#111216', '#7c9cff'],
    note: [
      '曜黑 OLED:纯黑画布 #000000 + 克制冰蓝点缀(仅深色)',
      '保持零纯白(#ffffff)与低面亮度约束,同时告别旧版纯黑白报纸死灰感。',
    ].join('\n'),
    darkOnly: true,
    tokens: {
      dark: {
        '--sv-paper': '#000000',
        '--sv-surface': '#08090c',
        '--sv-surface-elevated': '#111216',
        '--sv-white': '#14161b',
        '--sv-ink': '#dce1ea',
        '--sv-ink-soft': '#b4bcc9',
        '--sv-ink-dim': '#8e97a6',
        '--sv-ink-faint': '#828b9a',
        '--sv-line': '#1d2028',
        '--sv-line-strong': '#2a2f3b',
        '--sv-pink': '#182138',
        '--sv-pink-light': '#121829',
        '--sv-pink-medium': '#26365e',
        '--sv-pink-deep': '#7c9cff',
        '--sv-pink-dark': '#9eb6ff',
        '--sv-pink-deep-rgb': '124, 156, 255',
        '--sv-accent-fg': '#060a14',
        '--sv-user-bg': '#121826',
        '--sv-user-fg': '#e3ebfa',
        '--sv-user-border': '#243152',
        '--sv-block-bg': '#16181f',
        '--sv-block-fg': '#dfe4ec',
      },
      darkExtras: {
        '--sv-ink-supreme': '#b9bfc7',
        '--sv-red': '#b8423c',
        '--sv-red-deep': '#d06761',
        '--sv-yellow': '#8a6608',
        '--sv-yellow-deep': '#ad8616',
        '--sv-green': '#2f7a4d',
        '--sv-green-deep': '#4a9c6b',
        '--sv-orange': '#a86224',
        '--sv-purple': '#6d3c85',
      },
    },
  },
];

const PALETTE_IDS = new Set(PALETTES.map((p) => p.id));

/** 解析配色 ID(自动兼容旧版 mist/sage/oat/mauve 偏好平滑升级)。 */
export function resolvePaletteId(value: string | null | undefined): string {
  if (typeof value !== 'string') return DEFAULT_PALETTE_ID;
  if (PALETTE_IDS.has(value)) return value;
  const migrated = PALETTE_LEGACY_ALIASES[value];
  return migrated && PALETTE_IDS.has(migrated) ? migrated : DEFAULT_PALETTE_ID;
}

/** 是否为合法配色 id(含可平滑迁移的旧版 id 需经 resolvePaletteId 归一)。 */
export function isPaletteId(value: string | null | undefined): value is string {
  return typeof value === 'string' && PALETTE_IDS.has(value);
}

/** 取配色元数据;未知 id 返回默认配色。 */
export function paletteById(id: string): PaletteDefinition {
  const resolved = resolvePaletteId(id);
  return PALETTES.find((p) => p.id === resolved) ?? PALETTES[0];
}
