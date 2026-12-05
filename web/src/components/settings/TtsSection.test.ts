// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import TtsSection from './TtsSection.vue';
import * as api from '../../api/tts';

vi.mock('../../api/tts', () => ({
  getTtsConfig: vi.fn(),
  saveTtsConfig: vi.fn(),
  synthesizeTts: vi.fn(),
  clearTtsCache: vi.fn(),
}));

describe('TtsSection', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    const cfg: api.TtsConfig = {
      enabled: false,
      provider: 'openai_compat',
      base_url: 'https://api.openai.com/v1',
      api_key: '',
      has_api_key: false,
      model: 'tts-1',
      narrator_voice: 'alloy',
      default_dialogue_voice: 'nova',
      dialogue_only: false,
      speed: 1.0,
      text_lang: 'zh',
      character_voices: [],
    };
    vi.mocked(api.getTtsConfig).mockResolvedValue(cfg);
    vi.mocked(api.saveTtsConfig).mockImplementation(async (next) => next);
    vi.mocked(api.clearTtsCache).mockResolvedValue(2);
  });

  it('loads config, adds character voice binding, and saves', async () => {
    const wrapper = mount(TtsSection, { props: { show: true } });
    await flushPromises();

    expect(wrapper.text()).toContain('多角色语音朗读');
    const addBtn = wrapper.findAll('button').find((b) => b.text().includes('新增角色音色'));
    if (!addBtn) throw new Error('missing add button');
    await addBtn.trigger('click');
    expect(wrapper.findAll('.kd-tts-binding-row')).toHaveLength(1);

    const saveBtn = wrapper.findAll('button').find((b) => b.text().includes('保存设置'));
    if (!saveBtn) throw new Error('missing save button');
    await saveBtn.trigger('click');
    await flushPromises();
    expect(api.saveTtsConfig).toHaveBeenCalledTimes(1);
  });
});
