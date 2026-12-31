// @vitest-environment happy-dom
import { pageFrames } from './openingPaper';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { launchBook } from './launchBook';
import { animateReader, drawPage, proseFrames, revealPaper, stopReaderMotion } from './openingScene';
import { startOpening } from './startOpening';
import { enterFromIcon } from './openingEntry';
import { flightLayer, paintPrimer, material, tileColors } from './openingArt';
import { anchors, entryMs, flightMs, flightStart, motionMs, openingPose } from './opening';

const active: Array<{ el: Element; frames: Keyframe[]; opt: KeyframeAnimationOptions; cancel: () => void; pause: () => void; play: () => void; currentTime: number }> = [];
const original = Object.getOwnPropertyDescriptor(Element.prototype, 'animate');
let surface: HTMLDivElement;
function required<T>(value: T | undefined | null): T {
  if (value == null) throw new Error('缺少开场动画元素或关键帧');
  return value;
}
function attachReader() {
  const frame = document.createElement('iframe');
  frame.className = 'mori-volume';
  document.body.append(frame);
  const doc = document.implementation.createHTMLDocument('');
  Object.defineProperty(frame, 'contentDocument', { value:doc, configurable:true });
  Object.defineProperty(doc, 'readyState', { value:'complete', configurable:true });
  doc.body.innerHTML = '<div id="chat"><button class="inputBox">输入</button></div>';
  Object.defineProperty(required(doc.querySelector('.inputBox')), 'offsetWidth', { value:240 });
  return doc;
}
beforeEach(() => {
  vi.useFakeTimers();
  active.length = 0;
  surface = document.createElement('div');
  Object.defineProperties(surface, { clientWidth:{ value:390 }, clientHeight:{ value:844 } });
  document.body.append(surface);
  Object.defineProperty(Element.prototype, 'animate', {
    configurable:true, value(this: Element, frames: Keyframe[], opt: KeyframeAnimationOptions) {
      const clip = { el:this, frames, opt, cancel:vi.fn(), pause:vi.fn(), play:vi.fn(), currentTime:NaN };
      active.push(clip);
      return clip;
    },
  });
});
afterEach(() => {
  stopReaderMotion(document);
  surface.remove();
  document.querySelector('iframe.mori-volume')?.remove();
  if (original) Object.defineProperty(Element.prototype,'animate',original);
  else Reflect.deleteProperty(Element.prototype,'animate');
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it('冷启动沿用安卓桌面图标，在其下只绘制四个固定控件', () => {
  const flight = paintPrimer(surface,390,844,'glass',true);
  enterFromIcon(flight);
  expect(surface.querySelectorAll('[data-landing]')).toHaveLength(4);
  expect(surface.querySelector('[data-launch-icon]')).toBeNull();
  expect(surface.textContent).toBe('');
  expect(active.some(a => a.el === flight.group)).toBe(false);
  expect(flight.group.style.opacity).not.toBe('0');
  expect(flight.group.querySelectorAll('svg')).toHaveLength(4);
});
it('首帧到飞行沿用相同的主题图案，只在纸片上逐渐加入纹理和阴影', () => {
  for (const skin of ['dusk','glass','wood','sage'] as const) for (const dark of [false,true]) {
    const flight = paintPrimer(surface,390,844,skin,dark);
    enterFromIcon(flight);
    for (const [i,{ base,finish,rim }] of flight.faces.entries()) {
      const { color,fill } = tileColors(flight.material,anchors[i].key);
      const ink = required(flight.holders[i].querySelector<SVGSVGElement>('svg'));
      expect(ink.style.color).toBe(color);
      expect(base.style.background).toContain(fill);
      expect(required(active.find(a => a.el === base)).frames[0].boxShadow).toContain(rim);
      const frames = required(active.find(a => a.el === finish)).frames;
      expect(frames[0]).toEqual({ opacity:0 });
      expect(frames.at(-1)).toEqual({ opacity:1 });
      expect(Number(frames[2].offset) - Number(frames[1].offset)).toBeGreaterThan(.54);
      expect(frames[2].offset).toBeLessThan(.79);
      expect(active.some(a => a.el === ink)).toBe(false);
    }
  }
});
it('四主题日夜从翻书第一帧起各自使用对应的书封、纸面、嫩芽和叶脉', () => {
  const schemes = new Set<string>();
  for (const skin of ['dusk','glass','wood','sage'] as const) for (const dark of [false,true]) {
    const { book:b } = material(skin,dark);
    const group = document.createElement('div');
    surface.replaceChildren(group);
    const { front, rear, leaf } = launchBook(surface,group,84,b);
    const stops = (el: SVGSVGElement) => Array.from(el.querySelectorAll('stop'),s => s.getAttribute('stop-color'));
    expect(stops(rear)).toEqual([b.coverTop,b.coverBase]);
    expect(stops(front)).toEqual([b.pageTop,b.pageBase]);
    expect(stops(leaf)).toEqual([b.leafTop,b.leafBase,b.leafBase,b.vein]);
    schemes.add(stops(leaf).join());
  }
  expect(schemes.size).toBe(8);
});

it('在系统书页退场前先绘好同一姿态，收到通知只续播一次，卸载后清理过渡和计时', async () => {
  const prepareReaderOpening = vi.fn(() => true);
  vi.stubGlobal('KedaiSystemBars',{ prepareReaderOpening });
  const release = vi.fn(), finish = vi.fn();
  const stop = startOpening(surface,'dusk',true,Promise.resolve(),release,finish);
  await vi.advanceTimersByTimeAsync(35);
  expect(prepareReaderOpening).not.toHaveBeenCalled();
  attachReader();
  await vi.advanceTimersByTimeAsync(35);
  expect(prepareReaderOpening).toHaveBeenCalledOnce();
  const n = active.length;
  expect(n).toBeGreaterThan(0);
  expect(surface.querySelectorAll('[data-launch-page]')).toHaveLength(2);
  expect(surface.querySelectorAll('svg[viewBox="0 0 512 512"]')).toHaveLength(3);
  for (const clip of active) {
    expect(clip.pause).toHaveBeenCalledOnce();
    expect(clip.currentTime).toBe(0);
    expect(clip.play).not.toHaveBeenCalled();
  }
  window.dispatchEvent(new Event('mori:launch'));
  window.dispatchEvent(new Event('mori:launch'));
  expect(active).toHaveLength(n);
  for (const clip of active) expect(clip.play).toHaveBeenCalledOnce();
  stop();
  await vi.advanceTimersByTimeAsync(3200);
  expect(release).toHaveBeenCalledOnce();
  expect(finish).not.toHaveBeenCalled();
  expect(active.every(a => vi.mocked(a.cancel).mock.calls.length === 1)).toBe(true);
});
it('通知系统前正文和上下栏都已藏好，首触在同一次事件中还原全部节点', async () => {
  const doc = attachReader(), chat = required(doc.getElementById('chat'));
  chat.insertAdjacentHTML('afterbegin','<header></header><div class="subPills"></div><section id="stream"></section><div class="composer"></div>');
  const input = required(chat.querySelector('button'));
  required(chat.querySelector('.composer')).append(input);
  vi.stubGlobal('KedaiSystemBars',{ prepareReaderOpening: () => true });
  const painted = vi.fn(() => active.filter(a => a.el.ownerDocument === doc));
  const stop = startOpening(surface,'glass',false,Promise.resolve(),vi.fn(),vi.fn(),painted);
  try {
    await vi.advanceTimersByTimeAsync(50);
    expect(painted).toHaveBeenCalledOnce();
    const page: typeof active = painted.mock.results[0].value!;
    expect(page).toHaveLength(1);
    for (const clip of page) {
      expect(clip.frames[0].opacity).toBe(0);
      expect(clip.currentTime).toBe(0);
      expect(clip.pause).toHaveBeenCalledOnce();
      expect(clip.el).toBe(chat);
      expect(clip.frames.at(-1)?.opacity).toBe(0);
    }
    window.dispatchEvent(new Event('mori:launch'));
    for (const clip of page) expect(clip.play).toHaveBeenCalledOnce();
    const hit = vi.fn(() => page.every(a => vi.mocked(a.cancel).mock.calls.length === 1));
    input.addEventListener('pointerdown',hit);
    const press = new Event('pointerdown',{bubbles:true,cancelable:true});
    input.dispatchEvent(press);
    expect(hit).toHaveReturnedWith(true);
    expect(press.defaultPrevented).toBe(false);
    expect(chat.contains(input)).toBe(true);
  } finally { stop(); }
});

it('落点尚不可用时保留纸面，取消后不让迟到的完成事件重复结束', async () => {
  const doc = attachReader(), finish = vi.fn();
  const stop = startOpening(surface,'dusk',true,Promise.resolve(),vi.fn(),finish);
  try {
    await vi.advanceTimersByTimeAsync(48);
    const first = active[0] as typeof active[number] & { onfinish: (() => void) | null };
    const late = first.onfinish;
    expect(late).toBeTypeOf('function');
    doc.dispatchEvent(new Event('touchstart'));
    expect(first.onfinish).toBeNull();
    late?.();
    await vi.advanceTimersByTimeAsync(3200);
    expect(finish).toHaveBeenCalledOnce();
    expect(active.every(c => vi.mocked(c.cancel).mock.calls.length === 1)).toBe(true);
  } finally { stop(); }
});

it('翻书即渐显真实阅读区的底纹，正文、飞行图标和触控不挂在新的遮挡层上', () => {
  for (const skin of ['dusk','glass','wood','sage'] as const) {
    const stage = document.createElement('div');
    const clips: Animation[] = [];
    revealPaper(stage,skin,clips);
    expect(clips).toHaveLength(0);
    stage.innerHTML = '<div id="app"><div id="chat"></div></div>';
    const shape = stage.innerHTML;
    revealPaper(stage,skin,clips);
    expect(stage.innerHTML).toBe(shape);
    expect(stage.hasAttribute('data-opening-paper')).toBe(true);
    expect(clips).toHaveLength(1);
    const { el,frames,opt } = required(active.at(-1));
    expect(el).toBe(stage.firstElementChild);
    expect(frames).toEqual([{ opacity:0 },{ opacity:1 }]);
    expect(opt.delay ?? 0).toBe(0);
    expect(Number(opt.duration)).toBeGreaterThan(entryMs);
    expect(Number(opt.duration)).toBeLessThan(entryMs + flightMs / 2);
  }
});

it('翻书与飞行重叠，原位浮现只改变不透明度，不移动或缩放长消息', () => {
  expect(flightStart).toBeLessThan(entryMs);
  expect(flightStart + flightMs).toBe(620);
  const frames = proseFrames();
  expect(frames.every(frame => !('transform' in frame))).toBe(true);
  expect(frames.map(frame => frame.opacity)).toEqual([0,0,1,1]);
  expect(frames[1].easing).toContain('cubic-bezier');
  expect(flightStart + Number(frames[1].offset) * flightMs).toBeGreaterThan(entryMs);
  expect(Number(frames[2].offset)).toBeLessThan(1);
});

it('四角跟随各自飞行位置，中途只向外展开，落位前已经覆盖屏幕', () => {
  const ends = [[29,60],[275,60],[37,786],[305,787]];
  const paths = anchors.map((a,i) => Array.from({length:101},(_,j) =>
    openingPose(a,j * motionMs / 100,390,844,{x:ends[i][0],y:ends[i][1],width:18,angle:0})));
  const sheet = pageFrames(paths,390,844);
  const [menu,tools,send,model] = sheet[21].vertices;
  expect(menu.y).toBeLessThan(tools.y);
  expect(send.y).toBeGreaterThan(model.y);
  expect(model.y).toBeCloseTo(paths[2][21].y,2);
  // 两侧先越过屏边，上下页随后展开，工具箱仍停在屏内。
  expect(sheet[46].vertices[0].x).toBeLessThan(0);
  expect(sheet[46].vertices[1].x).toBeGreaterThan(390);
  expect(paths[1][46].x).toBeLessThanOrEqual(275);
  expect(sheet[46].d).toContain('Q');
  for (let i = 1; i < sheet.length; i++) {
    const before = sheet[i-1].vertices;
    sheet[i].vertices.forEach((p,k) => {
      expect((p.x - before[k].x) * (k === 0 || k === 3 ? -1 : 1)).toBeGreaterThanOrEqual(-.0001);
      expect((p.y - before[k].y) * (k < 2 ? -1 : 1)).toBeGreaterThanOrEqual(-.0001);
    });
  }
  for (const v of sheet[74].vertices) {
    expect(v.x < -20 || v.x > 410).toBe(true);
    expect(v.y < -20 || v.y > 864).toBe(true);
  }
});

it('纸页只在装饰层变形，阅读区按展开顺序原地浮现，不逐帧重画遮罩', () => {
  vi.stubGlobal('CSS',{ supports:() => true });
  const chat = document.createElement('div');
  chat.innerHTML = '<header></header><div class="subPills"></div><div id="stream"><div class="column"></div></div>' +
    '<div class="composer"><textarea></textarea></div>';
  surface.append(chat);
  const flight = flightLayer(surface,material('dusk',true),390,844);
  const paths = anchors.map((a,i) => Array.from({length:43},(_,j) =>
    openingPose(a,j * motionMs / 42,390,844,{x:i % 2 ? 300 : 36,y:i < 2 ? 60 : 786,width:18,angle:0})));
  const frames = new Map<Element,Keyframe[]>();
  drawPage(chat,flight,paths,new DOMRect(0,0,390,844),(el,keys) => frames.set(el,keys));
  expect(flight.layer.querySelector('mask')).toBeNull();
  const page = required(flight.layer.querySelector('svg > path'));
  const border = required(frames.get(page));
  expect(border[0].d).toContain('Q');
  expect(border[0].d).not.toEqual(required(border.at(-1)).d);
  expect(required(border.at(-1)).opacity).toBe(0);
  expect(required(border.at(-2)).offset).toBeLessThan(.8);
  expect(border.at(-1)).toEqual({ ...border.at(-2),offset:1 });
  let last = -1;
  for (const el of [chat,...['.column','header','.composer','textarea'].map(q => chat.querySelector(q)!)]) {
    const fade = required(frames.get(el));
    expect(fade.map(f => f.opacity)).toEqual([0,0,1,1]);
    expect(fade.every(f => Object.keys(f).every(k => ['opacity','offset','easing'].includes(k)))).toBe(true);
    expect(fade[1].offset).toBeGreaterThan(last);
    expect(fade[2].offset).toBeLessThan(1);
    last = Number(fade[1].offset);
  }
});

it('每个落点按自己的路程接替图案，飞行中途没有第二套图标', () => {
  for (const a of anchors) {
    let last = 0;
    for (let ms = 0; ms <= motionMs; ms += 5) {
      const p = openingPose(a,ms,390,844,{ x:35,y:60,width:16,angle:0 });
      if (ms <= motionMs / 2) expect(p.handoff).toBe(0);
      expect(p.arrival).toBeGreaterThanOrEqual(p.handoff);
      if (p.handoff > 0) expect(Math.hypot(p.x - 35,p.y - 60)).toBeLessThan(6);
      expect(p.handoff).toBeGreaterThanOrEqual(last);
      expect(p.presence + p.handoff).toBeGreaterThanOrEqual(.919);
      expect(p.presence + p.handoff).toBeLessThanOrEqual(1.00001);
      last = p.handoff;
    }
    expect(last).toBe(1);
  }
});

it('实际阅读区已挂载但原生通知丢失时也会放行，晚到事件不能重播', async () => {
  attachReader();
  vi.stubGlobal('KedaiSystemBars',{ prepareReaderOpening: () => true });
  const release = vi.fn(), finish = vi.fn();
  const stop = startOpening(surface,'sage',false,Promise.resolve(),release,finish);
  await vi.advanceTimersByTimeAsync(750);
  expect(active.length).toBeGreaterThan(0);
  expect(release).toHaveBeenCalledOnce();
  expect(finish).toHaveBeenCalledOnce();
  const n = active.length;
  window.dispatchEvent(new Event('mori:launch'));
  await vi.advanceTimersByTimeAsync(3000);
  expect(active).toHaveLength(n);
  expect(finish).toHaveBeenCalledOnce();
  stop();
});
it('启动数据未就绪时不逐帧轮询，超时放行且不会因迟到的就绪信号重启', async () => {
  let ready!: () => void;
  const promise = new Promise<void>(resolve => { ready = resolve; });
  const raf = vi.spyOn(window,'requestAnimationFrame');
  const release = vi.fn(), finish = vi.fn();
  const stop = startOpening(surface,'sage',true,promise,release,finish);
  await vi.advanceTimersByTimeAsync(2000);
  expect(raf.mock.calls.length).toBeLessThan(5);
  expect(release).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(800);
  expect(release).toHaveBeenCalledOnce();
  expect(finish).toHaveBeenCalledOnce();
  ready();
  await vi.advanceTimersByTimeAsync(400);
  expect(finish).toHaveBeenCalledOnce();
  raf.mockRestore();
  stop();
});

it('原生放行须等真实阅读页有布局，预绘层有尺寸也不能抢先通知', async () => {
  const box = document.createElement('div');
  let extent = 0;
  Object.defineProperties(box,{ clientWidth:{ get:() => extent }, clientHeight:{ get:() => extent * 2 } });
  const painted = vi.fn();
  const stop = startOpening(box,'wood',false,Promise.resolve(),vi.fn(),vi.fn(),painted);
  await vi.advanceTimersByTimeAsync(32);
  expect(painted).not.toHaveBeenCalled();
  extent = 380;
  await vi.advanceTimersByTimeAsync(32);
  expect(painted).not.toHaveBeenCalled();
  attachReader();
  await vi.advanceTimersByTimeAsync(64);
  expect(painted).toHaveBeenCalledOnce();
  expect(box.querySelectorAll('[data-landing]')).toHaveLength(4);
  window.dispatchEvent(new Event('resize'));
  await vi.advanceTimersByTimeAsync(20);
  expect(painted).toHaveBeenCalledOnce();
  stop();
});

it.each([0, 650, 1999, 2000, 18000, 60000])('开屏中途退后台 %i 毫秒后不接着播，旧版恢复通知也不重播', async ms => {
  const release = vi.fn(), finish = vi.fn();
  const hidden = vi.spyOn(document,'hidden','get').mockReturnValue(false);
  attachReader();
  const stop = startOpening(surface,'glass',true,Promise.resolve(),release,finish);
  await vi.advanceTimersByTimeAsync(50);
  try {
    const n = active.length;
    expect(n).toBeGreaterThan(0);
    hidden.mockReturnValue(true);
    document.dispatchEvent(new Event('visibilitychange'));
    expect(finish).toHaveBeenCalledOnce();
    expect(active.every(a => vi.mocked(a.cancel).mock.calls.length === 1)).toBe(true);
    await vi.advanceTimersByTimeAsync(ms);
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event('visibilitychange'));
    for (const launcher of [false, true]) {
      window.dispatchEvent(new CustomEvent('mori:resume',{ detail:{ backgroundMs:ms, launcher } }));
    }
    window.dispatchEvent(new Event('mori:launch'));
    await vi.advanceTimersByTimeAsync(3200);
    expect(active).toHaveLength(n);
    expect(release).toHaveBeenCalledOnce();
    expect(finish).toHaveBeenCalledOnce();
  } finally {
    stop();
    hidden.mockRestore();
  }
});

it('网页接手时四枚图标保持原生终态，在书页周围错峰舒展', () => {
  const flight = paintPrimer(surface,390,844,'glass',true);
  enterFromIcon(flight);
  const front = required(surface.querySelector('[data-launch-page="front"]'));
  const rear = required(surface.querySelector('[data-launch-page="rear"]'));
  expect(front).toBeTruthy();
  expect(rear).toBeTruthy();
  expect(rear.compareDocumentPosition(flight.group) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(front.compareDocumentPosition(flight.group) & Node.DOCUMENT_POSITION_PRECEDING).toBeTruthy();
  const items = active.filter(a => (a.el as HTMLElement).dataset.launchItem);
  expect(items.map(a => (a.el as HTMLElement).dataset.launchItem)).toEqual(anchors.map(a => a.key));
  const durations = items.map(a => Number(a.opt.duration));
  expect(new Set(durations).size).toBe(4);
  expect(Math.min(...durations)).toBe(entryMs);
  expect(Math.max(...durations)).toBeLessThan(230);
  for (const { frames,opt } of items) {
    expect(opt.easing).toContain('cubic-bezier');
    const start = Number(/scale\(([^)]+)/.exec(String(frames[0].transform))![1]);
    const first = openingPose(anchors[0],0,390,844,{ x:29,y:60,width:18,angle:0 });
    expect(first.tileScale * start).toBeCloseTo(.61,5);
    expect(frames.at(-1)?.transform).toBe('scale(1)');
  }
  for (const side of [front,rear]) {
    const frames = required(active.find(a => a.el === side)).frames;
    expect(frames.at(-1)?.opacity).toBe(0);
    let width = 1;
    for (const frame of frames) {
      const x = Number(/scale\(([^,]+)/.exec(String(frame.transform))![1]);
      expect(x).toBeGreaterThanOrEqual(width);
      expect(String(frame.transform)).toContain('translate3d(0,0px,0)');
      width = x;
    }
  }
  expect(surface.querySelector('[data-launch-icon]')).toBeNull();
});


it('缩放后的书页与嫩芽同心，按钮位于前后页之间且没有外部图片', () => {
  const group = document.createElement('div');
  surface.append(group);
  const { rear, front, leaf } = launchBook(surface, group, 84, material('sage',false).book);
  expect([...surface.children]).toEqual([rear, group, front, leaf]);
  for (const svg of [rear, front, leaf]) {
    expect(svg.getAttribute('viewBox')).toBe('0 0 512 512');
    expect(svg.style.opacity).toBe('1');
    expect(svg.style.width).toBe('84px');
    expect(svg.style.margin).toBe('-42px');
    expect(svg.style.pointerEvents).toBe('none');
    expect(svg.querySelector('image, use, text')).toBeNull();
    expect(svg.querySelector('path')).not.toBeNull();
  }
});

it('舞台缺失、遮罩和视口不可测时保留真实内容且不启动动效', () => {
  expect(animateReader(document)).toBe(false);
  surface.id = 'stage';
  const chat = document.createElement('div');
  chat.id = 'chat';
  chat.textContent = '原有草稿';
  surface.append(chat);
  surface.setAttribute('inert','');
  expect(animateReader(document)).toBe(false);
  surface.removeAttribute('inert');
  expect(animateReader(document)).toBe(false);
  expect(active).toHaveLength(0);
  expect(surface.textContent).toBe('原有草稿');
});

it('四主题日夜入场和落位都只创建图标，不创建整屏背景或光层', async () => {
  const { flightLayer } = await import('./openingArt');
  for (const skin of ['glass','dusk','wood','sage'] as const) for (const dark of [false,true]) {
    const first = paintPrimer(surface,390,844,skin,dark);
    const next = flightLayer(document.createElement('div'),material(skin,dark),390,844);
    expect(surface.style.background).toBe('transparent');
    for (const flight of [first,next]) {
      expect([...flight.layer.children]).toEqual([flight.group]);
      expect(flight.layer.style.pointerEvents).toBe('none');
      expect(flight.group.childElementCount).toBe(4);
    }
  }
});

it('翻书过程中重复收到窗口尺寸通知时，不会卸掉正在播放的书页', async () => {
  attachReader();
  const stop = startOpening(surface,'glass',false,Promise.resolve(),vi.fn(),vi.fn());
  await vi.advanceTimersByTimeAsync(40);
  try {
    const front = surface.querySelector('[data-launch-page="front"]');
    expect(front).toBeTruthy();
    window.dispatchEvent(new Event('resize'));
    await vi.advanceTimersByTimeAsync(34);
    expect(surface.querySelector('[data-launch-page="front"]')).toBe(front);
  } finally {
    stop();
  }
});

it('正文就绪就撤底，书页还在展开时首次按下也透传给真实按钮', async () => {
  const doc = attachReader();
  const release = vi.fn();
  const finish = vi.fn();
  const stop = startOpening(surface,'glass',false,Promise.resolve(),release,finish);
  try {
    await vi.advanceTimersByTimeAsync(50);
    expect(release).toHaveBeenCalledOnce();
    expect(surface.style.background).toBe('transparent');
    expect(finish).not.toHaveBeenCalled();
    const hit = vi.fn(), input = doc.querySelector('button')!;
    input.addEventListener('pointerdown',hit);
    const press = new Event('pointerdown',{bubbles:true,cancelable:true});
    input.dispatchEvent(press);
    expect(hit).toHaveBeenCalledOnce();
    expect(press.defaultPrevented).toBe(false);
    expect(finish).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(3200);
    expect(finish).toHaveBeenCalledOnce();
  } finally {
    stop();
  }
});

it('加载期间没有书页、图标或任何独立底图，阅读页挂载失败不会卡住安卓启动窗', async () => {
  const release = vi.fn(), finish = vi.fn(), painted = vi.fn();
  const stop = startOpening(surface,'wood',true,new Promise(() => {}),release,finish,painted);
  await vi.advanceTimersByTimeAsync(1900);
  expect(surface.childElementCount).toBe(0);
  expect(painted).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1300);
  expect(painted).toHaveBeenCalledOnce();
  expect(release).toHaveBeenCalledOnce();
  expect(finish).toHaveBeenCalledOnce();
  stop();
});

it('系统交接前触摸就撤销预绘，迟到通知和超时不会重启', async () => {
  const doc = attachReader();
  vi.stubGlobal('KedaiSystemBars',{ prepareReaderOpening: () => true });
  const finish = vi.fn();
  const stop = startOpening(surface,'sage',false,Promise.resolve(),vi.fn(),finish);
  await vi.advanceTimersByTimeAsync(50);
  expect(active.length).toBeGreaterThan(0);
  doc.dispatchEvent(new Event('pointerdown'));
  window.dispatchEvent(new Event('mori:launch'));
  await vi.advanceTimersByTimeAsync(500);
  expect(finish).toHaveBeenCalledOnce();
  for (const clip of active) {
    expect(clip.play).not.toHaveBeenCalled();
    expect(clip.cancel).toHaveBeenCalledOnce();
  }
  stop();
});

it('仅在原生已经铺好相同主题的底纹时，预绘首帧不重复淡入', () => {
  const doc = document.implementation.createHTMLDocument('');
  const stage = doc.createElement('div');
  stage.innerHTML = '<div id="app"><div id="chat"></div></div>';
  for (const skin of ['glass','wood','dusk','sage'] as const) for (const mode of ['light','dark']) {
    doc.body.className = mode;
    const clips: Animation[] = [];
    revealPaper(stage,skin,clips,skin + '_' + mode);
    expect(stage.hasAttribute('data-opening-paper')).toBe(true);
    expect(clips).toHaveLength(0);
    revealPaper(stage,skin,clips,skin + (mode === 'dark' ? '_light' : '_dark'));
    revealPaper(stage,skin,clips,'wait');
    expect(clips).toHaveLength(2);
  }
});

it('移动端交接沿用同一尺寸的系统书，光晕从透明起势，不在首帧骤亮', () => {
  for (const w of [360,390,412,480]) {
    const primer = paintPrimer(surface,w,844,'dusk',true,true);
    const n = active.length;
    enterFromIcon(primer);
    expect(primer.unit * 112).toBeCloseTo(118.08,3);
    const halo = active[n].frames;
    expect(halo[0].opacity).toBe(0);
    expect(Number(halo[1].opacity)).toBeLessThanOrEqual(.5);
    expect(Number(halo[1].offset)).toBeGreaterThan(.4);
    expect(halo.at(-1)?.opacity).toBe(0);
    for (const a of anchors) {
      const dest = {x:28,y:65,angle:0,width:20};
      const first = openingPose(a,0,w,844,dest,primer.unit);
      expect(first.x - w / 2).toBeCloseTo(a.x * primer.unit,4);
      const end = openingPose(a,motionMs,w,844,dest,primer.unit);
      expect(end.x).toBeCloseTo(dest.x,4);
      expect(end.y).toBeCloseTo(dest.y,4);
    }
  }
});
