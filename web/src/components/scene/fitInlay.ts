import type { Directive } from 'vue';

// 在输入区内实测单行的排版宽度。换行、粘贴长文或输入法合成时让出整行。
const cleanup = new WeakMap<HTMLElement, () => void>();
function measure(art: HTMLElement): void {
  const input = art.previousElementSibling;
  if (!(input instanceof HTMLTextAreaElement)) return;
  const text = input.value;
  let ratio = 1;
  if (text) {
    ratio = 0;
    const style = getComputedStyle(input);
    if (!text.includes('\n') && input.clientHeight < parseFloat(style.lineHeight) * 2) {
      const meter = document.createElement('span');
      meter.style.cssText = 'position:absolute;visibility:hidden;white-space:pre;pointer-events:none';
      meter.style.font = style.font;
      meter.style.letterSpacing = style.letterSpacing;
      meter.textContent = text;
      input.parentElement?.append(meter);
      const room = art.offsetLeft + art.offsetWidth - input.offsetLeft - meter.offsetWidth - 32;
      meter.remove();
      const motif = document.documentElement.dataset.palette === 'dusk' ? '::after' : '::before';
      const width = parseFloat(getComputedStyle(art, motif).width);
      if (width > 0) ratio = Math.max(0, Math.min(1, room / width));
    }
  }
  art.style.visibility = ratio < .15 ? 'hidden' : '';
  art.style.scale = String(ratio);
}

export const vFitInlay: Directive<HTMLElement, [string, string]> = {
  mounted(art) {
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => measure(art));
    observer.observe(art);
    if (art.previousElementSibling) observer.observe(art.previousElementSibling);
    cleanup.set(art, () => observer.disconnect());
  },
  updated(art, { value, oldValue }) {
    if (!oldValue || value[0] !== oldValue[0] || value[1] !== oldValue[1]) measure(art);
  },
  unmounted(art) {
    cleanup.get(art)?.();
    cleanup.delete(art);
  },
};
