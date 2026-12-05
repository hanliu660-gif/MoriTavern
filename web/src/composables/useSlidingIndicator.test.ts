// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { defineComponent, nextTick, ref } from 'vue';
import { mount } from '@vue/test-utils';
import { useSlidingIndicator } from './useSlidingIndicator';

describe('useSlidingIndicator', () => {
  it('无布局宽度时优雅降级为 hasThumb=false，有布局时随激活项更新 translate3d', async () => {
    const active = ref('a');
    const Comp = defineComponent({
      setup() {
        const boxRef = ref<HTMLElement | null>(null);
        const { hasThumb, thumbStyle, measure } = useSlidingIndicator(boxRef, () => active.value);
        return { active, boxRef, hasThumb, thumbStyle, measure };
      },
      template: `
        <div ref="boxRef" :class="{ 'has-thumb': hasThumb }">
          <span class="sv-seg-thumb" :style="thumbStyle" />
          <button data-k="a" :class="{ active: active === 'a' }">A</button>
          <button data-k="b" :class="{ active: active === 'b' }">B</button>
        </div>
      `,
    });

    const wrapper = mount(Comp);
    await nextTick();
    // happy-dom 默认 offsetWidth=0，应回退不启用滑块
    expect(wrapper.vm.hasThumb).toBe(false);

    const btnA = wrapper.find('[data-k="a"]').element as HTMLElement;
    const btnB = wrapper.find('[data-k="b"]').element as HTMLElement;
    Object.defineProperty(btnA, 'offsetLeft', { value: 2, configurable: true });
    Object.defineProperty(btnA, 'offsetTop', { value: 2, configurable: true });
    Object.defineProperty(btnA, 'offsetWidth', { value: 60, configurable: true });
    Object.defineProperty(btnA, 'offsetHeight', { value: 30, configurable: true });
    Object.defineProperty(btnB, 'offsetLeft', { value: 64, configurable: true });
    Object.defineProperty(btnB, 'offsetTop', { value: 2, configurable: true });
    Object.defineProperty(btnB, 'offsetWidth', { value: 72, configurable: true });
    Object.defineProperty(btnB, 'offsetHeight', { value: 30, configurable: true });

    wrapper.vm.measure();
    await nextTick();
    expect(wrapper.vm.hasThumb).toBe(true);
    expect(wrapper.vm.thumbStyle.transform).toBe('translate3d(2px, 2px, 0)');
    expect(wrapper.vm.thumbStyle.width).toBe('60px');

    active.value = 'b';
    await nextTick();
    expect(wrapper.vm.thumbStyle.transform).toBe('translate3d(64px, 2px, 0)');
    expect(wrapper.vm.thumbStyle.width).toBe('72px');
  });
});
