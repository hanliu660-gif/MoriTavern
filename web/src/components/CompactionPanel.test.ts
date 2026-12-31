// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { clearCompaction, getCompactionProgress, getCompactionStatus, rollbackCompaction, runCompactionNow } from '../api/compaction';
import * as feedback from '../composables/useFeedback';
import { createPinia, setActivePinia } from 'pinia';
import { saveCompactionPrefs } from '../api/compaction';
import { getAuxApiConfig, saveAuxApiConfig } from '../api/auxApi';
import { useAppStore } from '../store';
import type { RuntimeSettings } from '../api';
import CompactionPanel from './CompactionPanel.vue';

const mockUpdateSummary = vi.fn().mockResolvedValue({
  ok: true,
  latest: { upto_message_id: 12, summary: '修订后的摘要', model: 'flash (已编辑)', created_at: '2026-12-05T12:00:00Z' },
});
const mockConsolidate = vi.fn().mockResolvedValue({
  ok: true,
  latest: { upto_message_id: 12, summary: '章节大总结', model: 'flash (归档)', created_at: '2026-12-05T12:01:00Z' },
});

vi.mock('../api/auxApi', () => ({
  getAuxApiConfig: vi.fn().mockResolvedValue({
    connection_id: '', model_override: '', apply_preset_framing: true, preset_id: '',
  }),
  saveAuxApiConfig: vi.fn(),
}));
vi.mock('../api/presets', () => ({ listPresets: vi.fn().mockResolvedValue({ presets: [] }) }));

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
  getCompactionProgress: vi.fn().mockResolvedValue({ phase: 'idle', done: 0, total: 0 }),
  runCompactionNow: vi.fn().mockResolvedValue({ ok: true, compacted: true, indexed_segments: 2 }),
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
    await vi.waitFor(() => expect(mockUpdateSummary).toHaveBeenCalledWith('sess-1', '修订后的摘要', expect.objectContaining({ upto_message_id: 12 })));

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

it('无效的压缩连接不显示为第一项，失效校订只能核对', async () => {
  setActivePinia(createPinia());
  const { getCompactionStatus } = await import('../api/compaction');
  const existing = await getCompactionStatus('sess-2');
  vi.mocked(getCompactionStatus).mockResolvedValueOnce({
    ...existing,
    prefs: { ...existing.prefs, connection_id: 'deleted' },
    latest: null,
    history: [],
    edit_backups: [{ upto_message_id: 7, model: 'm (已编辑)', summary: '原校订副本', created_at: '' }],
  });
  const wrapper = mount(CompactionPanel, { props: { sessionId: 'sess-2' } });
  await vi.waitFor(() => expect(wrapper.text()).toContain('30'));
  expect(wrapper.find('.kd-cmp-route-bar').text()).toContain('连接不可用');
  expect(wrapper.find('.kd-cmp-route-bar').text()).not.toContain('副API-Flash');
  expect((wrapper.get('details textarea').element as HTMLTextAreaElement).value).toBe('原校订副本');
  expect(wrapper.find('textarea:not([readonly])').exists()).toBe(false);
});

it('清除前说明撤销记录和校订副本都会丢失，取消时不写入', async () => {
  const { default: source } = await import('./CompactionPanel.vue?raw');
  const clear = source.slice(source.indexOf('async function onClearAll'), source.indexOf('const res = await clearCompaction'));
  expect(clear).toMatch(/await askConfirm[\s\S]*撤销记录[\s\S]*校订副本[\s\S]*return/);
});

describe('一键压缩', () => {
  async function openPanel(sessionId: string) {
    setActivePinia(createPinia());
    const panel = mount(CompactionPanel, { props: { sessionId } });
    await flushPromises();
    const button = panel.get('.kd-cmp-actions .primary');
    return { panel, button };
  }

  function holdCompaction() {
    let finish!: (value: Awaited<ReturnType<typeof runCompactionNow>>) => void;
    vi.mocked(runCompactionNow).mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    return finish;
  }

  it('沿用手动入口，进度只取自本次任务，禁止连点并在成功后停止查询', async () => {
    const { panel, button } = await openPanel('progress');
    expect(button.text()).toBe('一键压缩');
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    try {
      const finish = holdCompaction();
      vi.mocked(runCompactionNow).mockClear();
      const query = vi.mocked(getCompactionProgress).mockClear();
      query.mockResolvedValueOnce({ phase: 'indexing', done: 2, total: 5 })
        .mockRejectedValueOnce(new Error('进度暂不可用'))
        .mockResolvedValueOnce({ phase: 'summarizing', done: 0, total: 0 })
        .mockResolvedValueOnce({ phase: 'checking', done: 4, total: 5 });
      await Promise.all([button.trigger('click'), button.trigger('click')]);
      await vi.advanceTimersByTimeAsync(0);
      expect(runCompactionNow).toHaveBeenCalledTimes(1);
      expect(runCompactionNow).toHaveBeenCalledWith('progress', 12);
      expect(button.attributes('disabled')).toBeDefined();
      expect(panel.text()).toContain('建立原文索引（2/5 段）');
      await vi.advanceTimersByTimeAsync(2000);
      expect(panel.text()).toContain('正在生成摘要');
      await vi.advanceTimersByTimeAsync(1000);
      expect(panel.text()).toContain('核对出处（4/5 段）');
      finish({ ok: true, compacted: true, indexed_segments: 5 });
      await vi.advanceTimersByTimeAsync(5000);
      expect(panel.text()).toContain('已更新摘要');
      expect(panel.text()).toContain('5 段原文');
      expect(query).toHaveBeenCalledTimes(4);
      expect(button.attributes('disabled')).toBeUndefined();
    } finally {
      panel.unmount();
      vi.useRealTimers();
    }
  });

  it('切换会话或卸载时停止查询，切回原会话可继续跟踪同一任务', async () => {
    const { panel, button } = await openPanel('first');
    const finish = holdCompaction();
    const query = vi.mocked(getCompactionProgress).mockClear();
    await button.trigger('click');
    await flushPromises();
    const signal = query.mock.calls[0][1];
    await panel.setProps({ sessionId: 'second' });
    await flushPromises();
    expect(signal.aborted).toBe(true);
    expect(button.attributes('disabled')).toBeUndefined();
    await panel.setProps({ sessionId: 'first' });
    await flushPromises();
    expect(button.attributes('disabled')).toBeDefined();
    expect(query).toHaveBeenCalledTimes(2);
    panel.unmount();
    expect(query.mock.calls[1][1].aborted).toBe(true);
    const reopened = await openPanel('first');
    expect(reopened.button.attributes('disabled')).toBeDefined();
    await reopened.panel.setProps({ sessionId: 'second' });
    finish({ ok: true, compacted: true, indexed_segments: 42 });
    await flushPromises();
    expect(reopened.panel.text()).not.toContain('42 段原文');
    reopened.panel.unmount();
  });

  it('先保存手动修订，避免压缩后的刷新覆盖草稿', async () => {
    const { panel, button } = await openPanel('draft');
    await panel.get('.kd-cmp-editor').setValue('草稿');
    expect(button.attributes('disabled')).toBeDefined();
    expect(panel.text()).toContain('请先保存修订');
    panel.unmount();
  });

  it('草稿未保存时禁止归档、回退和清除，保存期间锁定编辑器', async () => {
    const { panel } = await openPanel('protect');
    const editor = panel.get('.kd-cmp-editor');
    const action = (label: string) => panel.findAll('button').find(b => b.text().includes(label))!;
    await editor.setValue('修改中');
    for (const label of ['大总结归档', '回退上一版', '清除摘要及校订副本']) {
      expect(action(label).attributes('disabled')).toBeDefined();
    }
    let finish!: () => void;
    mockUpdateSummary.mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve; }));
    await action('保存修订').trigger('click');
    expect(editor.attributes('readonly')).toBeDefined();
    finish();
    await flushPromises();
    expect(editor.attributes('readonly')).toBeUndefined();
    panel.unmount();
  });

  it('外部切会话时保留摘要草稿，只能写回原会话，成功后展示最新会话', async () => {
    const { panel } = await openPanel('old');
    await panel.get('.kd-cmp-editor').setValue('原会话草稿');
    await panel.setProps({ sessionId: 'new' });
    await flushPromises();
    expect((panel.get('.kd-cmp-editor').element as HTMLTextAreaElement).value).toBe('原会话草稿');
    expect(panel.text()).toContain('会话已切换');
    expect(vi.mocked(getCompactionStatus)).toHaveBeenLastCalledWith('old');
    mockUpdateSummary.mockClear().mockRejectedValueOnce(new Error('写入冲突'));
    await panel.get('.kd-cmp-editor-foot .primary').trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('写入冲突');
    expect((panel.vm as unknown as { dirty: boolean }).dirty).toBe(true);
    expect((panel.get('.kd-cmp-editor').element as HTMLTextAreaElement).value).toBe('原会话草稿');
    await panel.get('.kd-cmp-editor-foot .primary').trigger('click');
    await flushPromises();
    expect(mockUpdateSummary.mock.calls.map(([id]) => id)).toEqual(['old', 'old']);
    expect(vi.mocked(getCompactionStatus)).toHaveBeenLastCalledWith('new');
    expect(panel.text()).not.toContain('会话已切换');
    panel.unmount();
  });

  it('等待清除确认时切换会话再切回，旧确认失效', async () => {
    const { panel } = await openPanel('delete-old');
    let resolve!: (yes: boolean) => void;
    const ask = vi.spyOn(feedback, 'askConfirm').mockReturnValueOnce(new Promise(done => { resolve = done; }));
    vi.mocked(clearCompaction).mockClear();
    try {
      await panel.findAll('button').find(b => b.text().includes('清除摘要及校订副本'))!.trigger('click');
      expect(ask).toHaveBeenCalledOnce();
      await panel.setProps({ sessionId: 'other' });
      await panel.setProps({ sessionId: 'delete-old' });
      await flushPromises();
      resolve(true);
      await flushPromises();
      expect(clearCompaction).not.toHaveBeenCalled();
    } finally {
      ask.mockRestore();
      panel.unmount();
    }
  });

  it('明确放弃后才还原未保存的摘要，不写入已有资料', async () => {
    const { panel } = await openPanel('restore');
    const editor = panel.get('.kd-cmp-editor');
    const original = (editor.element as HTMLTextAreaElement).value;
    mockUpdateSummary.mockClear();
    const ask = vi.spyOn(feedback, 'askConfirm').mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    try {
      await editor.setValue('改写');
      const restore = panel.findAll('button').find(b => b.text() === '还原草稿')!;
      await restore.trigger('click');
      await flushPromises();
      expect((editor.element as HTMLTextAreaElement).value).toBe('改写');
      await restore.trigger('click');
      await flushPromises();
      expect((editor.element as HTMLTextAreaElement).value).toBe(original);
      expect((panel.vm as unknown as { dirty: boolean }).dirty).toBe(false);
      expect(mockUpdateSummary).not.toHaveBeenCalled();
    } finally {
      ask.mockRestore();
      panel.unmount();
    }
  });

  it('保存确认后刷新失败，保留正文并只重试读取，避免重复写入', async () => {
    const { panel } = await openPanel('refresh');
    mockUpdateSummary.mockClear();
    await panel.get('.kd-cmp-editor').setValue('修订后的摘要');
    vi.mocked(getCompactionStatus).mockRejectedValueOnce(new Error('离线'));
    await panel.get('.kd-cmp-editor-foot .primary').trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('已保存');
    expect(panel.text()).toContain('离线');
    expect((panel.get('.kd-cmp-editor').element as HTMLTextAreaElement).value).toBe('修订后的摘要');
    expect(panel.get('.kd-cmp-editor-foot .primary').attributes('disabled')).toBeDefined();
    expect(panel.get('.kd-cmp-actions .primary').attributes('disabled')).toBeDefined();
    expect((panel.vm as unknown as { dirty: boolean }).dirty).toBe(false);
    await panel.findAll('button').find(b => b.text().includes('重试读取压缩状态'))!.trigger('click');
    await flushPromises();
    expect(panel.text()).not.toContain('离线');
    expect(mockUpdateSummary).toHaveBeenCalledOnce();
    panel.unmount();
  });

  it('只撤销补建的索引时明确告知摘要未变', async () => {
    const { panel } = await openPanel('undo-index');
    const response = { ok: true, rolled_back: true, index_only: true };
    vi.mocked(rollbackCompaction).mockResolvedValueOnce(response);
    await panel.findAll('button').find(b => b.text().includes('回退上一版'))!.trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('已撤销原文索引，摘要未变');
    panel.unmount();
  });

  it('只建索引时说明摘要未变，失败后保持当前摘要并允许重试', async () => {
    const { panel, button } = await openPanel('index-only');
    vi.mocked(runCompactionNow)
      .mockResolvedValueOnce({ ok: true, compacted: false, indexed_segments: 3 })
      .mockRejectedValueOnce(new Error('核对失败'))
      .mockResolvedValueOnce({ ok: true, compacted: false, indexed_segments: 0 });
    await button.trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('3 段原文');
    expect(panel.text()).toContain('摘要未变');
    await button.trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('核对失败');
    expect((panel.get('.kd-cmp-editor').element as HTMLTextAreaElement).value).toContain('第一段剧情摘要');
    expect(button.attributes('disabled')).toBeUndefined();
    await button.trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('暂无可压缩');
    panel.unmount();
  });
});


describe('压缩策略分步保存', () => {
  async function strategy(edit = true) {
    setActivePinia(createPinia());
    const store = useAppStore();
    const prefs = vi.mocked(saveCompactionPrefs).mockClear().mockImplementation(async v => ({ ...v }));
    const aux = vi.mocked(saveAuxApiConfig).mockClear().mockImplementation(async v => ({ ...v }));
    const mode = vi.spyOn(store, 'saveSettingsAndRead').mockResolvedValue({
      compaction_mode: 'auto', compaction_threshold: 0.8, compaction_keep_recent: 12,
    } as RuntimeSettings);
    const legacy = vi.spyOn(store, 'queueSettingsSave').mockResolvedValue(undefined);
    vi.spyOn(store, 'loadSettings').mockResolvedValue(undefined);
    const panel = mount(CompactionPanel, { props: { sessionId: 'strategy' } });
    await flushPromises();
    await panel.get('.kd-cmp-cfg-toggle').trigger('click');
    const save = panel.get('.kd-cmp-adv .sv-btn.primary');
    const prompt = panel.get('.kd-cmp-prompt-field textarea');
    const selects = panel.findAll('.kd-cmp-adv select');
    const preset = selects.find(s => s.find('[value="__none__"]').exists())!;
    const trigger = selects.find(s => s.find('[value="auto"]').exists())!;
    if (edit) {
      await prompt.setValue('保留时间线');
      await preset.setValue('__none__');
      await trigger.setValue('auto');
    }
    function expectDraft() {
      expect((prompt.element as HTMLTextAreaElement).value).toBe('保留时间线');
      expect((preset.element as HTMLSelectElement).value).toBe('__none__');
      expect((trigger.element as HTMLSelectElement).value).toBe('auto');
      expect((panel.vm as unknown as { dirty: boolean }).dirty).toBe(true);
      expect(panel.get('.kd-cmp-actions .primary').attributes('disabled')).toBeDefined();
    }
    return { panel, prefs, aux, mode, legacy, save, expectDraft };
  }

  it('外部切换会话保留未保存的全局策略，完成后刷新目标', async () => {
    const p = await strategy();
    await p.panel.setProps({ sessionId: 'after' });
    await flushPromises();
    p.expectDraft();
    await p.save.trigger('click');
    await flushPromises();
    expect(p.prefs).toHaveBeenCalledOnce();
    expect(p.mode).toHaveBeenCalledOnce();
    expect(getCompactionStatus).toHaveBeenLastCalledWith('after');
    p.panel.unmount();
  });

  it('压缩偏好写入失败时停止后续请求并保留所有草稿', async () => {
    const p = await strategy();
    p.prefs.mockRejectedValueOnce(new Error('写入失败'));
    await p.save.trigger('click');
    await flushPromises();
    expect(p.aux).not.toHaveBeenCalled();
    expect(p.mode).not.toHaveBeenCalled();
    expect(p.panel.text()).toContain('写入失败');
    p.expectDraft();
    p.panel.unmount();
  });

  it('副 API 拒绝回执后标明部分成功，重试不重复提交已确认的偏好', async () => {
    const p = await strategy();
    p.aux.mockRejectedValueOnce(new Error('副 API 设置回执不完整'));
    await p.save.trigger('click');
    await flushPromises();
    expect(p.mode).not.toHaveBeenCalled();
    expect(p.legacy).not.toHaveBeenCalled();
    expect(p.panel.text()).toContain('压缩偏好已保存');
    expect(p.panel.text()).toContain('副 API 设置回执不完整');
    p.expectDraft();
    await p.save.trigger('click');
    await flushPromises();
    expect(p.prefs).toHaveBeenCalledTimes(1);
    expect(p.aux).toHaveBeenCalledTimes(2);
    expect(p.mode).toHaveBeenCalledTimes(1);
    expect((p.panel.vm as unknown as { dirty: boolean }).dirty).toBe(false);
    p.panel.unmount();
  });

  it('保存期间拒绝连点，最终策略失败后仅重试未确认部分', async () => {
    const p = await strategy();
    let finish!: () => void;
    p.aux.mockImplementationOnce(v => new Promise(resolve => { finish = () => resolve(v); }));
    p.mode.mockRejectedValueOnce(new Error('策略未写入'));
    await Promise.all([p.save.trigger('click'), p.save.trigger('click')]);
    await flushPromises();
    expect(p.prefs).toHaveBeenCalledTimes(1);
    expect(p.aux).toHaveBeenCalledTimes(1);
    expect(p.save.attributes('disabled')).toBeDefined();
    finish();
    await flushPromises();
    expect(p.panel.text()).toContain('策略未写入');
    expect(p.panel.text()).toContain('副 API 预设已保存');
    p.expectDraft();
    await p.save.trigger('click');
    await flushPromises();
    expect(p.prefs).toHaveBeenCalledTimes(1);
    expect(p.aux).toHaveBeenCalledTimes(1);
    expect(p.mode).toHaveBeenCalledTimes(2);
    p.panel.unmount();
  });

  it('全局副 API 未读到时禁止按默认值覆盖，重试只读', async () => {
    vi.mocked(getAuxApiConfig).mockRejectedValueOnce(new Error('读取失败'));
    const p = await strategy(false);
    expect(p.save.attributes('disabled')).toBeDefined();
    expect(p.panel.text()).toContain('读取失败');
    await p.panel.findAll('button').find(b => b.text().includes('重试读取副 API'))!.trigger('click');
    await flushPromises();
    expect(p.panel.text()).not.toContain('读取失败');
    expect(p.aux).not.toHaveBeenCalled();
    p.panel.unmount();
  });
});
