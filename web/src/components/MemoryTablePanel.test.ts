// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import MemoryTablePanel from './MemoryTablePanel.vue';
import * as api from '../api/memoryTables';

vi.mock('../api/settings', () => ({
  getSettings: vi.fn().mockResolvedValue({ connections: [] }),
}));

vi.mock('../api/memoryTables', () => ({
  getMemoryTableConfig: vi.fn(),
  saveMemoryTableConfig: vi.fn(),
  getSessionMemoryTables: vi.fn(),
  saveSessionMemoryTables: vi.fn(),
  extractSessionMemoryTables: vi.fn(),
}));

describe('MemoryTablePanel', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(api.getMemoryTableConfig).mockResolvedValue({
      enabled: true,
      auto_update: false,
      connection_id: '',
      model_override: '',
      inject_heading: '【当前剧情结构化记忆表】',
      tables: [
        {
          id: 'outfit_appearance',
          name: '当前服装与外貌',
          description: '追踪角色着装',
          enabled: true,
          inject_to_prompt: true,
          inject_to_image: true,
          columns: [
            { key: 'name', label: '人物' },
            { key: 'outfit', label: '当前着装' },
          ],
        },
      ],
    });
    vi.mocked(api.getSessionMemoryTables).mockResolvedValue({
      session_id: 's1',
      snapshot: { outfit_appearance: [['矢车菊', '浅杏色开衫']] },
      source_message_id: 10,
      floor_index: 5,
      total_floors: 5,
    });
    vi.mocked(api.saveSessionMemoryTables).mockResolvedValue({
      message_id: 10,
      snapshot: { outfit_appearance: [['矢车菊', '浅杏色开衫'], ['', '']] },
    });
  });

  it('renders floor snapshot and allows adding and saving rows', async () => {
    const wrapper = mount(MemoryTablePanel, { props: { sessionId: 's1' } });
    await flushPromises();

    expect(wrapper.text()).toContain('当前服装与外貌');
    expect(wrapper.text()).toContain('第 5 / 5 楼');
    expect((wrapper.find('input.kd-mt-cell-input').element as HTMLInputElement).value).toBe('矢车菊');

    const addBtn = wrapper.findAll('button').find((b) => b.text().includes('+ 新增行'));
    if (!addBtn) throw new Error('missing add button');
    await addBtn.trigger('click');

    const saveBtn = wrapper.findAll('button').find((b) => b.text().includes('保存快照'));
    if (!saveBtn) throw new Error('missing save button');
    await saveBtn.trigger('click');
    await flushPromises();
    expect(api.saveSessionMemoryTables).toHaveBeenCalledTimes(1);
  });
});
