// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import StorageUsage from './StorageUsage.vue';
import { request } from '../../api/client';

vi.mock('../../api/client', () => ({ request: vi.fn() }));
const mock = vi.mocked(request);
const sample = {
  characters: 2, sessions: 4, images: 6, character_bytes: 4096, session_bytes: 8192,
  image_bytes: 1024, backup_bytes: 512, other_bytes: 128, cache_bytes: 384,
  candidates: { count: 2, bytes: 256, preview: 'example' }, partial: false,
};

beforeEach(() => { mock.mockReset(); });

describe('本机数据 · 存储占用', () => {
  it('按需读取统计，分项与总计一致，用户可取消清理', async () => {
    mock.mockResolvedValue(sample);
    const w = mount(StorageUsage, { props: { show: false } });
    expect(mock).not.toHaveBeenCalled();
    await w.setProps({ show: true });
    await flushPromises();
    expect(mock).toHaveBeenCalledWith('/storage/usage');
    for (const text of ['2 个角色', '4 个会话', '6 张图片', '14 KiB', '8 KiB', '256 B']) {
      expect(w.text()).toContain(text);
    }
    await w.get('.cache-clean').trigger('click');
    expect(w.text()).toContain('可能消耗额度');
    await w.get('.cache-cancel').trigger('click');
    expect(mock).toHaveBeenCalledTimes(1);
    expect(w.text()).not.toContain('确认清理');
  });

  it('仅确认后提交，成功后重新统计且无过期缓存时禁止操作', async () => {
    mock.mockResolvedValueOnce(sample).mockResolvedValueOnce({ removed: 2, bytes: 256 })
      .mockResolvedValueOnce({ ...sample, candidates: { count: 0, bytes: 0, preview: '' } });
    const w = mount(StorageUsage);
    await flushPromises();
    await w.get('.cache-clean').trigger('click');
    await w.get('.cache-confirm').trigger('click');
    await flushPromises();
    expect(mock).toHaveBeenNthCalledWith(2, '/storage/cleanup', expect.objectContaining({
      method: 'POST', body: JSON.stringify({ preview: 'example', confirm: true }),
    }));
    expect(mock).toHaveBeenCalledTimes(3);
    expect(w.text()).toContain('已清理 2 个');
    expect(w.get('.cache-clean').attributes('disabled')).toBeDefined();
  });

  it('统计失败可重试，缓存变化后取消旧预览，不自动重试删除', async () => {
    mock.mockRejectedValueOnce(new Error('private')).mockResolvedValueOnce(sample)
      .mockRejectedValueOnce(new Error('private')).mockResolvedValueOnce({ ...sample, partial: true });
    const w = mount(StorageUsage);
    await flushPromises();
    expect(w.text()).not.toContain('private');
    expect(w.text()).toContain('统计失败');
    await w.get('.storage-refresh').trigger('click');
    await flushPromises();
    await w.get('.cache-clean').trigger('click');
    await w.get('.cache-confirm').trigger('click');
    await flushPromises();
    expect(mock).toHaveBeenCalledTimes(4);
    expect(w.text()).toContain('重新确认');
    expect(w.text()).toContain('未计入');
    expect(w.text()).not.toContain('private');
    expect(w.text()).not.toContain('确认清理');
  });
});
