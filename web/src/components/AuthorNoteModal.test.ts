// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';
import AuthorNoteModal from './AuthorNoteModal.vue';
import * as api from '../api';

describe('AuthorNoteModal', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('loads and saves session author note', async () => {
    vi.spyOn(api, 'getAuthorNote').mockResolvedValue({
      enabled: true,
      content: '初始作者注',
      depth: 3,
      role: 'system',
      interval: 1,
      position: 'in_chat',
    });
    const saveSpy = vi.spyOn(api, 'saveAuthorNote').mockImplementation(async (_sid, note) => note);

    const wrapper = mount(AuthorNoteModal, {
      props: { open: true, sessionId: 'sess-9' },
    });
    await flushPromises();

    const textarea = wrapper.find('textarea');
    expect((textarea.element as HTMLTextAreaElement).value).toBe('初始作者注');

    await textarea.setValue('更新后的作者注');
    const saveBtn = wrapper.findAll('button').find((b) => b.text().includes('保存作者注'));
    expect(saveBtn).toBeDefined();
    if (!saveBtn) return;
    await saveBtn.trigger('click');
    await flushPromises();

    expect(saveSpy).toHaveBeenCalledWith(
      'sess-9',
      expect.objectContaining({ content: '更新后的作者注', depth: 3 }),
    );
  });
});
