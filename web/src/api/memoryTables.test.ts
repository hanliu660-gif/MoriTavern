import { beforeEach, describe, expect, it, vi } from 'vitest';
import { request } from './client';
import {
  extractSessionMemoryTables,
  getMemoryTableConfig,
  getSessionMemoryTables,
  saveMemoryTableConfig,
  saveSessionMemoryTables,
} from './memoryTables';

vi.mock('./client', () => ({
  request: vi.fn(),
}));

const mockRequest = vi.mocked(request);

describe('api/memoryTables', () => {
  beforeEach(() => {
    mockRequest.mockReset();
  });

  it('loads and updates config', async () => {
    const config = {
      enabled: true,
      auto_update: false,
      connection_id: '',
      model_override: '',
      inject_heading: '【当前剧情结构化记忆表】',
      tables: [],
    };
    mockRequest.mockResolvedValueOnce({ ok: true, config });
    await expect(getMemoryTableConfig()).resolves.toEqual(config);
    expect(mockRequest).toHaveBeenCalledWith('/memory-tables/config');

    mockRequest.mockResolvedValueOnce({ ok: true, config });
    await expect(saveMemoryTableConfig(config)).resolves.toEqual(config);
    expect(mockRequest).toHaveBeenLastCalledWith('/memory-tables/config', {
      method: 'PUT',
      body: JSON.stringify(config),
    });
  });

  it('loads, saves, and extracts session snapshot', async () => {
    const state = {
      session_id: 's1',
      snapshot: { outfit_appearance: [['矢车菊', '浅杏色开衫']] },
      source_message_id: 12,
      floor_index: 6,
      total_floors: 6,
    };
    mockRequest.mockResolvedValueOnce(state);
    await expect(getSessionMemoryTables('s1')).resolves.toEqual(state);
    expect(mockRequest).toHaveBeenCalledWith('/memory-tables/session/s1');

    mockRequest.mockResolvedValueOnce({ ok: true, message_id: 12, snapshot: state.snapshot });
    await expect(saveSessionMemoryTables('s1', state.snapshot)).resolves.toMatchObject({
      message_id: 12,
    });

    mockRequest.mockResolvedValueOnce({
      ok: true,
      message_id: 12,
      applied_ops: 2,
      snapshot: state.snapshot,
    });
    await expect(extractSessionMemoryTables('s1')).resolves.toMatchObject({ applied_ops: 2 });
  });
});
