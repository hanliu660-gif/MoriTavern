import { anchors, entryMs, flightMs, flightStart, motionMs, openingPose, readerBreakpoint, type Anchor, type Landing, type Skin } from './opening';
import { flightLayer, material, tile, transform } from './openingArt';
import { unfold } from './openingEntry';
import { drawSpread, pageFrames } from './openingPaper';

const active = new WeakMap<Document, () => void>();
export function stopReaderMotion(doc: Document) { active.get(doc)?.(); }

interface Target extends Landing {
  box: DOMRect;
  a: Anchor; button: HTMLButtonElement; buttonOpacity: number; symbolOpacity: number; source: SVGSVGElement; height: number; color: string; opacity: number;
}

// 在创建动画层前一次性读完四个按钮。只测固定节点，避免遍历消息列表和逐帧强制布局。
function measure(chat: HTMLElement, stage: DOMRect, a: Anchor): Target | null {
  const button = chat.querySelector<HTMLButtonElement>(a.selector);
  const source = button?.querySelector<SVGUseElement>('svg use[href="#i-' + a.glyph + '"]')?.ownerSVGElement;
  const view = chat.ownerDocument.defaultView;
  if (!source || !view || !button) return null;
  const r = source.getBoundingClientRect();
  if (!r.width || !r.height || r.left < stage.left || r.top < stage.top ||
      r.right > stage.right || r.bottom > stage.bottom) return null;
  let opacity = 1;
  for (let e: Element | null = source; e && e !== chat; e = e.parentElement) {
    const css = view.getComputedStyle(e);
    if (css.visibility !== 'visible' || css.display === 'none' || e.hasAttribute('hidden')) return null;
    opacity *= Number(css.opacity);
    if (e === source || (css.overflowX === 'visible' && css.overflowY === 'visible')) continue;
    const bounds = e.getBoundingClientRect();
    if (css.overflowX !== 'visible' && (r.left < bounds.left - .5 || r.right > bounds.right + .5)) return null;
    if (css.overflowY !== 'visible' && (r.top < bounds.top - .5 || r.bottom > bounds.bottom + .5)) return null;
  }
  if (opacity < .01) return null;
  const s = view.getComputedStyle(source);
  const matrix = s.transform === 'none' ? null : new DOMMatrixReadOnly(s.transform);
  return {
    a, source, button, opacity, color:s.color, box:button.getBoundingClientRect(),
    buttonOpacity:Number(view.getComputedStyle(button).opacity), symbolOpacity:Number(s.opacity),
    x: r.x + r.width / 2 - stage.left, y: r.y + r.height / 2 - stage.top,
    angle: matrix ? Math.atan2(matrix.b,matrix.a) * 180 / Math.PI : 0,
    width: parseFloat(s.width) || r.width, height: parseFloat(s.height) || r.height,
  };
}

type Play = (el: Element, frames: Keyframe[]) => void;
type Pose = ReturnType<typeof openingPose>;
const ease = (t: number) => { const p = Math.min(1,Math.max(0,t)); return p * p * (3 - 2 * p); };

// 翻页时只有书与四枚图标。真实页面已经排好版，透明度不改变首触命中。
export function primeReader(doc: Document, clips: Animation[]) {
  const chat = doc.getElementById('chat');
  if (!chat?.animate) return;
  clips.push(chat.animate([{opacity:0},{opacity:0}],{ id:'mori-entry', duration:entryMs, fill:'both' }));
}

// 四个关键帧把等待和收尾也放在同一条时间轴上。等距的横向控制点还原 smoothstep。
function fade(start: number, end: number, easing = 'cubic-bezier(.33333,0,.66667,1)'): Keyframe[] {
  return [{opacity:0},{opacity:0,offset:(start - flightStart) / flightMs,easing},
    {opacity:1,offset:(end - flightStart) / flightMs},{opacity:1}];
}

export function drawPage(chat: HTMLElement, flight: ReturnType<typeof flightLayer>, paths: Pose[][],
  area: DOMRect, play: Play) {
  const doc = chat.ownerDocument;
  const sheet = pageFrames(paths,area.width,area.height);
  // 变形只发生在装饰层。给真实阅读区套动态 SVG 遮罩会让 WebView 每帧重新栅格化整屏。
  if (doc.defaultView?.CSS?.supports('d',sheet[0].d)) {
    const svg = doc.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;pointer-events:none';
    flight.layer.prepend(svg);
    drawSpread(svg,flight,sheet,area.width,area.height,play);
  }
  // 纸面展开到正文后才显字，上下页边抵达时再依次显出控件。命中区、滚动与排版始终不变。
  play(chat,fade(190,430));
  const column = chat.querySelector(':scope > #stream > .column');
  if (column) play(column,proseFrames());
  for (const [selector, start, end] of [
    [':scope > header',365,496], [':scope > .subPills',370,523],
    [':scope > .composer',389,522], [':scope > .composer textarea',455,594],
  ] as const) {
    const el = chat.querySelector(selector);
    if (el) play(el,fade(start,end));
  }
}

export function proseFrames() {
  return fade(260,499,'cubic-bezier(.38,0,.32,1)');
}

const samples = Array.from({ length: 43 }, (_, i) => i * motionMs / 42);
function fly(layer: HTMLElement, m: ReturnType<typeof material>, target: Target, poses: Pose[], area: DOMRect, play: Play) {
  const { a, source, width:w, height:h } = target;
  const { base, icon, light, color } = tile(layer,m,a,source,w,h);
  // 只变更视觉透明度，真实按钮保留位置、焦点、命中和原有禁用状态。
  // 先画按钮和文字，符号等到最后 1% 的路程再交接，防止同一位置出现双影。
  play(target.button,poses.map(p => ({ opacity:target.buttonOpacity * p.arrival })));
  play(source,poses.map(p => ({ opacity:target.symbolOpacity * p.handoff })));
  play(base,poses.map(p => {
    let face = transform(p.x,p.y,a.size,a.size,p.angle,p.tileScale);
    if (a.key === 'send') {
      // 纸飞机继续沿自身的轨迹走，底板沿着文字方向延展到真实按钮的宽度。
      const join = ease((p.v - .82) / .16), box = target.box;
      const x = p.x + (box.left + box.width / 2 - area.left - p.x) * join;
      const y = p.y + (box.top + box.height / 2 - area.top - p.y) * ease((p.v - .94) / .052);
      const size = (n: number) => p.tileScale * (1 - join) + n / a.size * join;
      face = transform(x,y,a.size,a.size,p.angle,1) + ' scale(' + size(box.width) + ',' + size(box.height) + ')';
    }
    return {transform:face,opacity:p.alpha * p.presence};
  }));
  play(light,poses.map(p => ({
    transform:'translate3d(' + (p.light * 135 - 68) + '%,0,0)', opacity:p.shine * m.shine,
  })));
  play(icon,poses.map(p => ({
    transform: transform(p.x,p.y,w,h,p.angle,p.iconScale),
    opacity:(1 - p.arrival * (1 - target.opacity)) * p.presence,
    // 中途省略颜色关键帧，让浏览器从离纸到抵达连续插值，落位时已经是真实按钮色。
    ...(p.v <= .01 ? { color } : p.arrival > 0 ? { color:target.color } : {}),
  })));
}

// 已在系统书页下显出的同款底纹，网页交接首帧保持全亮。旧壳、缺图或主题不同时仍柔和渐入。
export function revealPaper(stage: HTMLElement, skin: Skin, clips: Animation[], nativePaper = '') {
  const app = stage.querySelector<HTMLElement>(':scope > #app');
  if (!app) return;
  stage.dataset.openingPaper = '';
  const mode = stage.ownerDocument.body.classList.contains('light') ? 'light' : 'dark';
  if (nativePaper === skin + '_' + mode) return;
  const paper = app.animate([{ opacity:0 },{ opacity:1 }],{
    id:'mori-entry', duration:356, easing:'cubic-bezier(.34,0,.42,1)', fill:'both',
  });
  clips.push(paper);
}

// 最终仍由原节点接收触控。按下或滚动时立即撤销本组效果，不改 DOM 顺序、样式或焦点。
interface OpeningPlan {
  paper?: string;
  primer: HTMLElement;
  clips: Animation[];
  done: () => void;
}

export function animateReader(doc: Document, plan?: OpeningPlan) {
  stopReaderMotion(doc);
  const view = doc.defaultView, chat = doc.getElementById('chat'), stage = doc.getElementById('stage');
  if (!view || !stage || !chat?.animate || doc.hidden || doc.documentElement.dataset.motion === 'reduced' ||
      view.matchMedia('(prefers-reduced-motion: reduce)').matches || chat.closest('[inert]') ||
      view.frameElement?.closest('[inert]')) return false;
  const clips: Animation[] = [];
  const events = new AbortController();
  const delay = plan ? flightStart : 0;
  let prepared = false;
  let layer: HTMLElement | undefined, timer = 0;
  let observer: MutationObserver | undefined;
  const stop = () => {
    if (active.get(doc) !== stop) return;
    active.delete(doc);
    events.abort();
    observer?.disconnect();
    view.clearTimeout(timer);
    for (const clip of clips) { clip.onfinish = null; clip.oncancel = null; clip.cancel(); }
    delete stage.dataset.openingPaper;
    layer?.remove();
    if (prepared) plan?.done();
  };
  const play: Play = (el, frames) => {
    clips.push(el.animate(frames,{ id:'mori-open', delay, duration:flightMs, fill:'both' }));
  };
  active.set(doc,stop);
  try {
    const area = stage.getBoundingClientRect();
    if (!area.width || !area.height || area.width >= readerBreakpoint) { stop(); return false; }
    const targets = anchors.map(a => measure(chat,area,a)).filter((t): t is Target => !!t);
    if (targets.length !== anchors.length) { stop(); return false; }
    const skin = doc.body.dataset.skin as Skin;
    if (!['dusk','glass','wood','sage'].includes(skin)) { stop(); return false; }
    const m = material(skin,!doc.body.classList.contains('light'));
    const flight = flightLayer(stage,m,area.width,area.height,!!plan?.paper);
    layer = flight.layer;
    // 纸面和图标复用同一组采样，使用同一 DocumentTimeline。
    const paths = targets.map(t => samples.map(ms => openingPose(t.a,ms,area.width,area.height,t,flight.unit)));
    drawPage(chat,flight,paths,area,play);
    targets.forEach((t,i) => fly(flight.holders[i],m,t,paths[i],area,play));
    if (plan) {
      revealPaper(stage,skin,clips,plan.paper);
      for (const [i,a] of anchors.entries()) clips.push(unfold(flight.holders[i],a));
      // 翻页沿用外层原画，末尾将同一位置交给内层图标。这一帧不用再查布局或建 SVG。
      // 下面的图标铺实后再撤上层，避免两个半透明面相叠时露出背景。
      // 两个图层都静止时完成交接，避免图标已经向外运动时还叠着旧影。
      const joint = (flightStart - 2) / entryMs;
      const timing = { id:'mori-joint', duration:entryMs, fill:'both' } as const;
      clips.push(flight.group.animate([{opacity:0},{opacity:0,offset:joint - .19},{opacity:1,offset:joint - .09},{opacity:1}],timing));
      clips.push(plan.primer.animate([{opacity:1},{opacity:1,offset:joint - .09},{opacity:0,offset:joint},{opacity:0}],timing));
    }
    const opts = { capture:true, passive:true, signal:events.signal };
    for (const event of ['pointerdown','touchstart','wheel','keydown','focusin','visibilitychange']) {
      doc.addEventListener(event,stop,opts);
    }
    view.addEventListener('resize',() => {
      if (stage.clientWidth !== Math.round(area.width) || stage.clientHeight !== Math.round(area.height)) stop();
    },opts);
    view.addEventListener('pagehide',stop,opts);
    view.matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change',stop,opts);
    // WebView 在状态栏和字体同步时可能写回相同的值。只在实际发生变化时结束。
    observer = new MutationObserver(records => {
      if (records.some(({target,attributeName,oldValue}) =>
        attributeName && (target as Element).getAttribute(attributeName) !== oldValue)) stop();
    });
    observer.observe(doc.body,{ attributes:true, attributeOldValue:true, attributeFilter:['data-skin','class'] });
    observer.observe(doc.documentElement,{ attributes:true, attributeOldValue:true, attributeFilter:['data-motion','style'] });
    const app = doc.getElementById('app');
    if (app) observer.observe(app,{ attributes:true, attributeOldValue:true, attributeFilter:['inert'] });
    if (view.frameElement) observer.observe(view.frameElement,{ attributes:true, attributeOldValue:true, attributeFilter:['inert'] });
    clips[0].onfinish = stop;
    clips[0].oncancel = stop;
    timer = view.setTimeout(stop,delay + flightMs + (plan ? 320 : 150));
    plan?.clips.push(...clips);
    prepared = true;
    return true;
  } catch {
    // 个别 WebView 不支持某种关键帧时立即还原真实页面。
    stop();
    return false;
  }
}
