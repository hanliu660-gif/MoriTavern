// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import ModelPicker from './ModelPicker.vue';

describe('ModelPicker', () => {
  const models = [
    'gpt-4o',
    'claude-3-7-sonnet',
    'gemini-2.5-pro',
    'deepseek-r1',
    'qwen-max',
    'llama-3.3-70b',
    'grok-3',
  ];

  it('桌面端点击展开向上弹层，支持关键词搜索过滤与选择模型', async () => {
    const wrapper = mount(ModelPicker, {
      props: { modelValue: 'gpt-4o', models, narrow: false },
    });

    expect(wrapper.find('.sv-mp-popover').exists()).toBe(false);
    await wrapper.find('.sv-mp-trigger').trigger('click');
    expect(wrapper.find('.sv-mp-popover').exists()).toBe(true);
    expect(wrapper.findAll('.sv-mp-item')).toHaveLength(7);

    // 搜索过滤
    await wrapper.find('.sv-mp-search').setValue('gemini');
    const items = wrapper.findAll('.sv-mp-item');
    expect(items).toHaveLength(1);
    expect(items[0].text()).toContain('gemini-2.5-pro');

    // 点击选中并关闭
    await items[0].trigger('click');
    expect(wrapper.emitted('select')).toEqual([['gemini-2.5-pro']]);
    expect(wrapper.find('.sv-mp-popover').exists()).toBe(false);
  });

  it('移动端展开现代底部抽屉 Sheet（不再触发原生 Android select 对话框）', async () => {
    const wrapper = mount(ModelPicker, {
      props: { modelValue: 'gpt-4o', models, narrow: true },
      attachTo: document.body,
    });

    await wrapper.find('.sv-mp-trigger').trigger('click');
    const sheet = document.body.querySelector('.sv-mp-sheet');
    expect(sheet).not.toBeNull();
    expect(sheet?.textContent).toContain('选择模型');
    expect(sheet?.querySelectorAll('.sv-mp-item').length).toBe(7);

    const target = Array.from(sheet?.querySelectorAll('.sv-mp-item') ?? []).find((el) =>
      el.textContent?.includes('claude-3-7-sonnet'),
    ) as HTMLButtonElement | undefined;
    target?.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted('select')).toEqual([['claude-3-7-sonnet']]);

    wrapper.unmount();
  });
});
