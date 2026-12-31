// 模态框的键盘边界：进入、循环、关闭、返回；只处理最上层弹窗。
import { nextTick, onBeforeUnmount, watch, type Ref } from 'vue';

const dialogSelector = '.sv-modal-mask, [data-dialog-sheet]';
const closeRequests = new WeakMap<Element, () => void>();

function topDialog() {
  // Vue 动画会短暂保留已关闭的遮罩。优先处理仍可操作的窗口。
  const dialogs = [...document.querySelectorAll(dialogSelector)];
  return dialogs.reverse().find((dialog) => !dialog.closest('[inert]')) ?? dialogs[0];
}

// 先让局部菜单消费系统返回。剩下的交给当前弹窗，与 Esc 共用保存中和草稿检查。
export function requestTopDialogClose(): boolean {
  const mask = topDialog();
  if (!mask) return false;
  if (mask.closest('[inert]')) return true;
  const close = closeRequests.get(mask);
  if (!close) return false;
  close();
  return true;
}

export function useDialogFocus(root: Ref<HTMLElement | null>, close: () => void): void {
  let previous: HTMLElement | null = null;
  let active: HTMLElement | null = null;
  let mask: Element | null = null;

  function isTopmost(): boolean {
    const dialog = root.value;
    if (!dialog || dialog.closest('[inert]')) return false;
    const top = topDialog();
    if (!dialog.isConnected) return active === dialog && !top;
    return !top || top.contains(dialog);
  }

  function focusables(): HTMLElement[] {
    const dialog = root.value;
    if (!dialog) return [];
    return [...dialog.querySelectorAll<HTMLElement>('button, a[href], input, select, textarea, [tabindex]')]
      .filter((element) => {
        if (element.tabIndex < 0 || element.matches(':disabled, input[type="hidden"]')) return false;
        for (let node: HTMLElement | null = element; node; node = node.parentElement) {
          const style = getComputedStyle(node);
          if (node.hidden || node.inert || style.display === 'none' || style.visibility === 'hidden') return false;
          if (node === dialog) break;
        }
        return true;
      });
  }

  function focusFirst(): void {
    const items = focusables();
    (items.find((item) => item.hasAttribute('data-dialog-initial')) ?? items[0] ?? root.value)?.focus();
  }

  function onFocus(event: FocusEvent): void {
    if (isTopmost() && event.target instanceof Node && !root.value?.contains(event.target)) focusFirst();
  }

  function onKeydown(event: KeyboardEvent): void {
    if (!isTopmost() || event.defaultPrevented || event.isComposing) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
      return;
    }
    if (event.key !== 'Tab') return;
    const list = focusables();
    const first = list[0];
    const last = list[list.length - 1];
    if (!first || !last) {
      event.preventDefault();
      root.value?.focus();
    } else if (!root.value?.contains(document.activeElement) || (event.shiftKey && document.activeElement === first)) {
      event.preventDefault();
      (event.shiftKey ? last : first).focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  function release(): void {
    if (!active) return;
    document.removeEventListener('keydown', onKeydown);
    document.removeEventListener('focusin', onFocus);
    // 离场动画中的抽屉仍在 DOM 内，不能挡住下一层的键盘操作。
    active.removeAttribute('data-dialog-sheet');
    const restore = active.contains(document.activeElement) || document.activeElement === document.body;
    if (mask && closeRequests.get(mask) === close) closeRequests.delete(mask);
    mask = null;
    active = null;
    if (restore && previous?.isConnected) previous.focus({ preventScroll: true });
    previous = null;
  }

  // 常驻组件的弹层由 v-if 控制，按实际节点的出现和消失管理每一轮焦点。
  watch(root, async (dialog) => {
    release();
    if (!dialog) return;
    active = dialog;
    mask = dialog.closest(dialogSelector);
    if (mask) closeRequests.set(mask, close);
    previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    document.addEventListener('keydown', onKeydown);
    document.addEventListener('focusin', onFocus);
    await nextTick();
    if (active === dialog && isTopmost() && !dialog.contains(document.activeElement)) focusFirst();
  }, { flush: 'sync', immediate: true });
  onBeforeUnmount(release);
}
