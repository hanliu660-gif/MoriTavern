import { describe, expect, it, vi } from 'vitest';
import {
  clearCompaction,
  consolidateCompaction,
  getCompactionStatus,
  rollbackCompaction,
  runCompactionNow,
  saveCompactionPrefs,
  updateCompactionSummary,
} from './compaction';

const mockRequest = vi.fn().mockResolvedValue({ ok: true, prefs: {} });

vi.mock('./client', () => ({
  request: (...args: unknown[]) => mockRequest(...args),
}));

describe('api/compaction', () => {
  it('调用压缩状态、编辑、归档、回退、偏好保存等全部端点', async () => {
    await getCompactionStatus('s-1');
    expect(mockRequest).toHaveBeenCalledWith('/chat/compact/status?session_id=s-1');

    await runCompactionNow('s-1', 12);
    expect(mockRequest).toHaveBeenCalledWith(
      '/chat/compact',
      expect.objectContaining({ method: 'POST' }),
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
