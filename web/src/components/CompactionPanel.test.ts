// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import CompactionPanel from './CompactionPanel.vue';

const mockUpdateSummary = vi.fn().mockResolvedValue({
  ok: true,
  latest: { upto_message_id: 12, summary: '修订后的摘要', model: 'flash (已编辑)', created_at: '2026-12-05T12:00:00Z' },
});
const mockConsolidate = vi.fn().mockResolvedValue({
  ok: true,
  latest: { upto_message_id: 12, summary: '章节大总结', model: 'flash (归档)', created_at: '2026-12-05T12:01:00Z' },
});

vi.mock('../api/settings', () => ({
  getSettings: vi.fn().mockResolvedValue({
    connections: [{ id: 'c1', name: '副API-Flash', model: 'gemini-2.5-flash' }],
  }),
}));

vi.mock('../api/compaction', () => ({
  getCompactionStatus: vi.fn().mockResolvedValue({
    mode: 'off',
    threshold: 0.8,
    keep_recent: 12,
    snip_bytes: 8192,
    prefs: {
      connection_id: '',
      model_override: 'gemini-2.5-flash',
      custom_prompt: '',
      consolidate_prompt: '',
      disable_rp_snip: true,
      strip_tags: true,
      auto_consolidate_segments: 6,
    },
    total_messages: 30,
    compacted_messages: 18,
    kept_messages: 12,
    pending_compactable: 0,
    latest: {
      upto_message_id: 12,
      summary: '第一段剧情摘要\n\n第二段剧情摘要',
      model: 'gemini-2.5-flash',
      created_at: '2026-12-05T12:00:00Z',
      segment_count: 2,
      char_count: 16,
    },
    history: [
      { upto_message_id: 12, model: 'gemini-2.5-flash', created_at: '2026-12-05T12:00:00Z', segment_count: 2, char_count: 16 },
    ],
  }),
  runCompactionNow: vi.fn().mockResolvedValue({ ok: true, compacted: true }),
  updateCompactionSummary: (...args: unknown[]) => mockUpdateSummary(...args),
  consolidateCompaction: (...args: unknown[]) => mockConsolidate(...args),
  rollbackCompaction: vi.fn().mockResolvedValue({ ok: true, rolled_back: true }),
  clearCompaction: vi.fn().mockResolvedValue({ ok: true, cleared: true }),
  saveCompactionPrefs: vi.fn().mockResolvedValue({
    connection_id: '',
    model_override: 'gemini-2.5-flash',
    custom_prompt: '',
    consolidate_prompt: '',
    disable_rp_snip: true,
    strip_tags: true,
    auto_consolidate_segments: 6,
  }),
}));

describe('CompactionPanel', () => {
  it('可视展示并支持手动修订摘要、大总结归档及展开副 API 策略抽屉', async () => {
    setActivePinia(createPinia());
    const wrapper = mount(CompactionPanel, { props: { sessionId: 'sess-1' } });
    await vi.waitFor(() => expect(wrapper.text()).toContain('30'));
    expect(wrapper.text()).toContain('gemini-2.5-flash');

    const editor = wrapper.find('.kd-cmp-editor');
    expect((editor.element as HTMLTextAreaElement).value).toContain('第一段剧情摘要');

    await editor.setValue('修订后的摘要');
    const saveBtn = wrapper.findAll('button').find((b) => b.text().includes('保存修订'));
    if (!saveBtn) throw new Error('missing save button');
    await saveBtn.trigger('click');
    await vi.waitFor(() => expect(mockUpdateSummary).toHaveBeenCalledWith('sess-1', '修订后的摘要'));

    const consBtn = wrapper.findAll('button').find((b) => b.text().includes('大总结归档'));
    if (!consBtn) throw new Error('missing consolidate button');
    await vi.waitFor(() => expect(consBtn.attributes('disabled')).toBeUndefined());
    await consBtn.trigger('click');
    await vi.waitFor(() => expect(mockConsolidate).toHaveBeenCalledWith('sess-1'));

    const advBtn = wrapper.find('.kd-cmp-cfg-toggle');
    await advBtn.trigger('click');
    expect(wrapper.text()).toContain('副 API 连接');
    expect(wrapper.text()).toContain('保护角色扮演长文');
  });
});
