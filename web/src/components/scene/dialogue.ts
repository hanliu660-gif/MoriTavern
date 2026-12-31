import type { Directive } from 'vue';

// 仅标记普通 Markdown 中独占一行的对白。保留行内引号、卡片 HTML 和原文复制结果。
function nextContent(node: Node, side: 'previousSibling' | 'nextSibling'): Node | null {
  let adjacent = node[side];
  while (adjacent?.nodeType === Node.TEXT_NODE && !adjacent.textContent?.trim()) adjacent = adjacent[side];
  return adjacent;
}

export const vDialogue: Directive<HTMLElement, boolean> = (el, { value, oldValue }) => {
  if (!value && !oldValue) return;
  for (const quote of el.querySelectorAll(':scope > p > q')) {
    const prev = nextContent(quote, 'previousSibling');
    const next = nextContent(quote, 'nextSibling');
    const alone = value && (!prev || prev.nodeName === 'BR') && (!next || next.nodeName === 'BR');
    quote.classList.toggle('sv-dialogue', alone);
    quote.classList.toggle('sv-dialogue-after', alone && !!prev);
  }
};
