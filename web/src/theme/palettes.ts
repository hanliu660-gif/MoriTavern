// palettes.ts —— 四大重拟物世界观主题单一事实源（SSOT）
//
// 职责:
// 1. 聚焦 4 套高辨识重拟物世界观（森屿木屋 / 实体合成器 / 重浮雕陶瓷 / 晨露晶透），
//    每套均原生精调「日光浅色 + 护眼深色」双态材质与 WCAG 对比度；
// 2. `web/src/styles/palettes.css` 由 `tools/generate-tokens.mjs` 自动生成（严禁手改）；
// 3. 每套世界观的独立实体材质与 60fps 物理按压反馈位于 `web/src/theme/worlds/<id>.css`（按需懒加载）。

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
  /** 令牌值;默认世界观(mori)走 tokens.css 基底,不挂 data-palette */
  tokens?: PaletteTokenSet;
}

/** 默认世界观 = 森屿木屋(走 tokens.css 基底 + worlds/mori.css)。 */
export const DEFAULT_PALETTE_ID = 'mori';

/** 旧配色 ID 平滑迁移映射(老用户 localStorage 零感升级,绝不白屏)。 */
export const PALETTE_LEGACY_ALIASES: Readonly<Record<string, string>> = {
  default: 'mori',
  book: 'mori',
  cathedral: 'mori',
  sage: 'mori',
  celadon: 'mori',
  amber: 'mori',
  oat: 'mori',
  proun: 'synth',
  zen: 'synth',
  oled: 'synth',
  iris: 'clay',
  mauve: 'clay',
  glass: 'glass',
  aurora: 'glass',
  mist: 'glass',
};

export const PALETTES: readonly PaletteDefinition[] = [
  {
    id: DEFAULT_PALETTE_ID,
    name: '森屿木屋',
    tag: '胡桃木 × 皮革黄铜',
    motionLabel: '黄铜压铸',
    hint: '浅色日光胡桃书桌 + 缝线森绿皮革 + 装订羊皮纸；深色切为壁炉深夜酒馆与烛光古铜金',
    swatch: ['#f4ebd8', '#253d30', '#c69638'],
    note: '森屿木屋:MoriTavern 默认世界观基底(不挂 data-palette,走 tokens.css + worlds/mori.css)',
  },
  {
    id: 'synth',
    name: '实体合成器',
    tag: 'TE 机械键帽',
    motionLabel: '4px 机械键程',
    hint: '借鉴 Teenage Engineering 工业设计：拉丝铝/黑曜石机身 + 凹陷荧光 OLED 仪表屏 + 物理行程键帽',
    swatch: ['#e6e8e2', '#121614', '#ef5a08'],
    note: '实体合成器:阳极氧化铝白(浅) / 黑曜石哑光合成器(深)',
    tokens: {
      light: {
        '--sv-paper': '#e6e8e2',
        '--sv-surface': '#d7dad2',
        '--sv-surface-elevated': '#f3f4f0',
        '--sv-white': '#f8f9f6',
        '--sv-ink': '#171a18',
        '--sv-ink-soft': '#343835',
        '--sv-ink-dim': '#4c524e',
        '--sv-ink-faint': '#585e5a',
        '--sv-line': '#c4c8be',
        '--sv-line-strong': '#a2a69c',
        '--sv-pink': '#f8d8c6',
        '--sv-pink-light': '#fef4ee',
        '--sv-pink-medium': '#f09e73',
        '--sv-pink-deep': '#b53d05',
        '--sv-pink-dark': '#923003',
        '--sv-pink-deep-rgb': '181, 61, 5',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#dde1d8',
        '--sv-user-fg': '#141715',
        '--sv-user-border': '#aeb3a8',
        '--sv-block-bg': '#121614',
        '--sv-block-fg': '#5ef2a8',
      },
      dark: {
        '--sv-paper': '#141615',
        '--sv-surface': '#1c1f1d',
        '--sv-surface-elevated': '#242826',
        '--sv-white': '#2a2e2c',
        '--sv-ink': '#edf0ed',
        '--sv-ink-soft': '#c4cbc6',
        '--sv-ink-dim': '#9aa39d',
        '--sv-ink-faint': '#8b948e',
        '--sv-line': '#2d322f',
        '--sv-line-strong': '#434a46',
        '--sv-pink': '#3e2112',
        '--sv-pink-light': '#2b180e',
        '--sv-pink-medium': '#7a3c1b',
        '--sv-pink-deep': '#ff7b33',
        '--sv-pink-dark': '#ff9d66',
        '--sv-pink-deep-rgb': '255, 123, 51',
        '--sv-accent-fg': '#170900',
        '--sv-user-bg': '#222624',
        '--sv-user-fg': '#eef2ef',
        '--sv-user-border': '#444c48',
        '--sv-block-bg': '#0a0c0b',
        '--sv-block-fg': '#5ef2a8',
      },
    },
  },
  {
    id: 'clay',
    name: '重浮雕陶瓷',
    tag: '晨露陶泥 / 墨玉黑陶',
    motionLabel: '凸→深凹回弹',
    hint: '强双光源 3D 凹凸浮雕 + 细磨砂陶土颗粒；深色采用墨玉绿灰黑陶，黑夜里依然立体通透不发脏',
    swatch: ['#dde5dc', '#b5c2b4', '#24614b'],
    note: '重浮雕陶瓷:晨露鼠尾草白陶(浅) / 墨玉哑光黑陶(深)',
    tokens: {
      light: {
        '--sv-paper': '#dde5dc',
        '--sv-surface': '#d5dfd4',
        '--sv-surface-elevated': '#e5ede4',
        '--sv-white': '#ebf2ea',
        '--sv-ink': '#1a2821',
        '--sv-ink-soft': '#31443a',
        '--sv-ink-dim': '#42574c',
        '--sv-ink-faint': '#4c6257',
        '--sv-line': '#c6d3c5',
        '--sv-line-strong': '#aabbaa',
        '--sv-pink': '#cde2d6',
        '--sv-pink-light': '#e2f0e8',
        '--sv-pink-medium': '#7ab497',
        '--sv-pink-deep': '#24614b',
        '--sv-pink-dark': '#194a38',
        '--sv-pink-deep-rgb': '36, 97, 75',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#d1e3d7',
        '--sv-user-fg': '#14261e',
        '--sv-user-border': '#a5c3b1',
        '--sv-block-bg': '#1e2c25',
        '--sv-block-fg': '#eef5ee',
      },
      dark: {
        '--sv-paper': '#19211d',
        '--sv-surface': '#1e2823',
        '--sv-surface-elevated': '#24302a',
        '--sv-white': '#2a3731',
        '--sv-ink': '#eaf3ed',
        '--sv-ink-soft': '#c2d4c8',
        '--sv-ink-dim': '#9ab0a2',
        '--sv-ink-faint': '#8da495',
        '--sv-line': '#29362f',
        '--sv-line-strong': '#394b42',
        '--sv-pink': '#1e3a2f',
        '--sv-pink-light': '#172d24',
        '--sv-pink-medium': '#2f5e4b',
        '--sv-pink-deep': '#62c49e',
        '--sv-pink-dark': '#8ddbc0',
        '--sv-pink-deep-rgb': '98, 196, 158',
        '--sv-accent-fg': '#081a13',
        '--sv-user-bg': '#1e332a',
        '--sv-user-fg': '#edf7f1',
        '--sv-user-border': '#335747',
        '--sv-block-bg': '#121815',
        '--sv-block-fg': '#eaf3ed',
      },
    },
  },
  {
    id: 'aqua',
    name: '晨露晶透',
    tag: 'Aqua 果冻拟物',
    motionLabel: '果冻微弹',
    hint: 'Frutiger Aero 晶透复兴：浅色日光晨露果冻高光胶囊；深色切换为深海荧光水母暗翡翠晶透',
    swatch: ['#d4eae0', '#6fd9ad', '#18704e'],
    note: '晨露晶透:日光晨露果冻(浅) / 深海荧光水母晶透(深)',
    tokens: {
      light: {
        '--sv-paper': '#e3f2eb',
        '--sv-surface': '#d4eae0',
        '--sv-surface-elevated': '#f5fcf9',
        '--sv-white': '#fbfefc',
        '--sv-ink': '#102b22',
        '--sv-ink-soft': '#26483c',
        '--sv-ink-dim': '#395e51',
        '--sv-ink-faint': '#446a5d',
        '--sv-line': '#bad8cb',
        '--sv-line-strong': '#92bda9',
        '--sv-pink': '#c2ebda',
        '--sv-pink-light': '#e2f7ee',
        '--sv-pink-medium': '#64c29a',
        '--sv-pink-deep': '#18704e',
        '--sv-pink-dark': '#11573c',
        '--sv-pink-deep-rgb': '24, 112, 78',
        '--sv-accent-fg': '#ffffff',
        '--sv-user-bg': '#d3eee3',
        '--sv-user-fg': '#0e281f',
        '--sv-user-border': '#96cbb5',
        '--sv-block-bg': '#102a22',
        '--sv-block-fg': '#e8f9f1',
      },
      dark: {
        '--sv-paper': '#0b1815',
        '--sv-surface': '#11231f',
        '--sv-surface-elevated': '#17302a',
        '--sv-white': '#1c3a33',
        '--sv-ink': '#e5f6f0',
        '--sv-ink-soft': '#b8dad0',
        '--sv-ink-dim': '#8bb8ab',
        '--sv-ink-faint': '#79a79a',
        '--sv-line': '#1f3c35',
        '--sv-line-strong': '#2f594f',
        '--sv-pink': '#133c32',
        '--sv-pink-light': '#0f2e27',
        '--sv-pink-medium': '#226b59',
        '--sv-pink-deep': '#48d6a4',
        '--sv-pink-dark': '#7de8c2',
        '--sv-pink-deep-rgb': '72, 214, 164',
        '--sv-accent-fg': '#051c15',
        '--sv-user-bg': '#13312a',
        '--sv-user-fg': '#e7faf3',
        '--sv-user-border': '#2a6354',
        '--sv-block-bg': '#081210',
        '--sv-block-fg': '#e4f8f1',
      },
    },
  },
  {
    id: 'glass',
    name: '深海液态玻璃',
    tag: '经典深蓝星辉',
    motionLabel: '流体弹簧',
    hint: '完整保留经典深海星辉蓝黑夜模式与冰川极光悬浮毛玻璃双岛，通透耐看',
    swatch: ['#0f172a', '#38bdf8', '#2563eb'],
    note: '深海液态玻璃:冰川极光白(浅) / 经典深海星辉夜光蓝(深)',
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
];

/** 按 id 查配色;兼容旧版本配色 id 迁移,找不到回落默认森屿木屋。 */
export function resolvePaletteId(id: string | null | undefined): string {
  if (!id) return DEFAULT_PALETTE_ID;
  const mapped = PALETTE_LEGACY_ALIASES[id] ?? id;
  return PALETTES.some((p) => p.id === mapped) ? mapped : DEFAULT_PALETTE_ID;
}

export function paletteById(id: string | null | undefined): PaletteDefinition {
  const resolved = resolvePaletteId(id);
  return PALETTES.find((p) => p.id === resolved) ?? PALETTES[0];
}
