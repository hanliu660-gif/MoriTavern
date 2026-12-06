// palettes.ts —— 六大「跨次元」世界观主题单一事实源（SSOT）
//
// 职责:
// 1. 本文件是 6 套世界观配色令牌与元数据的**唯一事实源**；
// 2. `web/src/styles/palettes.css` 由 `tools/generate-tokens.mjs` 自动生成（严禁手改）；
// 3. 每套世界观的独立结构、材质、字体与 60fps 物理动效位于 `web/src/theme/worlds/<id>.css`（按需懒加载）。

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

/** 深色档额外覆盖的令牌(极简 OLED 压暗功能色)。 */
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
  /** 深色档额外覆盖(用于极简纯黑 OLED 压暗功能色) */
  darkExtras?: Partial<Record<PaletteExtraTokenKey, string>>;
}

/** 一套世界观主题定义。id 用于 data-palette 属性,必须匹配 /^[a-z][a-z0-9-]*$/。 */
export interface PaletteDefinition {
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
  /** 若为 true 表示仅支持深色(当前 6 套全部双态可用,保留字段兼容) */
  darkOnly?: boolean;
  /** 令牌值;默认世界观(glass)走 tokens.css 基底,不挂 data-palette */
  tokens?: PaletteTokenSet;
}

/** 默认世界观 = 森屿晨露(走 tokens.css 基底 + worlds/mori.css)。 */
export const DEFAULT_PALETTE_ID = 'mori';

/** 旧配色 ID 平滑迁移映射(老用户 localStorage 零感升级,绝不白屏)。 */
export const PALETTE_LEGACY_ALIASES: Readonly<Record<string, string>> = {
  default: 'mori',
  aurora: 'glass',
  mist: 'glass',
  iris: 'clay',
  mauve: 'clay',
  celadon: 'book',
  sage: 'mori',
  amber: 'cathedral',
  oat: 'cathedral',
  oled: 'zen',
};

export const PALETTES: readonly PaletteDefinition[] = [
  {
    id: DEFAULT_PALETTE_ID,
    name: '森屿晨露',
    tag: '晨露纸陶 2.0',
    motionLabel: '萤火柔弹',
    hint: '晨露暖象牙纸面 × 鼠尾草森绿 × 新拟物 2.0 触感浮雕与细颗粒纸纹，与森屿书叶图标一脉相承',
    swatch: ['#f3f5ee', '#8ec1a7', '#286650'],
    note: '森屿晨露:MoriTavern 默认世界观基底(不挂 data-palette,走 tokens.css + worlds/mori.css)',
  },
  {
    id: 'glass',
    name: '液态玻璃',
    tag: '悬浮磨砂岛',
    motionLabel: '流体弹簧',
    hint: '悬浮毛玻璃双岛 + 折射高光 + 极光柔雾，通透灵动且手机 60fps 丝滑',
    swatch: ['#d7e8ff', '#38bdf8', '#7c3aed'],
    note: '液态玻璃:冰川极光白(浅) / 深海夜光蓝(深)',
    tokens: {
      light: {
        '--sv-paper': '#eef4ff',
        '--sv-surface': '#e3ecfa',
        '--sv-surface-elevated': '#ffffff',
        '--sv-white': '#ffffff',
        '--sv-ink': '#0f172a',
        '--sv-ink-soft': '#334155',
        '--sv-ink-dim': '#475569',
        '--sv-ink-faint': '#526175',
        '--sv-line': '#d4e0f4',
        '--sv-line-strong': '#bacbe8',
        '--sv-pink': '#dbeafe',
        '--sv-pink-light': '#eff6ff',
        '--sv-pink-medium': '#93c5fd',
        '--sv-pink-deep': '#2563eb',
        '--sv-pink-dark': '#1d4ed8',
        '--sv-pink-deep-rgb': '37, 99, 235',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#dbe9fe',
        '--sv-user-fg': '#13254a',
        '--sv-user-border': '#b5cff9',
        '--sv-block-bg': '#162038',
        '--sv-block-fg': '#f1f6ff',
      },
      dark: {
        '--sv-paper': '#0b1120',
        '--sv-surface': '#0f172a',
        '--sv-surface-elevated': '#172036',
        '--sv-white': '#1b2640',
        '--sv-ink': '#f1f5f9',
        '--sv-ink-soft': '#cbd5e1',
        '--sv-ink-dim': '#9fb0c7',
        '--sv-ink-faint': '#92a4bd',
        '--sv-line': '#24314c',
        '--sv-line-strong': '#36486e',
        '--sv-pink': '#1e3557',
        '--sv-pink-light': '#152540',
        '--sv-pink-medium': '#2c4d7e',
        '--sv-pink-deep': '#38bdf8',
        '--sv-pink-dark': '#7dd3fc',
        '--sv-pink-deep-rgb': '56, 189, 248',
        '--sv-accent-fg': '#071324',
        '--sv-user-bg': '#162b4d',
        '--sv-user-fg': '#f0f7ff',
        '--sv-user-border': '#2b4d82',
        '--sv-block-bg': '#1e2942',
        '--sv-block-fg': '#f1f5f9',
      },
    },
  },
  {
    id: 'proun',
    name: '至上构成',
    tag: '上游 V4 普朗',
    motionLabel: '机械落印',
    hint: '0px 锐角构图(反色黑条+朱红左切口+红顶杠) × 正文无框静阅读',
    swatch: ['#f5eee8', '#d92d26', '#121215'],
    note: '至上构成:上游 V4 梯宜构成(浅) / 暗房普朗(深)',
    tokens: {
      light: {
        '--sv-paper': '#f5eee8',
        '--sv-surface': '#ebe2d9',
        '--sv-surface-elevated': '#fbf7f3',
        '--sv-white': '#fbf7f3',
        '--sv-ink': '#161412',
        '--sv-ink-soft': '#3c3732',
        '--sv-ink-dim': '#544e47',
        '--sv-ink-faint': '#605951',
        '--sv-line': '#d7ccc1',
        '--sv-line-strong': '#bcae9f',
        '--sv-pink': '#f6d4d2',
        '--sv-pink-light': '#fbeeed',
        '--sv-pink-medium': '#e88b86',
        '--sv-pink-deep': '#c4231c',
        '--sv-pink-dark': '#9c1914',
        '--sv-pink-deep-rgb': '196, 35, 28',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#fbf7f3',
        '--sv-user-fg': '#161412',
        '--sv-user-border': '#bdb1a4',
        '--sv-block-bg': '#161412',
        '--sv-block-fg': '#f5eee8',
      },
      dark: {
        '--sv-paper': '#121215',
        '--sv-surface': '#0d0d10',
        '--sv-surface-elevated': '#19191e',
        '--sv-white': '#1d1d23',
        '--sv-ink': '#f0ece4',
        '--sv-ink-soft': '#c6c0b5',
        '--sv-ink-dim': '#9c968d',
        '--sv-ink-faint': '#918b82',
        '--sv-line': '#282830',
        '--sv-line-strong': '#3f3f4c',
        '--sv-pink': '#3b1c1b',
        '--sv-pink-light': '#291515',
        '--sv-pink-medium': '#662825',
        '--sv-pink-deep': '#f05a52',
        '--sv-pink-dark': '#ff827a',
        '--sv-pink-deep-rgb': '240, 90, 82',
        '--sv-accent-fg': '#140909',
        '--sv-user-bg': '#1c1c23',
        '--sv-user-fg': '#f3efe8',
        '--sv-user-border': '#3e3e4a',
        '--sv-block-bg': '#22222a',
        '--sv-block-fg': '#f2efe9',
      },
    },
  },
  {
    id: 'cathedral',
    name: '教堂彩窗',
    tag: '上游 V3 沙特尔',
    motionLabel: '圣光缓现',
    hint: '深色石室彩光漫射 + 铅条金框双窗 + 沙特尔宝石拼接顶楣与衬线排版',
    swatch: ['#1649be', '#9c2540', '#d4a02c'],
    note: '教堂彩窗:上游 V3 沙特尔宝石光学(浅象牙素玻璃 / 暗星蓝石室)',
    tokens: {
      light: {
        '--sv-paper': '#ede5d4',
        '--sv-surface': '#e2d7c0',
        '--sv-surface-elevated': '#fbf6ea',
        '--sv-white': '#fdf9ef',
        '--sv-ink': '#201926',
        '--sv-ink-soft': '#413644',
        '--sv-ink-dim': '#55494a',
        '--sv-ink-faint': '#5c504d',
        '--sv-line': '#cbbba0',
        '--sv-line-strong': '#a69170',
        '--sv-pink': '#ebd0d6',
        '--sv-pink-light': '#f7e9ec',
        '--sv-pink-medium': '#cf8a99',
        '--sv-pink-deep': '#941f3a',
        '--sv-pink-dark': '#6e1429',
        '--sv-pink-deep-rgb': '148, 31, 58',
        '--sv-accent-fg': '#fdf8ec',
        '--sv-user-bg': '#e3eaf7',
        '--sv-user-fg': '#13254a',
        '--sv-user-border': '#a8bee4',
        '--sv-block-bg': '#152c5b',
        '--sv-block-fg': '#fdf8ec',
      },
      dark: {
        '--sv-paper': '#0f0e19',
        '--sv-surface': '#0a0912',
        '--sv-surface-elevated': '#181626',
        '--sv-white': '#1d1b2e',
        '--sv-ink': '#efe7d6',
        '--sv-ink-soft': '#c9bfa9',
        '--sv-ink-dim': '#a59b87',
        '--sv-ink-faint': '#988e7c',
        '--sv-line': '#2c273d',
        '--sv-line-strong': '#4b415e',
        '--sv-pink': '#3e1a27',
        '--sv-pink-light': '#2a131c',
        '--sv-pink-medium': '#69273d',
        '--sv-pink-deep': '#e5ae49',
        '--sv-pink-dark': '#f2c873',
        '--sv-pink-deep-rgb': '229, 174, 73',
        '--sv-accent-fg': '#161108',
        '--sv-user-bg': '#172546',
        '--sv-user-fg': '#eef3ff',
        '--sv-user-border': '#325190',
        '--sv-block-bg': '#1a2d5c',
        '--sv-block-fg': '#f6efe0',
      },
    },
  },
  {
    id: 'clay',
    name: '软陶拟态',
    tag: '3D 凹凸浮雕',
    motionLabel: '凸→凹触觉',
    hint: '零边框双光源 3D 软陶浮雕，按键凸起、输入框凹陷，点按有真实回弹手感',
    swatch: ['#e6ebf2', '#5b5ce6', '#232730'],
    note: '软陶拟态:双光源 3D 凹凸立体软阴影(冷雾浅陶 / 深石墨软胶)',
    tokens: {
      light: {
        '--sv-paper': '#e6ebf2',
        '--sv-surface': '#dfe5ee',
        '--sv-surface-elevated': '#e6ebf2',
        '--sv-white': '#edf1f7',
        '--sv-ink': '#232b3a',
        '--sv-ink-soft': '#3f4b61',
        '--sv-ink-dim': '#526078',
        '--sv-ink-faint': '#596780',
        '--sv-line': '#cfd7e3',
        '--sv-line-strong': '#bcc6d6',
        '--sv-pink': '#dfe2fb',
        '--sv-pink-light': '#eef0fd',
        '--sv-pink-medium': '#b4b8f7',
        '--sv-pink-deep': '#4f46e5',
        '--sv-pink-dark': '#3d35c7',
        '--sv-pink-deep-rgb': '79, 70, 229',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#dde2fb',
        '--sv-user-fg': '#1e1b4b',
        '--sv-user-border': '#c2c8f5',
        '--sv-block-bg': '#252a38',
        '--sv-block-fg': '#eef2f9',
      },
      dark: {
        '--sv-paper': '#232730',
        '--sv-surface': '#1e222a',
        '--sv-surface-elevated': '#232730',
        '--sv-white': '#292e39',
        '--sv-ink': '#e8ecf5',
        '--sv-ink-soft': '#c2cadb',
        '--sv-ink-dim': '#a5b0c6',
        '--sv-ink-faint': '#9aa5bc',
        '--sv-line': '#313745',
        '--sv-line-strong': '#434b5e',
        '--sv-pink': '#2d2d4a',
        '--sv-pink-light': '#24253d',
        '--sv-pink-medium': '#45457a',
        '--sv-pink-deep': '#9aa5ff',
        '--sv-pink-dark': '#bbc3ff',
        '--sv-pink-deep-rgb': '154, 165, 255',
        '--sv-accent-fg': '#131628',
        '--sv-user-bg': '#2b2d47',
        '--sv-user-fg': '#eef0ff',
        '--sv-user-border': '#484c78',
        '--sv-block-bg': '#2e3442',
        '--sv-block-fg': '#eef2fa',
      },
    },
  },
  {
    id: 'book',
    name: '纸质书页',
    tag: '实体精装书',
    motionLabel: '翻页轻拂',
    hint: '摊开在书桌上的精装书:立体书脊弧影 + 层叠纸边 + 燕尾红丝带书签 + 无框宋体',
    swatch: ['#f5efe0', '#8f2d26', '#3d2f24'],
    note: '纸质书页:摊开精装纸书(日光胶版纸 / 深夜台灯暖褐旧纸)',
    tokens: {
      light: {
        '--sv-paper': '#f6f0e2',
        '--sv-surface': '#ede4d1',
        '--sv-surface-elevated': '#fbf7ed',
        '--sv-white': '#fdfaf2',
        '--sv-ink': '#2a2118',
        '--sv-ink-soft': '#4a3b2c',
        '--sv-ink-dim': '#5e4c3a',
        '--sv-ink-faint': '#665340',
        '--sv-line': '#dacdb6',
        '--sv-line-strong': '#c1b094',
        '--sv-pink': '#ecd3ce',
        '--sv-pink-light': '#f7e9e6',
        '--sv-pink-medium': '#d4a39a',
        '--sv-pink-deep': '#8f2d26',
        '--sv-pink-dark': '#6e201b',
        '--sv-pink-deep-rgb': '143, 45, 38',
        '--sv-accent-fg': '#fdf9f0',
        '--sv-user-bg': '#faf4e6',
        '--sv-user-fg': '#2d2218',
        '--sv-user-border': '#cbb899',
        '--sv-block-bg': '#2d231a',
        '--sv-block-fg': '#f6f0e2',
      },
      dark: {
        '--sv-paper': '#1e1a15',
        '--sv-surface': '#171410',
        '--sv-surface-elevated': '#26211b',
        '--sv-white': '#2b251e',
        '--sv-ink': '#e8dcc7',
        '--sv-ink-soft': '#c7b89e',
        '--sv-ink-dim': '#a8987e',
        '--sv-ink-faint': '#9b8b72',
        '--sv-line': '#342c22',
        '--sv-line-strong': '#4c4032',
        '--sv-pink': '#3a241d',
        '--sv-pink-light': '#2a1b16',
        '--sv-pink-medium': '#59362b',
        '--sv-pink-deep': '#db8363',
        '--sv-pink-dark': '#eb9f84',
        '--sv-pink-deep-rgb': '219, 131, 99',
        '--sv-accent-fg': '#19120e',
        '--sv-user-bg': '#2c251d',
        '--sv-user-fg': '#f0e5d3',
        '--sv-user-border': '#524334',
        '--sv-block-bg': '#2f2820',
        '--sv-block-fg': '#ede2cf',
      },
    },
  },
  {
    id: 'zen',
    name: '极简纯境',
    tag: '无框 / OLED',
    motionLabel: '静默护眼',
    hint: '极致无框白纸长文阅读流；切深色即真 #000000 曜黑 OLED 关灯省电',
    swatch: ['#ffffff', '#71717a', '#000000'],
    note: '极简纯境:浅色极净无框白纸 / 深色真 #000000 曜黑 OLED(带功能色压暗)',
    tokens: {
      light: {
        '--sv-paper': '#ffffff',
        '--sv-surface': '#f6f6f5',
        '--sv-surface-elevated': '#ffffff',
        '--sv-white': '#ffffff',
        '--sv-ink': '#18181b',
        '--sv-ink-soft': '#3f3f46',
        '--sv-ink-dim': '#52525b',
        '--sv-ink-faint': '#60606a',
        '--sv-line': '#e7e7ea',
        '--sv-line-strong': '#d4d4d8',
        '--sv-pink': '#e4e4e7',
        '--sv-pink-light': '#f1f1f3',
        '--sv-pink-medium': '#a1a1aa',
        '--sv-pink-deep': '#18181b',
        '--sv-pink-dark': '#09090b',
        '--sv-pink-deep-rgb': '24, 24, 27',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#f4f4f5',
        '--sv-user-fg': '#18181b',
        '--sv-user-border': '#e4e4e7',
        '--sv-block-bg': '#18181b',
        '--sv-block-fg': '#fafafa',
      },
      dark: {
        '--sv-paper': '#000000',
        '--sv-surface': '#000000',
        '--sv-surface-elevated': '#0c0c0e',
        '--sv-white': '#121215',
        '--sv-ink': '#e0ddd8',
        '--sv-ink-soft': '#b8b4ae',
        '--sv-ink-dim': '#928e88',
        '--sv-ink-faint': '#85817b',
        '--sv-line': '#1d1d21',
        '--sv-line-strong': '#2f2f36',
        '--sv-pink': '#242220',
        '--sv-pink-light': '#161514',
        '--sv-pink-medium': '#383430',
        '--sv-pink-deep': '#c8c4bc',
        '--sv-pink-dark': '#dad6ce',
        '--sv-pink-deep-rgb': '200, 196, 188',
        '--sv-accent-fg': '#0a0a0b',
        '--sv-user-bg': '#121215',
        '--sv-user-fg': '#e6e3de',
        '--sv-user-border': '#28282e',
        '--sv-block-bg': '#18181c',
        '--sv-block-fg': '#e0ddd8',
      },
      darkExtras: {
        '--sv-ink-supreme': '#a6a29c',
        '--sv-red': '#c4524c',
        '--sv-red-deep': '#d46c66',
        '--sv-yellow': '#b89438',
        '--sv-yellow-deep': '#c9a64c',
        '--sv-green': '#368a5c',
        '--sv-green-deep': '#49a070',
        '--sv-orange': '#bd7838',
        '--sv-purple': '#926ab5',
      },
    },
  },
];

/** 合法配色 id 集合(含默认配色)。 */
export const PALETTE_IDS: ReadonlySet<string> = new Set(PALETTES.map((p) => p.id));

/** 按 id 取配色定义;未知 id 回落默认。 */
export function paletteById(id: string): PaletteDefinition {
  const resolved = resolvePaletteId(id);
  return PALETTES.find((p) => p.id === resolved) ?? PALETTES[0];
}

/** 校验并归一任意字符串(含老版本配色 ID 自动迁移):合法返回对应 id,否则回落默认。 */
export function resolvePaletteId(raw: string | null | undefined): string {
  if (!raw) return DEFAULT_PALETTE_ID;
  if (PALETTE_IDS.has(raw)) return raw;
  const alias = PALETTE_LEGACY_ALIASES[raw];
  if (alias && PALETTE_IDS.has(alias)) return alias;
  return DEFAULT_PALETTE_ID;
}
