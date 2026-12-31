// @vitest-environment happy-dom
import { describe, expect, it, vi, afterEach } from 'vitest';
import { mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import GlobalSelectEnhancer from './GlobalSelectEnhancer.vue';

function createHostSelect(html: string): HTMLDivElement {
  const host = document.createElement('div');
  host.innerHTML = html;
  document.body.appendChild(host);
  return host;
}

describe('GlobalSelectEnhancer', () => {
  const cleanups: Array<() => void> = [];

  afterEach(() => {
    while (cleanups.length) cleanups.pop()?.();
    document.body.innerHTML = '';
    vi.restoreAllMocks();
  });

  it('桌面端点击原生 <select> 时阻止默认并展示现代浮层，选中后同步值并派发 input/change', async () => {
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 800, configurable: true });

    const wrapper = mount(GlobalSelectEnhancer, { attachTo: document.body });
    cleanups.push(() => wrapper.unmount());

    const host = createHostSelect(`
      <div class="sv-inp-row">
        <label class="sv-inp-tag">默认连接</label>
        <select class="sv-select">
          <option value="a">默认连接</option>
          <option value="b">哈基米官方</option>
          <option value="c" disabled>已停用连接</option>
        </select>
      </div>
    `);
    cleanups.push(() => host.remove());

    const sel = host.querySelector('select') as HTMLSelectElement;
    const onChange = vi.fn();
    const onInput = vi.fn();
    sel.addEventListener('change', onChange);
    sel.addEventListener('input', onInput);

    const md = new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0 });
    sel.dispatchEvent(md);
    await nextTick();

    expect(md.defaultPrevented).toBe(true);
    expect(sel.getAttribute('data-sv-select-open')).toBe('true');

    const pop = document.body.querySelector('.sv-gs-popover');
    expect(pop).not.toBeNull();
    const items = Array.from(document.body.querySelectorAll<HTMLButtonElement>('.sv-gs-item'));
    expect(items.map((el) => el.textContent?.trim())).toEqual(['默认连接', '哈基米官方', '已停用连接']);
    expect(items[2].disabled).toBe(true);

    // 点击第二项
    items[1].click();
    await nextTick();

    expect(sel.value).toBe('b');
    expect(onInput).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(document.body.querySelector('.sv-gs-popover')).toBeNull();
    expect(sel.hasAttribute('data-sv-select-open')).toBe(false);
  });

  it('移动端窄屏展示底部 Sheet 并自动提取表单标签标题', async () => {
    Object.defineProperty(window, 'innerWidth', { value: 390, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 844, configurable: true });

    const wrapper = mount(GlobalSelectEnhancer, { attachTo: document.body });
    cleanups.push(() => wrapper.unmount());

    const host = createHostSelect(`
      <div class="sv-inp-row">
        <label class="sv-inp-tag">后台破限预设</label>
        <select class="sv-select">
          <option value="">跟随当前激活</option>
          <option value="__none__">关闭</option>
        </select>
      </div>
    `);
    cleanups.push(() => host.remove());

    const sel = host.querySelector('select') as HTMLSelectElement;
    sel.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0 }));
    await nextTick();

    const sheet = document.body.querySelector('.sv-gs-sheet');
    expect(sheet).not.toBeNull();
    expect(sheet?.querySelector('.sv-gs-sheet-title')?.textContent?.trim()).toBe('后台破限预设');
  });

  it('支持 optgroup 分组、>=10 项自动搜索过滤，以及 Escape 拦截防误关父弹窗', async () => {
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
    const wrapper = mount(GlobalSelectEnhancer, { attachTo: document.body });
    cleanups.push(() => wrapper.unmount());

    const opts = Array.from({ length: 12 }, (_, i) => `<option value="v${i}">预设选项 ${i + 1}</option>`).join('');
    const host = createHostSelect(`
      <select>
        <optgroup label="常用组">${opts}</optgroup>
      </select>
    `);
    cleanups.push(() => host.remove());

    const sel = host.querySelector('select') as HTMLSelectElement;
    sel.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0 }));
    await nextTick();

    expect(document.body.querySelector('.sv-gs-group')?.textContent?.trim()).toBe('常用组');
    const search = document.body.querySelector<HTMLInputElement>('.sv-gs-search');
    expect(search).not.toBeNull();
    if (!search) return;

    // 过滤到「预设选项 12」
    search.value = '12';
    search.dispatchEvent(new Event('input', { bubbles: true }));
    await nextTick();
    const visibleItems = document.body.querySelectorAll('.sv-gs-item');
    expect(visibleItems.length).toBe(1);
    expect(visibleItems[0].textContent?.trim()).toBe('预设选项 12');

    // Escape 关闭浮层且 stopPropagation
    const parentEsc = vi.fn();
    window.addEventListener('keydown', parentEsc);
    cleanups.push(() => window.removeEventListener('keydown', parentEsc));

    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    await nextTick();
    expect(document.body.querySelector('.sv-gs-popover')).toBeNull();
    expect(parentEsc).not.toHaveBeenCalled();
  });

  it('跳过 disabled、multiple 与标记 data-native-select 的下拉框', async () => {
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
    const wrapper = mount(GlobalSelectEnhancer, { attachTo: document.body });
    cleanups.push(() => wrapper.unmount());

    const host = createHostSelect(`
      <select id="s1" disabled><option value="1">A</option></select>
      <select id="s2" multiple><option value="1">A</option></select>
      <select id="s3" data-native-select><option value="1">A</option></select>
    `);
    cleanups.push(() => host.remove());

    for (const id of ['s1', 's2', 's3']) {
      const el = host.querySelector(`#${id}`) as HTMLSelectElement;
      const md = new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0 });
      el.dispatchEvent(md);
      await nextTick();
      expect(md.defaultPrevented).toBe(false);
      expect(document.body.querySelector('.sv-gs-popover')).toBeNull();
    }
  });

  it('正文滑动不监听移动事件，下拉框和关联标签都能区分滑动与首次轻触', async () => {
    const add = vi.spyOn(document, 'addEventListener');
    const remove = vi.spyOn(document, 'removeEventListener');
    const wrapper = mount(GlobalSelectEnhancer, { attachTo: document.body });
    cleanups.push(() => wrapper.unmount());
    const host = createHostSelect(
      '<p>正文</p><label for="item"><span>标签</span></label><select id="item"><option>A</option></select>',
    );
    const sel = host.querySelector('select')!;
    const label = host.querySelector('span')!;
    function touch(target: Element, type: string, x = 0): void {
      const event = new Event(type, { bubbles: true });
      Object.defineProperty(event, 'touches', {
        value: type === 'touchend' ? [] : [{ clientX: x, clientY: 10 }],
      });
      target.dispatchEvent(event);
    }
    const swipe = (target: Element) => {
      touch(target, 'touchstart');
      touch(target, 'touchmove', 20);
      touch(target, 'touchend');
    };
    swipe(host.querySelector('p')!);
    expect(add.mock.calls.filter(([name]) => name === 'touchmove')).toHaveLength(0);
    for (const target of [sel, label]) {
      swipe(target);
      sel.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
      expect(sel.hasAttribute('data-sv-select-open')).toBe(false);
    }
    expect(remove.mock.calls.filter(([name]) => name === 'touchmove')).toHaveLength(2);
    touch(label, 'touchstart');
    touch(label, 'touchend');
    sel.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    await nextTick();
    expect(sel.getAttribute('data-sv-select-open')).toBe('true');
    expect(remove.mock.calls.filter(([name]) => name === 'touchmove')).toHaveLength(3);
  });

  it('正式 Android 返回只关闭最上层下拉框，关闭和卸载后释放滚动与尺寸监听', async () => {
    const add = vi.spyOn(document, 'addEventListener');
    const remove = vi.spyOn(document, 'removeEventListener');
    const resize = vi.spyOn(window, 'removeEventListener');
    const wrapper = mount(GlobalSelectEnhancer, { attachTo: document.body });
    const host = createHostSelect('<select><option>A</option></select>');
    const sel = host.querySelector('select')!;
    const back = () => window.dispatchEvent(new CustomEvent('kedai:back', { cancelable: true }));
    const underneath = vi.fn();
    window.addEventListener('kedai:back', underneath);
    cleanups.push(() => window.removeEventListener('kedai:back', underneath));
    try {
      expect(add.mock.calls.filter(([name]) => name === 'scroll')).toHaveLength(0);
      sel.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
      expect(back()).toBe(false);
      await nextTick();
      expect(underneath).not.toHaveBeenCalled();
      expect(sel.hasAttribute('data-sv-select-open')).toBe(false);
      expect(remove.mock.calls.filter(([name]) => name === 'scroll')).toHaveLength(1);
      expect(resize.mock.calls.filter(([name]) => name === 'resize')).toHaveLength(1);
      expect(back()).toBe(true);
      expect(underneath).toHaveBeenCalledOnce();
      sel.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
      await nextTick();
      expect(sel.hasAttribute('data-sv-select-open')).toBe(true);
    } finally {
      wrapper.unmount();
    }
    expect(remove.mock.calls.filter(([name]) => name === 'scroll')).toHaveLength(2);
    expect(resize.mock.calls.filter(([name]) => name === 'resize')).toHaveLength(2);
    expect(back()).toBe(true);
  });
});
