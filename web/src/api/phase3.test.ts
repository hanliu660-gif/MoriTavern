import { beforeEach, describe, expect, it, vi } from 'vitest';
import { authorizedFetch, request } from './client';
import {
  fetchCleanChatExport,
  getCharacterBookshelf,
  getSessionBranchTree,
  updateSessionBranchMeta,
} from './phase3';

vi.mock('./client', () => ({ BASE: '/api', request: vi.fn(), authorizedFetch: vi.fn() }));

describe('api/phase3', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('loads branch tree, updates meta, loads bookshelf, and exports clean text', async () => {
    vi.mocked(request).mockResolvedValueOnce({
      ok: true,
      nodes: [{ id: 's1', character_id: 'c1', title: '主线', created_at: '', updated_at: '', parent_session_id: null, fork_from_message_id: null, branch_label: '', starred: true, depth: 0, message_count: 5, char_count: 1200 }],
    });
    const nodes = await getSessionBranchTree('c1');
    expect(nodes).toHaveLength(1);
    expect(nodes[0].starred).toBe(true);

    vi.mocked(request).mockResolvedValueOnce({ ok: true, meta: { branch_label: '真结局', starred: true } });
    await expect(updateSessionBranchMeta('s1', { branch_label: '真结局', starred: true })).resolves.toEqual({
      branch_label: '真结局',
      starred: true,
    });

    vi.mocked(request).mockResolvedValueOnce({
      ok: true,
      stats: [{ character_id: 'c1', session_count: 2, message_count: 10, total_chars: 5000, last_played_at: null, tags: ['奇幻'] }],
    });
    const stats = await getCharacterBookshelf();
    expect(stats[0].tags).toEqual(['奇幻']);

    vi.mocked(authorizedFetch).mockResolvedValueOnce({
      ok: true,
      status: 200,
      text: async () => '# 干净阅读版',
    } as Response);
    await expect(fetchCleanChatExport('s1', 'md')).resolves.toBe('# 干净阅读版');
  });
});
