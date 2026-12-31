import { shallowRef, watch, type Ref } from 'vue';

type Bounds = Record<'top' | 'left' | 'height' | 'width', string>;

// 页面内容在同源阅读框架，沙箱通过主文档接收消息。两者共用同一个相对定位容器，
// 因而阅读框架内的内容坐标就是外层画布的坐标，不需要按主窗口滚动或缩放二次换算。
export function useCanvasBounds(stream: Ref<HTMLElement | undefined>, enabled: Readonly<Ref<boolean>>) {
  const bounds = shallowRef<Bounds | null>(null);
  watch([stream, enabled], ([el, open], _, cleanup) => {
    bounds.value = null;
    if (!el || !open) return;
    const doc = el.ownerDocument;
    const view = doc.defaultView;
    let disposed = false;
    function measure() {
      if (disposed || !el) return;
      const { x, y, width, height } = el.getBoundingClientRect();
      bounds.value = width > 0 && height > 0
        ? { left: x + 'px', top: y + 'px', width: width + 'px', height: height + 'px' }
        : null;
    }
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    observer?.observe(el);
    if (el.parentElement) observer?.observe(el.parentElement);
    view?.addEventListener('resize', measure);
    view?.addEventListener('scroll', measure);
    doc.addEventListener('transitionend', measure);
    doc.addEventListener('animationend', measure);
    measure();
    cleanup(() => {
      disposed = true;
      observer?.disconnect();
      view?.removeEventListener('resize', measure);
      view?.removeEventListener('scroll', measure);
      doc.removeEventListener('transitionend', measure);
      doc.removeEventListener('animationend', measure);
    });
  }, { immediate: true, flush: 'post' });
  return bounds;
}
