// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import DataLocationChooser from './DataLocationChooser.vue';
import type { DataLocationStatus } from '../api';

const status: DataLocationStatus = {
  managed: true,
  pending: true,
  root: null,
  data_dir: 'C:\\old\\data',
  images_dir: 'C:\\old\\data\\images',
  imports_dir: 'C:\\old\\data\\imports',
  default_drive: 'D',
  drives: [{ letter: 'C' }, { letter: 'D' }],
  legacy_data: true,
  pointer: null,
  error: null,
};

describe('DataLocationChooser(盘符选择器)', () => {
  it('列出全部盘符,默认选中后端的 default_drive(D 优先)', () => {
    const wrapper = mount(DataLocationChooser, { props: { status } });
    expect(wrapper.text()).toContain('C:');
    expect(wrapper.text()).toContain('D:');
    expect(wrapper.text()).toContain('D:\\MoriTavern-Data');
    const active = wrapper.findAll('button').filter((b) => b.classes().includes('active'));
    expect(active).toHaveLength(1);
    expect(active[0].text()).toContain('D:');
  });

  it('选择其他盘符后点确认,emit 的是所选盘符', async () => {
    const wrapper = mount(DataLocationChooser, { props: { status } });
    const c = wrapper.findAll('button').find((b) => b.text().includes('C:'));
    expect(c).toBeTruthy();
    await c?.trigger('click');
    const apply = wrapper.findAll('button').find((b) => b.text().includes('使用该位置'));
    expect(apply).toBeTruthy();
    await apply?.trigger('click');
    expect(wrapper.emitted('choose')).toEqual([['C']]);
  });

  it('无盘符时给出明确错误且确认按钮禁用', () => {
    const wrapper = mount(DataLocationChooser, {
      props: { status: { ...status, drives: [], default_drive: null } },
    });
    expect(wrapper.text()).toContain('未检测到可用盘符');
    const apply = wrapper.findAll('button').find((b) => b.text().includes('使用该位置'));
    expect(apply?.attributes('disabled')).toBeDefined();
  });

  it('Android 使用应用内库时提示卸载前备份', () => {
    const wrapper = mount(DataLocationChooser, {
      props: { status: { ...status, platform: 'android', drives: [], default_drive: null } },
    });
    expect(wrapper.text()).toContain('应用内');
    expect(wrapper.text()).toContain('卸载');
    expect(wrapper.find('input').exists()).toBe(false);
    expect(wrapper.find('button').exists()).toBe(false);
    expect(wrapper.emitted('choose')).toBeUndefined();
  });

  it('Android 沿用外部目录时只显示当前状态，无需另行导入', () => {
    const wrapper = mount(DataLocationChooser, {
      props: { status: { ...status, platform: 'android', root: '/storage/emulated/0/Download/MoriTavern-Data', pending: false, managed: false } },
    });
    expect(wrapper.text()).toContain('沿用原目录');
    expect(wrapper.text()).not.toMatch(/应用内|卸载/);
    expect(wrapper.find('button').exists()).toBe(false);
    expect(wrapper.emitted('choose')).toBeUndefined();
  });
});
