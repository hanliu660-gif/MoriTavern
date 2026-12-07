// @vitest-environment happy-dom
// PromptInspectorModal 回归测试：防止 storeToRefs 字段错配（如 activeModel / mvuVars）
// 或 PromptPreviewLayer 字段名漂移导致切到「脱敏 JSON 快照」时抛出未捕获异常。
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';

const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() {
    return memStorage.size;
  },
});

vi.mock('../api', async (importOriginal) => {
  const orig = await importOriginal<typeof import('../api')>();
  return {
    ...orig,
    getPromptInject: vi.fn().mockResolvedValue({ mode: 'layers', st_preset: null }),
    getPromptPreview: vi.fn().mockResolvedValue({
      ok: true,
      note: 'test',
      layers: [
        {
          source: 'system_prompt',
          role: 'system',
          layer: 0,
          order: 0,
          content: 'You are a helpful assistant. key=sk-secret1234567890',
        },
        {
          source: 'worldbook:学院设定',
          role: 'system',
          layer: 1,
          order: 1,
          content: '世界书命中内容',
        },
      ],
      warnings: [],
    }),
    countTokens: vi.fn().mockResolvedValue(42),
  };
});

import PromptInspectorModal from './PromptInspectorModal.vue';
import { useAppStore } from '../store';

describe('PromptInspectorModal', () => {
  beforeEach(() => {
    memStorage.clear();
    setActivePinia(createPinia());
  });

  it('切换到脱敏 JSON 快照不崩溃，且正确输出 model、mvu_vars 与脱敏后的正文', async () => {
    const store = useAppStore();
    store.model = 'deepseek-v4.1-flash-1017';
    store.mvuVariables = {
      stat_data: { hp: 95, api_key: 'sk-should-redact-1234' },
      display_data: {},
    };

    const wrapper = mount(PromptInspectorModal, {
      props: { open: true },
    });
    await flushPromises();

    // 常规分层模式应读取 layer.source 而非 undefined
    expect(wrapper.text()).toContain('system_prompt');
    expect(wrapper.text()).toContain('worldbook:学院设定');

    // 点击「脱敏 JSON 快照」Tab
    const tabs = wrapper.findAll('[role="tab"]');
    const jsonTab = tabs.find((t) => t.text().includes('脱敏 JSON'));
    expect(jsonTab).toBeDefined();
    if (!jsonTab) return;
    await jsonTab.trigger('click');
    await flushPromises();

    const jsonBox = wrapper.find('.pi-json-box');
    expect(jsonBox.exists()).toBe(true);
    const parsed = JSON.parse(jsonBox.text()) as {
      model: string | null;
      messages: Array<{ source: string; content: string }>;
      mvu_vars: { stat_data: { hp: number; api_key: string } };
    };
    expect(parsed.model).toBe('deepseek-v4.1-flash-1017');
    expect(parsed.messages[0].source).toBe('system_prompt');
    expect(parsed.messages[0].content).not.toContain('sk-secret1234567890');
    expect(parsed.messages[0].content).toContain('[REDACTED]');
    expect(parsed.mvu_vars.stat_data.hp).toBe(95);
    expect(parsed.mvu_vars.stat_data.api_key).toBe('[REDACTED]');

    wrapper.unmount();
  });
});
