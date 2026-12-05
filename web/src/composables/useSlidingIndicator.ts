// 分段切换器的通用滑块指示器（iOS/macOS 质感：按当前激活按钮量取位置与宽高，
// 用纯合成层 transform + width 平滑滑移；首次挂载无跳动，容器尺寸变化自动跟随）。
// 在无真实布局的测试/SSR 环境（offsetWidth === 0）自动保持 hasThumb=false，
// 让组件回落到按钮自身 .active 背景，零破坏兼容。
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue';

export interface SlidingIndicatorOptions {
  /** 在容器内查找当前激活项的选择器，默认 'button.active' */
  selector?: string;
}

export function useSlidingIndicator(
  containerRef: Ref<HTMLElement | null>,
  activeKey: () => unknown,
  options: SlidingIndicatorOptions = {},
) {
  const selector = options.selector ?? 'button.active';
  const rect = ref({ x: 0, y: 0, w: 0, h: 0 });
  const hasThumb = ref(false);
  const animated = ref(false);
  let observer: ResizeObserver | null = null;
  let rafId: number | null = null;

  function measure(): void {
    const el = containerRef.value;
    if (!el) {
      hasThumb.value = false;
      return;
    }
    const active = el.querySelector<HTMLElement>(selector);
    if (!active || active.offsetWidth <= 0 || active.offsetHeight <= 0) {
      hasThumb.value = false;
      return;
    }
    rect.value = {
      x: active.offsetLeft,
      y: active.offsetTop,
      w: active.offsetWidth,
      h: active.offsetHeight,
    };
    if (!hasThumb.value) {
      hasThumb.value = true;
      // 首帧就位时不播位移过渡，从下一帧起开启平滑滑移
      if (typeof requestAnimationFrame === 'function') {
        if (rafId !== null) cancelAnimationFrame(rafId);
        rafId = requestAnimationFrame(() => {
          animated.value = true;
          rafId = null;
        });
      } else {
        animated.value = true;
      }
    }
  }

  function scheduleMeasure(): void {
    void nextTick(measure);
  }

  watch(activeKey, measure, { flush: 'post' });
  watch(containerRef, (el, prev) => {
    if (prev && observer) observer.unobserve(prev);
    if (el && observer) observer.observe(el);
    measure();
  }, { flush: 'post' });

  onMounted(() => {
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(() => measure());
      if (containerRef.value) observer.observe(containerRef.value);
    }
    scheduleMeasure();
  });

  onBeforeUnmount(() => {
    if (rafId !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    observer?.disconnect();
    observer = null;
  });

  const thumbStyle = computed<Record<string, string>>(() => {
    if (!hasThumb.value) return { opacity: '0' };
    return {
      width: `${rect.value.w}px`,
      height: `${rect.value.h}px`,
      transform: `translate3d(${rect.value.x}px, ${rect.value.y}px, 0)`,
      opacity: '1',
      ...(animated.value ? {} : { transition: 'none' }),
    };
  });

  return { hasThumb, thumbStyle, measure };
}
