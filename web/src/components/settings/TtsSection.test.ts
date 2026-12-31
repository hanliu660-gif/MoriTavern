// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import * as feedback from '../../composables/useFeedback';
import * as tts from '../../composables/useTtsPlayer';
import TtsSection from './TtsSection.vue';
import * as api from '../../api/tts';

vi.mock('../../api/tts', () => ({
  getTtsConfig: vi.fn(),
  saveTtsConfig: vi.fn(),
  synthesizeTts: vi.fn(),
  clearTtsCache: vi.fn(),
}));

function button(w: VueWrapper, label: string) {
  const target = w.findAll('button').find(b => b.text().includes(label));
  if (!target) throw new Error('找不到按钮 ' + label);
  return target;
}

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

  it('清理音频缓存前说明影响，取消时不删除', async () => {
    const answer = vi.spyOn(feedback, 'askConfirm').mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    try {
      const w = mount(TtsSection, { props: { show: true } });
      await flushPromises();
      const clear = button(w, '清空音频缓存');
      await clear.trigger('click');
      await flushPromises();
      expect(answer).toHaveBeenCalledWith(expect.objectContaining({ message: expect.stringContaining('可能消耗额度') }));
      expect(api.clearTtsCache).not.toHaveBeenCalled();
      await clear.trigger('click');
      await flushPromises();
      expect(api.clearTtsCache).toHaveBeenCalledTimes(1);
    } finally {
      answer.mockRestore();
    }
  });

  it('保存失败不使用旧设置试听，输入保留，重试仅触发一次朗读', async () => {
    const speak = vi.spyOn(tts, 'toggleSpeakMessage').mockResolvedValue(undefined);
    const ask = vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    const w = mount(TtsSection, { props: { show: true } });
    try {
      await flushPromises();
      await w.get('.kd-tts-sample').setValue('试听样例');
      vi.mocked(api.saveTtsConfig).mockRejectedValueOnce(new Error('模拟保存失败'));
      const preview = button(w, '试听朗读');
      await preview.trigger('click');
      await flushPromises();
      expect(speak).not.toHaveBeenCalled();
      expect(ask).not.toHaveBeenCalled();
      expect((w.get('.kd-tts-sample').element as HTMLInputElement).value).toBe('试听样例');
      await Promise.all([preview.trigger('click'), preview.trigger('click')]);
      await flushPromises();
      expect(api.saveTtsConfig).toHaveBeenCalledTimes(2);
      expect(speak).toHaveBeenCalledTimes(1);
      expect(ask).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
        title: expect.stringContaining('试听'),
        message: expect.stringMatching(/OpenAI[\s\S]*可能收费[\s\S]*试听样例/),
      }));
      expect(speak).toHaveBeenCalledWith(-999, '试听样例', undefined);
    } finally {
      ask.mockRestore();
      speak.mockRestore();
      w.unmount();
    }
  });

  it.each(['cancel', 'edited', 'closed', 'changed-engine'])('试听确认后 %s，不向引擎发送文字', async action => {
    let release = (_choice: boolean) => {};
    const ask = vi.spyOn(feedback, 'askConfirm').mockImplementationOnce(() =>
      new Promise<boolean>(resolve => { release = resolve; }));
    const speak = vi.spyOn(tts, 'toggleSpeakMessage').mockResolvedValue(undefined);
    const w = mount(TtsSection, { props: { show: true } });
    try {
      await flushPromises();
      await button(w, '试听朗读').trigger('click');
      await flushPromises();
      expect(ask).toHaveBeenCalledTimes(1);
      expect(speak).not.toHaveBeenCalled();
      if (action === 'closed') await w.setProps({ show: false });
      if (action === 'edited') await w.get('.kd-tts-sample').setValue('文字已改');
      if (action === 'changed-engine') await w.get('select').setValue('browser_tts');
      release(action !== 'cancel');
      await flushPromises();
      expect(api.saveTtsConfig).toHaveBeenCalledTimes(1);
      expect(speak).not.toHaveBeenCalled();
    } finally {
      ask.mockRestore();
      speak.mockRestore();
      w.unmount();
    }
  });

  it('系统朗读不误报外部引擎费用', async () => {
    const ask = vi.spyOn(feedback, 'askConfirm').mockResolvedValueOnce(false);
    const speak = vi.spyOn(tts, 'toggleSpeakMessage').mockResolvedValue(undefined);
    const w = mount(TtsSection, { props: { show: true } });
    try {
      await flushPromises();
      await w.get('select').setValue('browser_tts');
      await button(w, '试听朗读').trigger('click');
      await flushPromises();
      expect(ask).not.toHaveBeenCalled();
      expect(speak).toHaveBeenCalledTimes(1);
    } finally {
      ask.mockRestore();
      speak.mockRestore();
      w.unmount();
    }
  });

  it('朗读配置读取失败有重试入口，恢复前不能保存或试听', async () => {
    vi.mocked(api.getTtsConfig).mockRejectedValueOnce(new Error('模拟加载失败'));
    const w = mount(TtsSection, { props: { show: true } });
    await flushPromises();
    expect(w.text()).toContain('加载失败');
    expect(w.find('.kd-tts-sample').exists()).toBe(false);
    expect(button(w, '保存设置').attributes('disabled')).toBeDefined();
    await button(w, '重试').trigger('click');
    await flushPromises();
    expect(w.find('.kd-tts-sample').exists()).toBe(true);
    expect(api.saveTtsConfig).not.toHaveBeenCalled();
    w.unmount();
  });

  it('正在保存试听配置时离开页面，完成后不会在后台合成', async () => {
    const speak = vi.spyOn(tts, 'toggleSpeakMessage').mockResolvedValue(undefined);
    let finish: () => void = () => { throw new Error('未触发保存'); };
    vi.mocked(api.saveTtsConfig).mockImplementationOnce(next =>
      new Promise(resolve => { finish = () => resolve(next); }));
    const w = mount(TtsSection, { props: { show: true } });
    try {
      await flushPromises();
      await button(w, '试听朗读').trigger('click');
      w.unmount();
      finish();
      await flushPromises();
      expect(speak).not.toHaveBeenCalled();
    } finally {
      speak.mockRestore();
    }
  });
});
