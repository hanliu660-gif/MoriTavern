// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { imageGenFixture as sample } from '../../api/imageGen.test-helpers';
import * as client from '../../api/client';
import * as imageApi from '../../api/imageGen';
import * as files from '../../exportFile';
import * as settings from '../../api/settings';
import * as feedback from '../../composables/useFeedback';
import { withImageSpendConfirmation } from '../../composables/useImageSpend';
import { useImageGenStore } from '../../stores/imageGen';
import { useAppStore } from '../../store';
import ImageGalleryModal from './ImageGalleryModal.vue';
import ImageGenSection from '../settings/ImageGenSection.vue';

const quote = () => Response.json({
  code: 'ANLAS_CONFIRM_REQUIRED',
  error: '预计消耗约 6 Anlas，确认继续？',
  confirmation_id: 'demo-quote',
}, { status: 409 });

const success = () => Response.json({
  result: { slots: [], item: { id: 'demo', width: 10, height: 10, provider: 'demo', elapsed_ms: 1200, seed: 7 } },
});

function button(w: VueWrapper, label: string) {
  const target = w.findAll('button').find(b => b.text().includes(label));
  if (!target) throw new Error('找不到按钮 ' + label);
  return target;
}

async function studio() {
  const w = mount(ImageGenSection, { props: { show: true } });
  await flushPromises();
  return {
    w,
    get draw() { return button(w, '试画一张'); },
    get probe() { return button(w, '测试连通'); },
  };
}

describe('生图配置和付费确认', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.spyOn(imageApi, 'getImageGenConfig').mockResolvedValue(sample());
    vi.spyOn(settings, 'getSettings');
    vi.mocked(settings.getSettings, { partial: true }).mockResolvedValue({ connections: [] });
    vi.spyOn(feedback, 'showToast').mockReturnValue(0);
    vi.spyOn(feedback, 'askConfirm').mockResolvedValue(false);
    vi.spyOn(client, 'authorizedFetch').mockImplementation(async () => success());
  });
  afterEach(() => { vi.restoreAllMocks(); });

  it('取消时按原对象丢弃服务端准备结果，其他异常原样抛出且不请求确认', async () => {
    const submit = vi.spyOn(imageApi, 'submitImageSpend').mockResolvedValue(null);
    const prepare = vi.fn().mockRejectedValueOnce(new imageApi.ImageSpendRequired('quote-1', '需用户确认'));
    await expect(withImageSpendConfirmation('message', prepare)).resolves.toBeNull();
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(submit).toHaveBeenCalledExactlyOnceWith('message', 'quote-1', false);
    const failure = new Error('生成服务不可用');
    await expect(withImageSpendConfirmation('direct', async () => { throw failure; })).rejects.toBe(failure);
    expect(feedback.askConfirm).toHaveBeenCalledTimes(1);
    expect(submit).toHaveBeenCalledTimes(1);
  });

  it('副 API 按表单临时测试，不保存配置，过期结果不显示', async () => {
    let finish: (r: Awaited<ReturnType<typeof settings.testConnect>>) => void = () => {};
    const request = vi.spyOn(settings, 'testConnect').mockImplementationOnce(() =>
      new Promise(resolve => { finish = resolve; }));
    const save = vi.spyOn(imageApi, 'updateImageGenConfig');
    const { w } = await studio();
    await w.findAll('button').find(btn => btn.text().includes('提词与标签'))?.trigger('click');
    const model = w.get('input[placeholder*="点右侧拉取"]');
    await model.setValue('临时模型');
    await w.findAll('button').find(btn => btn.text() === '测试副 API')?.trigger('click');
    expect(request).toHaveBeenCalledWith({ connection: { model: '临时模型' } });
    await model.setValue('另一模型');
    finish({ ok: true, models: ['临时模型'], message: '旧模型成功' });
    await flushPromises();
    expect(w.text()).not.toContain('旧模型成功');
    expect(w.text()).toContain('不会保存');
    expect(save).not.toHaveBeenCalled();
    w.unmount();
  });

  it('并发读取同等等待，慢请求不得回填刚保存前的旧配置', async () => {
    const store = useImageGenStore();
    const old = sample();
    const next = { ...sample(), enabled: false };
    let finish: () => void = () => { throw new Error('未触发加载'); };
    vi.mocked(imageApi.getImageGenConfig).mockImplementationOnce(() =>
      new Promise(resolve => { finish = () => resolve(old); }));
    vi.spyOn(imageApi, 'updateImageGenConfig').mockResolvedValueOnce(next);
    const loading = store.ensureLoaded(true);
    const alsoLoading = store.ensureLoaded(true);
    await store.saveConfig(next);
    finish();
    expect(await loading).toEqual(next);
    expect(await alsoLoading).toEqual(next);
    expect(imageApi.getImageGenConfig).toHaveBeenCalledTimes(1);
    expect(store.config).toEqual(next);
  });

  it('服务明确拒绝了保存，即使携带旧配置也不能执行试画', async () => {
    const { w, draw } = await studio();
    const input = w.get('.kd-ig-field input[type="text"]');
    await input.setValue('新引擎名');
    const request = vi.mocked(client.authorizedFetch).mockResolvedValueOnce(
      Response.json({ ok: false, config: sample() }),
    );
    await draw.trigger('click');
    await flushPromises();
    expect(request).toHaveBeenCalledTimes(1);
    expect((input.element as HTMLInputElement).value).toBe('新引擎名');
    w.unmount();
  });

  it('保存过程中继续改动草稿时保留新输入，停止上一版的试画', async () => {
    let done!: (config: imageApi.ImageGenConfig) => void;
    vi.spyOn(imageApi, 'updateImageGenConfig').mockImplementationOnce(() =>
      new Promise(resolve => { done = resolve; }));
    const { w, draw } = await studio();
    const input = w.get('.kd-ig-field input[type="text"]');
    await input.setValue('第一次改动');
    await draw.trigger('click');
    await input.setValue('第二次改动');
    done(sample());
    await flushPromises();
    expect(client.authorizedFetch).not.toHaveBeenCalled();
    expect((input.element as HTMLInputElement).value).toBe('第二次改动');
    w.unmount();
  });

  it('生图设置加载失败提供重试，初次载入不并发重复请求连接列表', async () => {
    vi.mocked(imageApi.getImageGenConfig).mockRejectedValueOnce(new Error('模拟加载失败'));
    const { w } = await studio();
    expect(w.text()).toContain('加载失败');
    expect(settings.getSettings).not.toHaveBeenCalled();
    await button(w, '重试').trigger('click');
    await flushPromises();
    expect(imageApi.getImageGenConfig).toHaveBeenCalledTimes(2);
    expect(settings.getSettings).toHaveBeenCalledTimes(1);
    expect(w.text()).toContain('示例引擎');
    w.unmount();
  });

  it.each(['draw', 'probe'] as const)('保存失败时停止 %s、保留草稿，重试连点只执行一次', async action => {
    const save = vi.spyOn(imageApi, 'updateImageGenConfig')
      .mockRejectedValueOnce(new Error('模拟失败')).mockImplementation(async next => next);
    const panel = await studio();
    const input = panel.w.get('.kd-ig-field input[type="text"]');
    await input.setValue('修改中');
    await panel[action].trigger('click');
    await flushPromises();
    expect(save).toHaveBeenCalledTimes(1);
    expect(client.authorizedFetch).not.toHaveBeenCalled();
    expect((input.element as HTMLInputElement).value).toBe('修改中');
    await Promise.all([panel[action].trigger('click'), panel[action].trigger('click')]);
    await flushPromises();
    expect(save).toHaveBeenCalledTimes(2);
    expect(client.authorizedFetch).toHaveBeenCalledTimes(1);
    panel.w.unmount();
  });

  it.each([false, true])('试画先请求估算，用户选择 %s 后只发确认编号和选择', async approved => {
    const { w, draw } = await studio();
    vi.mocked(feedback.askConfirm).mockResolvedValue(approved);
    const request = vi.mocked(client.authorizedFetch).mockResolvedValueOnce(quote());
    await draw.trigger('click');
    await flushPromises();
    expect(JSON.parse(String(request.mock.calls[0][1]?.body)).confirmed_spend).not.toBe(true);
    expect(feedback.askConfirm).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
      message: expect.stringContaining('6 Anlas'),
    }));
    expect(request).toHaveBeenCalledTimes(2);
    expect(JSON.parse(String(request.mock.calls[1][1]?.body))).toEqual({
      confirmation_id: 'demo-quote', confirmed_spend: approved,
    });
    expect(w.find('.kd-ig-preview-img').exists()).toBe(approved);
    w.unmount();
  });

  it('普通引擎直出时不弹出 NovelAI 确认，首个请求不预先同意', async () => {
    const { w, draw } = await studio();
    await draw.trigger('click');
    await flushPromises();
    expect(feedback.askConfirm).not.toHaveBeenCalled();
    const request = vi.mocked(client.authorizedFetch);
    expect(request).toHaveBeenCalledTimes(1);
    expect(JSON.parse(String(request.mock.calls[0][1]?.body)).confirmed_spend).not.toBe(true);
    expect(w.find('.kd-ig-preview-img').exists()).toBe(true);
    w.unmount();
  });

  it.each(['rewrite', 'generate', 'slash'] as const)('%s 复用已准备的画面，确认后不重复改词或析词', async action => {
    const store = useImageGenStore();
    const request = vi.mocked(client.authorizedFetch).mockResolvedValueOnce(quote());
    vi.mocked(feedback.askConfirm).mockResolvedValue(true);
    const common = { sessionId: 'demo', messageId: 1, slotId: 'scene' };
    const result = action === 'rewrite'
      ? await store.rewriteSlot({ ...common, originalPrompt: 'sky', instruction: 'rain' })
      : action === 'generate'
        ? await store.generateForMessage(common)
        : await store.generateFromSlash({ sessionId: 'demo', prompt: 'sky' });
    expect(result).toBeTruthy();
    expect(request).toHaveBeenCalledTimes(2);
    expect(JSON.parse(String(request.mock.calls[0][1]?.body)).confirmed_spend).not.toBe(true);
    expect(String(request.mock.calls[1][0])).toMatch(action === 'slash' ? /\/test$/ : /\/generate$/);
    expect(JSON.parse(String(request.mock.calls[1][1]?.body))).toEqual({
      confirmation_id: 'demo-quote', confirmed_spend: true,
    });
    expect(Object.keys(store.activeJobs)).toHaveLength(0);
  });

  it('旧服务未返回确认编号时安全停止，不重复请求', async () => {
    const request = vi.mocked(client.authorizedFetch).mockResolvedValueOnce(
      Response.json({ code: 'ANLAS_CONFIRM_REQUIRED', error: '需要确认' }, { status: 409 }),
    );
    vi.mocked(feedback.askConfirm).mockResolvedValue(true);
    const result = await useImageGenStore().generateForMessage({ sessionId: 'demo', messageId: 1 });
    expect(result).toBeNull();
    expect(request).toHaveBeenCalledTimes(1);
    expect(feedback.askConfirm).not.toHaveBeenCalled();
  });

  it('已用于自动分流的引擎需要先换绑才可删除', async () => {
    const cfg = sample();
    cfg.profiles.push({ ...cfg.profiles[0], id: 'two', name: '备用引擎' });
    cfg.routing = { ...cfg.routing, enabled: true, sfw_profile_id: 'demo' };
    vi.mocked(imageApi.getImageGenConfig).mockResolvedValueOnce(cfg);
    const { w } = await studio();
    await w.get('.kd-ig-del').trigger('click');
    expect(w.findAll('.kd-ig-prof-chip')).toHaveLength(2);
    expect(feedback.showToast).toHaveBeenCalledWith(expect.stringContaining('分流'), 'info');
    w.unmount();
  });

  it('画廊导出图文集按发起时的会话生成森屿文件名', async () => {
    const store = useAppStore();
    store.currentSessionId = 'reading-01';
    vi.spyOn(imageApi, 'fetchImageGallery').mockResolvedValue({ items: [], total: 0 });
    vi.spyOn(imageApi, 'downloadIllustratedBookHtml').mockImplementation(async () => {
      store.currentSessionId = 'other-02';
      return '<p>雨</p>';
    });
    const save = vi.spyOn(files, 'saveHtmlFile').mockResolvedValue({
      saved: false, fileName: '', locationLabel: '', via: 'dialog',
    });
    const w = mount(ImageGalleryModal);
    try {
      await flushPromises();
      await button(w, '导出图文集').trigger('click');
      await flushPromises();
      expect(save).toHaveBeenCalledWith('MoriTavern-book-reading-.html', '<p>雨</p>');
    } finally {
      w.unmount();
    }
  });

  it.each([false, true])('画廊直达原角色与会话，等待期间改选时停止定位，改选 %s', async changed => {
    const store = useAppStore();
    store.currentCharacterId = 'a';
    store.currentSessionId = 'sa';
    vi.spyOn(imageApi, 'fetchImageGallery').mockResolvedValue({
      items: [{ character_id: 'b', session_id: 'sb', message_id: 9, item: { id: 'image' } } as imageApi.GalleryEntry],
      total: 1,
    });
    const select = vi.spyOn(store, 'selectCharacter').mockImplementation(async () => {
      store.currentCharacterId = changed ? 'c' : 'b';
      store.currentSessionId = changed ? 'sc' : 'sb';
      store.messages = [{ id: 9 } as (typeof store.messages)[number]];
    });
    const switchSession = vi.spyOn(store, 'switchSession').mockResolvedValue(undefined);
    const close = vi.spyOn(store, 'closeImageGallery').mockImplementation(() => undefined);
    const onJump = vi.fn();
    window.addEventListener('kedai:jump-message-floor', onJump);
    const w = mount(ImageGalleryModal);
    try {
      await flushPromises();
      await w.get('.kd-gal-jump').trigger('click');
      await flushPromises();
      expect(select).toHaveBeenCalledWith('b', { sessionId: 'sb' });
      expect(switchSession).not.toHaveBeenCalled();
      expect(close).toHaveBeenCalledTimes(changed ? 0 : 1);
      expect(onJump).toHaveBeenCalledTimes(changed ? 0 : 1);
      if (!changed) {
        expect(onJump.mock.calls[0][0].detail).toEqual({
          characterId: 'b', sessionId: 'sb', messageId: 9, revision: store.chatRevision,
        });
      }
    } finally {
      window.removeEventListener('kedai:jump-message-floor', onJump);
      w.unmount();
    }
  });
});
