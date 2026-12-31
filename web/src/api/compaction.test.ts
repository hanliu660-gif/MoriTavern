import { describe, expect, it, vi } from 'vitest';
import {
  clearCompaction,
  consolidateCompaction,
  getCompactionStatus,
  getCompactionProgress,
  rollbackCompaction,
  runCompactionNow,
  saveCompactionPrefs,
  updateCompactionSummary,
} from './compaction';

const saved = {
  connection_id: 'c1', model_override: 'flash', custom_prompt: '', consolidate_prompt: '',
  disable_rp_snip: true, strip_tags: true, auto_consolidate_segments: 6,
};
const latest = { upto_message_id: 10, model: 'demo', created_at: 'stamp', summary: '新摘要' };
const valid = {
  ok: true, prefs: saved, mode: 'auto', threshold: 0.8, keep_recent: 12, snip_bytes: 2048,
  total_messages: 22, compacted_messages: 10, kept_messages: 12, pending_compactable: 0, history: [],
  latest: { ...latest, char_count: 3, segment_count: 1 },
  compacted: true, indexed_segments: 1, cleared: true, rolled_back: true,
};
const mockRequest = vi.fn().mockResolvedValue(valid);

vi.mock('./client', () => ({
  request: (...args: unknown[]) => mockRequest(...args),
}));

describe('api/compaction', () => {
  it('所有摘要变更与状态读取必须取得服务端确认，回执内容要对应本次操作', async () => {
    for (const call of [
      () => getCompactionStatus('a'),
      () => runCompactionNow('a'),
      () => updateCompactionSummary('a', '新摘要'),
      () => consolidateCompaction('a'),
      () => rollbackCompaction('a'),
      () => clearCompaction('a'),
    ]) {
      mockRequest.mockResolvedValueOnce({ ...valid, ok: false });
      await expect(call()).rejects.toThrow('回执');
      mockRequest.mockResolvedValueOnce({ ok: true });
      await expect(call()).rejects.toThrow('回执');
    }
    mockRequest.mockResolvedValueOnce({ ...valid, prefs: {} });
    await expect(getCompactionStatus('a')).rejects.toThrow('回执');
    mockRequest.mockResolvedValueOnce({ ...valid, latest: { ...latest, summary: '其他会话' } });
    await expect(updateCompactionSummary('a', '新摘要')).rejects.toThrow('回执');
    await expect(updateCompactionSummary('a', '新摘要', { ...valid.latest, upto_message_id: 4 })).rejects.toThrow('回执');
    await expect(updateCompactionSummary('a', '  新摘要  ', valid.latest)).resolves.toMatchObject({ latest });
    mockRequest.mockResolvedValueOnce({ ...valid, compacted: false, indexed_segments: 0 });
    await expect(runCompactionNow('a')).resolves.toMatchObject({ compacted: false });
    mockRequest.mockResolvedValueOnce({ ...valid, cleared: false });
    await expect(clearCompaction('a')).resolves.toMatchObject({ cleared: false });
  });

  it('拒绝失败、缺字段及类型不符的偏好回执', async () => {
    for (const response of [
      { ok: false, prefs: saved }, { ok: true }, { ok: true, prefs: {} },
      { ok: true, prefs: { ...saved, strip_tags: 'false' } },
      { ok: true, prefs: { ...saved, context_window: -1 } },
    ]) {
      mockRequest.mockResolvedValueOnce(response);
      await expect(saveCompactionPrefs(saved)).rejects.toThrow('回执');
    }
    await expect(saveCompactionPrefs(saved)).resolves.toMatchObject(saved);
  });


  it('调用压缩状态、编辑、归档、回退、偏好保存等全部端点', async () => {
    await getCompactionStatus('s-1');
    expect(mockRequest).toHaveBeenCalledWith('/chat/compact/status?session_id=s-1');

    const { signal } = new AbortController();
    await getCompactionProgress('s&2', signal);
    expect(mockRequest).toHaveBeenCalledWith('/chat/compact/progress?session_id=s%262', { signal });

    await runCompactionNow('s-1', 12);
    expect(mockRequest).toHaveBeenCalledWith(
      '/chat/compact',
      expect.objectContaining({ method: 'POST', body: JSON.stringify({ session_id: 's-1', keep_recent: 12 }) }),
    );

    await updateCompactionSummary('s-1', '新摘要');
    expect(mockRequest).toHaveBeenCalledWith(
      '/chat/compact',
      expect.objectContaining({ method: 'PUT' }),
    );

    await consolidateCompaction('s-1');
    expect(mockRequest).toHaveBeenCalledWith(
      '/chat/compact/consolidate',
      expect.objectContaining({ method: 'POST' }),
    );

    await rollbackCompaction('s-1');
    expect(mockRequest).toHaveBeenCalledWith(
      '/chat/compact/rollback',
      expect.objectContaining({ method: 'POST' }),
    );

    await clearCompaction('s-1');
    expect(mockRequest).toHaveBeenCalledWith(
      '/chat/compact/clear',
      expect.objectContaining({ method: 'POST' }),
    );

    await saveCompactionPrefs({
      connection_id: 'c1',
      model_override: 'flash',
      custom_prompt: '',
      consolidate_prompt: '',
      disable_rp_snip: true,
      strip_tags: true,
      auto_consolidate_segments: 6,
    });
    expect(mockRequest).toHaveBeenCalledWith(
      '/chat/compact/prefs',
      expect.objectContaining({ method: 'PUT' }),
    );
  });
});
