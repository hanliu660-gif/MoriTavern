// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { askConfirm } from '../composables/useFeedback';
import { request } from '../api/client';
import ImportBundleModal from './ImportBundleModal.vue';
import { useAppStore } from '../store';

vi.mock('../api/client', async (original) => ({
  ...await original<typeof import('../api/client')>(), request: vi.fn(),
}));
vi.mock('../composables/useFeedback', async (original) => ({
  ...await original<typeof import('../composables/useFeedback')>(), askConfirm: vi.fn(),
}));

const bundle = { moritavern_rescue_bundle: 1, characters: [], sessions: [] };
const report = { characters: 2, sessions: 3, messages: 4, restored: false };

beforeEach(() => {
  setActivePinia(createPinia());
  vi.resetAllMocks();
});

async function open(payload = bundle, name = 'rescue.json') {
  const wrapper = mount(ImportBundleModal);
  const input = wrapper.get('input[type="file"]');
  const file = new File([JSON.stringify(payload)], name);
  Object.defineProperty(input.element, 'files', { value: [file] });
  await input.trigger('change');
  await flushPromises();
  // 小文件也要等到本地文件头检查和异步类型识别都结束，才可读取预览。
  await vi.waitFor(() => expect(wrapper.text()).not.toContain('正在识别…'));
  await flushPromises();
  return wrapper;
}

describe('旧版内容副本', () => {
  it('先只读预览，拒绝取消和生成中写入，成功后提示刷新并防止重复提交', async () => {
    const store = useAppStore();
    vi.mocked(request).mockResolvedValueOnce(report).mockResolvedValueOnce({ ...report, restored: true });
    const wrapper = await open();
    expect(request).toHaveBeenCalledWith('/import/rescue-bundle', {
      method: 'POST', body: JSON.stringify({ bundle, confirm: false }),
    });
    expect(wrapper.text()).toContain('2 个角色');
    expect(wrapper.text()).toContain('3 个会话');
    expect(wrapper.text()).toContain('4 条消息');
    expect(wrapper.text()).toContain('头像');
    const button = wrapper.get('.legacy-rescue button');
    vi.mocked(askConfirm).mockResolvedValueOnce(false);
    await button.trigger('click');
    await flushPromises();
    expect(request).toHaveBeenCalledTimes(1);
    store.generating = true;
    await flushPromises();
    expect(button.attributes('disabled')).toBeDefined();
    store.generating = false;
    await flushPromises();
    vi.mocked(askConfirm).mockResolvedValueOnce(true);
    await button.trigger('click');
    await flushPromises();
    expect(request).toHaveBeenLastCalledWith('/import/rescue-bundle', {
      method: 'POST', body: JSON.stringify({ bundle, confirm: true }),
    });
    expect(wrapper.text()).toContain('刷新');
    expect(wrapper.find('.legacy-rescue button').exists()).toBe(false);
    wrapper.unmount();
  });

  it('冲突时保留原库，不提供强行覆盖', async () => {
    vi.mocked(request).mockRejectedValue(new Error('角色编号冲突'));
    const wrapper = await open();
    expect(wrapper.text()).toContain('角色编号冲突');
    expect(wrapper.find('.legacy-rescue button').exists()).toBe(false);
    wrapper.unmount();
  });

  it('拦截未知版本并引导整库备份走本机数据', async () => {
    const unknown = await open({ moritavern_rescue_bundle: 2, characters: [], sessions: [] });
    expect(unknown.text()).toContain('副本版本');
    unknown.unmount();
    const backup = await open(bundle, 'library.mori');
    expect(backup.text()).toContain('从备份恢复');
    expect(request).not.toHaveBeenCalled();
    backup.unmount();
  });
});
