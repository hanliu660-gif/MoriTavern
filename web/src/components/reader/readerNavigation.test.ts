// @vitest-environment happy-dom
import { mount } from '@vue/test-utils';
import { effectScope, h, nextTick, ref } from 'vue';
import { expect, it, vi } from 'vitest';
import { useTabDirection } from '../../composables/useTabDirection';
import ReaderTabs from './ReaderTabs.vue';
import ToolWindowHead from './ToolWindowHead.vue';
import { useReaderMode } from './readerMode';

it('阅读标签按激活按钮的实际宽度定位，隐藏或不可测时退回按钮样式', async () => {
  const current = ref('浅色');
  const view = mount({
    setup: () => () => h(ReaderTabs, { active: current.value }, {
      default: () => ['浅色', '跟随系统'].map(label => h('button', {
        class: { on: label === current.value }, onClick: () => { current.value = label; },
      }, label)),
    }),
  });
  const wide = view.get('button:last-child');
  Object.defineProperties(wide.element, {
    offsetLeft: { value: 68 }, offsetWidth: { value: 106 }, offsetHeight: { value: 34 },
  });
  await wide.trigger('click');
  const thumb = view.get<HTMLElement>('.reader-thumb');
  expect(view.get('.tabs').classes()).toContain('sliding');
  expect(thumb.element.style.width).toBe('106px');
  expect(thumb.element.style.transform).toContain('68px');
  await view.get('button:first-of-type').trigger('click');
  expect(thumb.element.style.opacity).toBe('0');
  expect(view.get('.tabs').classes()).not.toContain('sliding');
  view.unmount();
});

it('前后方向跟随标签顺序，隐藏期间切页和恢复可见都不重播动画', async () => {
  const scope = effectScope();
  const tab = ref('a'), shown = ref(true);
  const direction = scope.run(() => useTabDirection(() => tab.value, ['a', 'b', 'c'], () => shown.value));
  expect(direction?.value).toBe('');
  tab.value = 'c';
  await nextTick();
  expect(direction?.value).toBe('sv-turn-next');
  tab.value = 'b';
  await nextTick();
  expect(direction?.value).toBe('sv-turn-prev');
  shown.value = false;
  await nextTick();
  expect(direction?.value).toBe('');
  tab.value = 'a';
  await nextTick();
  shown.value = true;
  await nextTick();
  expect(direction?.value).toBe('');
  scope.stop();
});

it('工具标题随注入的阅读模式切换，返回优先回上一级，关闭独立触发', async () => {
  const reading = ref(false);
  const back = vi.fn(), close = vi.fn();
  const view = mount({
    setup() {
      const mode = useReaderMode();
      return () => h(ToolWindowHead, {
        title: '设置', readerTitle: '工具', icon: 'menu', closeLabel: '退出设置', back, onClose: close,
      }, { detail: () => mode?.value ? ' · 阅读' : '' });
    },
  }, { global: { provide: { readerMode: reading } } });
  expect(view.get('h2').text()).toBe('设置');
  expect(view.get('button').attributes('aria-label')).toBe('退出设置');
  expect(view.find('[aria-label="上一级"]').exists()).toBe(false);
  reading.value = true;
  await nextTick();
  expect(view.get('h2').text()).toMatch(/工具\s*·\s*阅读/);
  await view.get('[aria-label="上一级"]').trigger('click');
  expect(back).toHaveBeenCalledOnce();
  expect(close).not.toHaveBeenCalled();
  await view.get('[aria-label="关闭"]').trigger('click');
  expect(close).toHaveBeenCalledOnce();
  view.unmount();
});

it('独立挂载保留关闭按钮，阅读模式无上级时返回即关闭，禁用时不响应', async () => {
  const props = { title: '工具', icon: 'menu' };
  const single = mount(ToolWindowHead, { props });
  expect(single.findAll('button')).toHaveLength(1);
  expect(single.find('.reader-window-head').exists()).toBe(false);
  single.unmount();
  const view = mount(ToolWindowHead, { props, global: { provide: { readerMode: ref(true) } } });
  await view.get('[aria-label="上一级"]').trigger('click');
  await view.setProps({ disabled: true });
  for (const button of view.findAll('button')) await button.trigger('click');
  expect(view.emitted('close')).toHaveLength(1);
  view.unmount();
});
