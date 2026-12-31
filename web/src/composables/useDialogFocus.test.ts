// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { defineComponent, ref } from 'vue';
import { requestTopDialogClose, useDialogFocus } from './useDialogFocus';

enableAutoUnmount(afterEach);
afterEach(() => { document.body.innerHTML = ''; });

function makeHost(template: string, close: () => void = () => {}) {
  return defineComponent({
    setup() { const root = ref<HTMLElement | null>(null); useDialogFocus(root, close); return { root }; },
    template,
  });
}

describe('弹窗焦点边界', () => {
  it('没有可聚焦控件时落在弹窗本身，隐藏控件不参与循环', async () => {
    const Host = makeHost('<div class="sv-modal-mask"><div ref="root" role="dialog" tabindex="-1"><button hidden>隐藏</button><button disabled>禁用</button><input type="hidden"></div></div>');
    const wrapper = mount(Host, { attachTo: document.body }); await flushPromises();
    const root = wrapper.get('[role="dialog"]').element;
    expect(document.activeElement).toBe(root);
    const tab = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
    document.dispatchEvent(tab);
    expect(tab.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(root);
  });

  it('更上层弹窗打开后，不抢焦点、不消费它的 Esc，卸载后移除监听', async () => {
    const close = vi.fn();
    const Host = makeHost('<div class="sv-modal-mask"><div ref="root" tabindex="-1"><button>设置</button></div></div>', close);
    const wrapper = mount(Host, { attachTo: document.body }); await flushPromises();
    const upper = document.createElement('div'); upper.className = 'sv-modal-mask';
    const button = document.createElement('button'); upper.append(button); document.body.append(upper); button.focus();
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    expect(document.activeElement).toBe(button);
    expect(close).not.toHaveBeenCalled();
    wrapper.unmount();
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    expect(close).not.toHaveBeenCalled();
  });

  it('系统返回只请求顶层弹窗自行关闭，允许拒绝，退场期间不穿透', async () => {
    const close = vi.fn();
    const cancel = vi.fn();
    const Host = makeHost('<div ref="root" class="sv-modal-mask"><button>编辑</button></div>', close);
    const base = mount(Host, { attachTo: document.body });
    const confirm = mount(makeHost('<div class="sv-modal-mask"><section ref="root"><button>取消</button></section></div>', cancel), { attachTo: document.body });
    await flushPromises();
    expect(requestTopDialogClose()).toBe(true);
    expect(cancel).toHaveBeenCalledOnce();
    expect(close).not.toHaveBeenCalled();
    confirm.unmount();
    expect(requestTopDialogClose()).toBe(true);
    expect(close).toHaveBeenCalledOnce();
    expect(base.find('button').exists()).toBe(true);
    base.element.setAttribute('inert', '');
    expect(requestTopDialogClose()).toBe(true);
    expect(close).toHaveBeenCalledOnce();
    base.unmount();
    expect(requestTopDialogClose()).toBe(false);
  });

  it('上层已退场但遮罩仍留在 DOM 时，活动窗口继续响应键盘和系统返回', async () => {
    const close = vi.fn();
    const dismiss = vi.fn();
    const base = mount(makeHost('<div class="sv-modal-mask"><section ref="root"><button>继续</button></section></div>', close), { attachTo: document.body });
    const old = mount(makeHost('<div class="sv-modal-mask"><section ref="root"><button>关闭</button></section></div>', dismiss), { attachTo: document.body });
    await flushPromises();
    old.element.setAttribute('inert', '');
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', cancelable: true }));
    expect(document.activeElement).toBe(base.get('button').element);
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    expect(close).toHaveBeenCalledOnce();
    expect(requestTopDialogClose()).toBe(true);
    expect(close).toHaveBeenCalledTimes(2);
    expect(dismiss).not.toHaveBeenCalled();
  });

  it('最后一层退场时停止处理按键，不重复提交关闭请求', async () => {
    const close = vi.fn();
    const old = mount(makeHost('<div class="sv-modal-mask"><section ref="root"><button>关闭</button></section></div>', close), { attachTo: document.body });
    await flushPromises();
    old.element.setAttribute('inert', '');
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    expect(requestTopDialogClose()).toBe(true);
    expect(close).not.toHaveBeenCalled();
  });
});
