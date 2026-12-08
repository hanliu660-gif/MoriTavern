// hostStyleBridge.ts — L1 宿主安全样式与 #chat data-* 属性桥接工具（复用 cssSanitize.ts）。
// 供 L2(useTavernRuntimeHub) 与 L3(sandbox/dom-rpc) 共用，确保三类 iframe（sandbox / resource-frame / render-frame）
// 写入宿主样式或主题属性时均经声明级 CSS 清洗与容器作用域隔离，切卡/卸载时彻底清理不残留。
import { applyKeyframeRename, sanitizeScopedCss, scopeCss } from '../cssSanitize';

const MAX_HOST_STYLE_LEN = 512_000;
const hostAttrTracker = new WeakMap<HTMLElement, Set<string>>();

function trackAttr(el: HTMLElement, name: string): void {
  let set = hostAttrTracker.get(el);
  if (!set) {
    set = new Set<string>();
    hostAttrTracker.set(el, set);
  }
  set.add(name);
}

function overlayOrContainer(container: HTMLElement): HTMLElement {
  if (typeof container.querySelector === 'function') {
    const root = container.querySelector<HTMLElement>('[data-kd-overlay-root]');
    if (root) return root;
  }
  return container;
}

/**
 * 清洗并按当前容器 data-kd-scope 作用域化注入/更新 <style data-kd-host-style-id="...">。
 * 空 CSS 表示移除对应样式标签。
 */
export function upsertHostScopedStyle(
  container: HTMLElement,
  rawId: string,
  rawCss: string,
): boolean {
  if (!container) return false;
  const safeId = String(rawId || '').replace(/[^A-Za-z0-9_-]/g, '').slice(0, 80) || 'kd-host-style';
  const cssText = typeof rawCss === 'string' ? rawCss : '';
  if (cssText.length > MAX_HOST_STYLE_LEN) return false;

  const root = overlayOrContainer(container);
  const doc = container.ownerDocument ?? (typeof document !== 'undefined' ? document : null);
  if (typeof root.querySelectorAll === 'function') {
    for (const old of Array.from(root.querySelectorAll<HTMLElement>('style[data-kd-host-style-id]'))) {
      if (old.getAttribute('data-kd-host-style-id') === safeId) old.remove();
    }
  }
  if (!cssText.trim() || !doc || typeof doc.createElement !== 'function') return true;

  const cleaned = sanitizeScopedCss(cssText);
  if (!cleaned.trim()) return true;
  const scopeId =
    typeof container.getAttribute === 'function' ? container.getAttribute('data-kd-scope') : null;
  let finalCss = cleaned;
  if (scopeId) {
    const scoped = scopeCss(cleaned, scopeId);
    finalCss = applyKeyframeRename(scoped.css, scoped.keyframes);
  }
  if (!finalCss.trim()) return true;

  const styleEl = doc.createElement('style');
  styleEl.setAttribute('data-kd-host-style-id', safeId);
  styleEl.setAttribute('data-kd-injected', '1');
  styleEl.textContent = finalCss;
  root.appendChild(styleEl);
  return true;
}

/**
 * 安全写入或删除宿主 #chat 元素上的非内部 data-* 属性（拒绝 data-kd-* / 事件属性）。
 */
export function applyHostChatDataAttr(
  container: HTMLElement,
  op: 'set' | 'remove',
  rawName: string,
  rawValue?: string,
): boolean {
  if (!container) return false;
  const name = String(rawName || '').trim();
  const lower = name.toLowerCase();
  if (!/^data-[a-z0-9_-]+$/.test(lower) || lower.startsWith('data-kd-')) return false;
  const chatEl =
    typeof container.querySelector === 'function'
      ? (container.querySelector<HTMLElement>('#chat') ?? container)
      : container;
  if (op === 'remove') {
    if (typeof chatEl.removeAttribute === 'function') chatEl.removeAttribute(name);
    hostAttrTracker.get(chatEl)?.delete(name);
    return true;
  }
  if (typeof chatEl.setAttribute === 'function') {
    chatEl.setAttribute(name, String(rawValue ?? '').slice(0, 4096));
    trackAttr(chatEl, name);
    return true;
  }
  return false;
}

/** 清理通过本桥写入容器/#chat 的所有宿主样式与 data-* 属性 */
export function cleanupHostStyleBridge(container: HTMLElement | null | undefined): void {
  if (!container) return;
  const root = overlayOrContainer(container);
  if (typeof root.querySelectorAll === 'function') {
    for (const st of Array.from(root.querySelectorAll<HTMLElement>('style[data-kd-host-style-id]'))) {
      try {
        st.remove();
      } catch {
        /* 忽略 */
      }
    }
  }
  const targets: HTMLElement[] = [container];
  if (typeof container.querySelector === 'function') {
    const chat = container.querySelector<HTMLElement>('#chat');
    if (chat) targets.push(chat);
  }
  for (const el of targets) {
    const attrs = hostAttrTracker.get(el);
    if (!attrs) continue;
    for (const name of attrs) {
      try {
        el.removeAttribute(name);
      } catch {
        /* 忽略 */
      }
    }
    attrs.clear();
  }
}
