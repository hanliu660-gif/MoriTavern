export type Skin = 'dusk' | 'glass' | 'wood' | 'sage';
export const readerBreakpoint = 926;
export const entryMs = 180;
// 卡片从安卓的 .61 舒展到 .8。保留首帧尺寸，给书页和真实阅读内容留出空间。
export const faceScale = .8;
// 翻书尚未收尾时就开始沿落点运动，仍在第 620ms 交回真实按钮。
export const flightStart = 116;
export const flightMs = 620 - flightStart;
export const motionMs = flightMs;

export function openingSkin(palette: string): Skin {
  switch (palette) {
    case 'lagoon': return 'glass';
    case 'lodge': return 'wood';
    case 'celadon-matte': return 'sage';
    default: return 'dusk';
  }
}

// 只在真实阅读区就绪后展开。资源尚未就绪时先保留无字首帧。
export function openingPhase(ms: number, ready: boolean, released: number | null, mounted: boolean) {
  if (released === null) return ready || ms >= 2200 ? 'release' : 'intro';
  return mounted || ms - released >= 320 ? 'land' : 'wait';
}

// 只认固定按钮及其原生图标。快捷栏、封面、头像、主题选择器均不参与。
export const anchors = [
  { key:'menu', glyph:'menu', selector:':scope > header .hleft button.mobile[aria-label="角色库和会话"]',
    x:-44, y:-39, size:58, tilt:-13, delay:0, end:494, glint:0 },
  { key:'tools', glyph:'layout-grid', selector:':scope > header button.toolBtn',
    x:40, y:-49, size:56, tilt:12, delay:7, end:510, glint:32 },
  { key:'model', glyph:'cpu', selector:':scope > .composer .composeBottom button.modelBtn',
    x:-48, y:40, size:56, tilt:-8, delay:15, end:540, glint:68 },
  { key:'send', glyph:'send', selector:':scope > .composer .composeBottom button.send',
    x:43, y:46, size:61, tilt:12, delay:3, end:527, glint:14 },
] as const;

export type Anchor = typeof anchors[number];
export interface Landing { x: number; y: number; angle: number; width: number }

export const clamp = (x: number) => Math.max(0, Math.min(1, x));
const mix = (x: number, y: number, p: number) => x + (y - x) * p;
const ease = (t: number) => { const p = clamp(t); return p * p * (3 - 2 * p); };

// 所有时刻都在同一条 620ms 时间轴上。平滑曲线的两端速度为零，横向稍微领先。
export function motionAt(a: Anchor, ms: number) {
  const t = clamp((ms - a.delay) / (a.end - flightStart - a.delay));
  const v = ease(t) + .93 * t ** 2 * (1 - t) ** 2;
  const lead = 1 - (1 - v) ** (a.key === 'tools' ? 2.25 : 1.8);
  const shine = Math.sin(Math.PI * clamp((ms - 26 - a.glint) / 246)) ** 2;
  const arrival = a.key === 'send' ? ease((v - .972) / .025) : ease((v - .835) / .15);
  const handoff = ease((v - .992) / .0075);
  return { v, lead, shine, arrival, handoff };
}

export function openingScale(width: number, height: number, fromAndroid = false) {
  // Android 无底板的图标画布为 288dp，矢量书占 .41，网页书以 112px 为单位。
  // 只对原生交接固定起势尺寸，最终的落点仍测量真实控件。
  if (fromAndroid) return 288 * .41 / 112;
  return Math.min(1.13, width / 390, height / 720);
}

export function openingPose(a: Anchor, ms: number, width: number, height: number, dest: Landing, unit = openingScale(width,height)) {
  const { v, lead, shine, arrival, handoff } = motionAt(a, ms);
  // 两个轴直接向实测位置插值。工具箱即使离屏边很远，也不会先越过按钮再回头。
  const x = mix(width / 2 + a.x * unit, dest.x, lead);
  const y = mix(height * .497 + a.y * unit, dest.y, v);
  const angle = mix(a.tilt, dest.angle, lead);
  // 底板只舒展、消隐。发送纸片保留到真实按钮出现，保护深色纸飞机的对比度。
  const alpha = 1 - (a.key === 'send' ? arrival : ease((v - .36) / .53));
  const presence = (1 - .08 * ease(v)) * (1 - handoff);
  return {
    x, y, angle, v, arrival, handoff, shine, presence, alpha,
    tileScale: unit * faceScale * (1 + .055 * v),
    iconScale: mix(a.size * unit * .522 * faceScale, dest.width, ease(lead)) / dest.width,
    light: clamp((ms - 26 - a.glint) / 246),
  };
}
