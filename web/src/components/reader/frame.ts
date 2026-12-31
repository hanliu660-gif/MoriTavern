// 体验版的全局选择器和素材只进入阅读页，与互动卡片样式分离。
// 框架文档只含随包提供的静态资源。所有用户文本和事件由 Vue 绑定。
import { watch } from 'vue';
import { safeModeActive } from '../../composables/useSafeMode';
import layout from './original/style.css?inline';
import materials from './original/themes.css?inline';
import trial from './original/trial.css?inline';
import icons from './original/icons.svg?raw';
import integrations from './reader.css?inline';
import motion from './motion.css?inline';
import actions from '../../theme/actionButtons.css?inline';
import pageTurn from './pageTurn.css?inline';

const plates = import.meta.glob<string>(['../../theme/worlds/art/*.webp', './original/*.webp'], {
  eager: true, query: '?url', import: 'default',
});
const vars = Object.entries(plates).map(([name, url]) =>
  '--plate-' + name.slice(name.lastIndexOf('/') + 1).split('.')[0] + ':url("' + url + '");',
).join('');
export const shell = `<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<style>:root{${vars}}
${layout}
${materials}
${trial}
${integrations}
${motion}
${actions}
${pageTurn}</style></head><body>
<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0" style="position:absolute" aria-hidden="true"><defs>${icons}</defs></svg>
<main id="demo"><div id="stage"></div></main></body></html>`;

// srcdoc 不继承宿主变量。首次渲染前和旋转、键盘变化后只同步四边的实际值。
export function observeSafeArea(host: HTMLElement, page: HTMLElement): () => void {
  const sync = () => {
    const style = getComputedStyle(host);
    for (const name of ['--safe-top', '--safe-right', '--safe-bottom', '--safe-left']) {
      // 安全提示栏已在外层避开状态栏，阅读页不重复占用同一块高度。
      const value = name === '--safe-top' && safeModeActive.value ? '0px' : style.getPropertyValue(name).trim() || '0px';
      if (page.style.getPropertyValue(name) !== value) page.style.setProperty(name, value);
    }
  };
  sync();
  const stop = watch(safeModeActive,sync);
  const observer = new MutationObserver(sync);
  observer.observe(host, { attributes: true, attributeFilter: ['style'] });
  window.addEventListener('resize', sync);
  return () => {
    stop();
    observer.disconnect();
    window.removeEventListener('resize', sync);
  };
}

// 高度由 fitDraft 写入。观察期间只收集宽度，下一帧再按最终布局重新测量。
export function observeDraftWidth(t: HTMLTextAreaElement, fit: () => void): () => void {
  let width: number | undefined;
  let pending: number | undefined;
  const observer = new ResizeObserver(([entry]) => {
    const next = entry.borderBoxSize?.[0]?.inlineSize ?? entry.contentRect.width;
    if (next === width) return;
    width = next;
    if (pending !== undefined) return;
    pending = requestAnimationFrame(() => {
      pending = undefined;
      if (t.isConnected) fit();
    });
  });
  observer.observe(t, { box: 'border-box' });
  return () => {
    observer.disconnect();
    if (pending !== undefined) cancelAnimationFrame(pending);
  };
}

export function fitDraft(t: HTMLTextAreaElement, skin: string): void {
  const art = t.nextElementSibling as HTMLElement;
  const measure = art.nextElementSibling as HTMLElement;
  const view = t.ownerDocument.defaultView!;
  for (const a of t.getAnimations()) if (a.id === 'shrinkDraft') a.cancel();
  // 临时改回单行实测时保持外框高度，避免消息区瞬间变高，
  // 浏览器因此提前限制 scrollTop，继续输入时末行会被遮住。
  const box = t.parentElement;
  const minimum = box?.style.minHeight ?? '';
  if (box) box.style.minHeight = box.offsetHeight + 'px';
  try {
    t.style.height = 'auto';
    measure.textContent = t.value.includes('\n') ? '' : t.value;
    const height = t.scrollHeight;
    let fit = 1;
    let retreat = false;
    if (t.value) {
      const font = view.getComputedStyle(t);
      const single = measure.textContent && measure.offsetWidth && height < 2 * parseFloat(font.lineHeight);
      const width = single ? parseFloat(view.getComputedStyle(art, skin === 'dusk' ? '::after' : '::before').width) : 0;
      const room = art.offsetLeft + art.offsetWidth - t.offsetLeft - measure.offsetWidth - 10;
      fit = width > 0 ? Math.max(0, Math.min(1, (room - parseFloat(font.fontSize)) / width)) : 0;
      retreat = !fit || parseFloat(view.getComputedStyle(art).scale) * width > room;
    }
    art.classList.toggle('retreat', retreat);
    art.style.setProperty('--fit', String(fit));
    t.style.height = Math.min(height + 2, 108) + 'px';
  } finally {
    if (box) box.style.minHeight = minimum;
  }
}
