// @vitest-environment happy-dom
import { mount, flushPromises } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import { reactive } from 'vue';
import DataLocationSection from './DataLocationSection.vue';
import LegacyLibraryImport from './LegacyLibraryImport.vue';

const { requestImport, choose, getDataLocation } = vi.hoisted(() => ({
  requestImport: vi.fn(), choose: vi.fn(), getDataLocation: vi.fn(),
}));
const state = reactive({ generating: false });
vi.mock('../../store', () => ({ useAppStore: () => state }));
vi.mock('../../platform', () => ({
  isAndroid: true,
  isAndroidTauri: true,
  requestLegacyLibraryImport: requestImport,
  restartApp: vi.fn(),
}));
vi.mock('../../api', () => ({
  getDataLocation,
  selectDataLocation: choose,
}));

describe('Android 资料导入', () => {
  it('仅在用户点击后向原生请求一次，不显示目录权限和盘符迁移', async () => {
    getDataLocation.mockResolvedValueOnce({
      platform: 'android', root: null, managed: true, pending: false, drives: [], data_dir: '/private',
      images_dir: '/private/images', imports_dir: '/private/imports',
    });
    requestImport.mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    const wrapper = mount(DataLocationSection);
    await flushPromises();
    expect(wrapper.text()).toContain('卸载');
    expect(wrapper.text()).toContain('不会合并');
    expect(wrapper.text()).toContain('下次启动时选择旧资料目录');
    expect(wrapper.text()).not.toMatch(/所有文件|更改位置|任务记录/);
    expect(requestImport).not.toHaveBeenCalled();
    const button = wrapper.get('button');
    state.generating = true;
    await flushPromises();
    expect(button.attributes('disabled')).toBeDefined();
    await button.trigger('click');
    expect(requestImport).not.toHaveBeenCalled();
    state.generating = false;
    await flushPromises();
    await button.trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('未能打开');
    await button.trigger('click');
    await flushPromises();
    expect(wrapper.text()).not.toContain('未能打开');
    expect(requestImport).toHaveBeenCalledTimes(2);
    expect(choose).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  it('外部库直接沿用实际目录，导入只作为可选的独立副本操作', async () => {
    const root = '/storage/emulated/0/Download/MoriTavern-Data';
    getDataLocation.mockResolvedValueOnce({
      platform: 'android', root, managed: false, pending: false, drives: [],
      data_dir: `${root}/data`, images_dir: `${root}/outputs/images`, imports_dir: `${root}/imports`,
    });
    requestImport.mockClear();
    const wrapper = mount(DataLocationSection);
    await flushPromises();
    expect(wrapper.text()).toContain(root);
    expect(wrapper.text()).toContain('沿用原目录');
    expect(wrapper.text()).toContain('可选操作');
    expect(wrapper.text()).toContain('复制到独立的应用内资料库');
    expect(wrapper.text()).toContain('不会合并');
    expect(wrapper.text()).not.toMatch(/卸载|启动器管理|更改位置/);
    expect(wrapper.get('button').text()).toBe('导入旧版酒馆资料库');
    expect(requestImport).not.toHaveBeenCalled();
    expect(choose).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  it('系统确认期间禁止重复打开，原生调用失败后可重试', async () => {
    let fail: () => void = () => { throw new Error('尚未请求系统确认'); };
    requestImport.mockReset().mockImplementationOnce(() => new Promise((_, reject) => {
      fail = () => reject(new Error('系统确认不可用'));
    })).mockResolvedValueOnce(true);
    const wrapper = mount(LegacyLibraryImport);
    const button = wrapper.get('button');
    await Promise.all([button.trigger('click'), button.trigger('click')]);
    expect(requestImport).toHaveBeenCalledTimes(1);
    expect(button.attributes('disabled')).toBeDefined();
    fail();
    await flushPromises();
    expect(wrapper.get('[role="alert"]').text()).toContain('请稍后重试');
    expect(button.attributes('disabled')).toBeUndefined();
    await button.trigger('click');
    await flushPromises();
    expect(requestImport).toHaveBeenCalledTimes(2);
    expect(wrapper.find('[role="alert"]').exists()).toBe(false);
    wrapper.unmount();
  });
});
