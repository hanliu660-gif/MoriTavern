import { entryMs, openingPhase, type Skin } from './opening';
import { animateReader, primeReader, stopReaderMotion } from './openingScene';
import { paintPrimer } from './openingArt';
import { enterFromIcon } from './openingEntry';

export function readerDocument() {
  const frame = document.querySelector<HTMLIFrameElement>('iframe.mori-volume');
  const doc = frame?.contentDocument;
  if (doc?.readyState !== 'complete' || !doc.querySelector<HTMLElement>('#chat .inputBox')?.offsetWidth) return null;
  return doc;
}

export function startOpening(surface: HTMLElement, skin: Skin, dark: boolean,
  ready: Promise<unknown>, release: () => void, finish: () => void, painted?: () => void) {
  let loaded = false, stopped = false, releasedAt: number | null = null;
  const epoch = performance.now();
  let frame: number | undefined, notified = false;
  let flight: ReturnType<typeof paintPrimer> | undefined;
  let entering = true, started = false, watched: Document | null = null;
  let entry: Animation[] = [];
  const page: Animation[] = [];
  const joined: Animation[] = [];
  function releasePage() {
    for (const clip of page.splice(0)) clip.cancel();
  }
  let widthAtLaunch = 0, heightAtLaunch = 0;
  const controller = new AbortController();
  const timers: number[] = [];
  const later = (fn: () => void, delay: number) => timers.push(window.setTimeout(fn,delay));
  const listen = { capture:true, passive:true, signal:controller.signal };

  function stop() {
    if (stopped) return;
    stopped = true;
    controller.abort();
    for (const id of timers) window.clearTimeout(id);
    if (frame !== undefined) cancelAnimationFrame(frame);
    if (joined.length && watched) stopReaderMotion(watched);
    releasePage();
    for (const clip of entry) { clip.onfinish = null; clip.cancel(); }
  }
  function notify() {
    if (notified) return;
    notified = true;
    painted?.();
  }
  function end() {
    if (stopped) return;
    stop();
    if (releasedAt === null) release();
    notify();
    finish();
  }
  function schedule() {
    if (!stopped && frame === undefined) frame = requestAnimationFrame(tick);
  }
  function beginEntry(resume = false) {
    if (stopped || started || !flight) return;
    started = true;
    // 系统退出只恢复预绘的时间轴，同一帧无需重建 SVG 或回收上一个书影。
    try {
      if (resume) {
        for (const clip of [...entry,...page,...joined]) clip.play();
      }
    } catch { end(); return; }
    // 两段一次启动，由浏览器按同一时间轴接续。只有尚不可测量的页面需要重试。
    if (joined.length) return;
    const launch = () => {
      if (!entering || stopped) return;
      entering = false;
      tick();
    };
    entry[0].onfinish = launch;
    later(launch,entryMs + 64);
  }
  function coordinateEntry(doc: Document) {
    // 旧壳返回布尔值，新壳返回已铺好的纸面名称或 wait。未接管时按原方案渐显。
    const bars = (window as { KedaiSystemBars?: { prepareReaderOpening?: () => boolean | string } }).KedaiSystemBars;
    let native: boolean | string = false;
    try { native = bars?.prepareReaderOpening?.() ?? false; }
    catch { /* 旧壳不等待原生交接。 */ }
    // 在原生窗交接前完成落点测量、路径计算和图层准备。
    const paper = typeof native === 'string' ? native : '';
    flight = paintPrimer(surface,widthAtLaunch,heightAtLaunch,skin,dark,!!paper);
    surface.dataset.revealed = 'true';
    entry = enterFromIcon(flight);
    if (!entry.length) { entering = false; schedule(); return; }
    if (!animateReader(doc,{ primer:flight.group,clips:joined,done:end,paper })) primeReader(doc,page);
    if (!native) { beginEntry(); return; }
    // 系统启动窗撤掉时，下面的网页已经是同一本书。暂停只影响装饰层。
    for (const clip of [...entry,...page,...joined]) {
      clip.pause();
      clip.currentTime = 0;
    }
    const resume = () => beginEntry(true);
    window.addEventListener('mori:launch',resume,{ ...listen, once:true });
    later(resume,140);
  }
  function tick() {
    frame = undefined;
    if (stopped) return;
    try {
      const ms = performance.now() - epoch;
      if (openingPhase(ms,loaded,releasedAt,false) === 'release') {
        releasedAt = ms;
        release();
      }
      if (releasedAt === null) return;
      const doc = readerDocument();
      const width = surface.clientWidth, height = surface.clientHeight;
      if (!doc || !width || !height) {
        if (openingPhase(ms,loaded,releasedAt,false) === 'wait') schedule();
        else end();
        return;
      }
      if (!watched) {
        // 真实阅读页就绪后才预绘交接帧，不创建独立背景。
        watched = doc;
        for (const key of ['pointerdown','touchstart','keydown','wheel','focusin']) doc.addEventListener(key,end,listen);
        widthAtLaunch = width;
        heightAtLaunch = height;
        coordinateEntry(doc);
        notify();
      }
      if (doc !== watched) { end(); return; }
      if (entering) return;
      // 同一个绘制帧里先读取未施加入场效果的真实落点，再接续显现。
      // 中间不能让出事件循环，否则整张主页会先闪出来。
      releasePage();
      animateReader(doc);
      end();
    } catch {
      end();
    }
  }

  const markReady = () => { loaded = true; schedule(); };
  void ready.then(markReady,markReady);
  // 几何变化前还没有动效节点。播放时如真实尺寸变化直接交还页面。
  window.addEventListener('resize',() => {
    if (watched && (surface.clientWidth !== widthAtLaunch || surface.clientHeight !== heightAtLaunch)) end();
  },listen);
  // 进入后台就结束本次开屏，防止 WebView 冻结计时器后在切回时补播。
  surface.ownerDocument.addEventListener('visibilitychange',() => {
    if (surface.ownerDocument.hidden) end();
  },listen);
  window.addEventListener('pagehide',end,listen);
  later(schedule,2200);
  later(end,3000);
  return stop;
}
