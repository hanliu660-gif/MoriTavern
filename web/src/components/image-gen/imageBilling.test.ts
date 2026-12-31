// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import ImageGenGeekTab from '../settings/ImageGenGeekTab.vue';
import ImageGenStyleTab from '../settings/ImageGenStyleTab.vue';
import { useAppStore } from '../../store';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as client from '../../api/client';
import * as image from '../../api/imageGen';
import { imageGenFixture } from '../../api/imageGen.test-helpers';
import * as feedback from '../../composables/useFeedback';
import { withImageSpendConfirmation as decide } from '../../composables/useImageSpend';
import { registerImageSlotsSyncHandler, useImageGenStore } from '../../stores/imageGen';

const confirmStep = (code: 'MODEL' | 'IMAGE' | 'ANLAS', id: string) => Response.json({
  code: `${code}_SPEND_CONFIRM_REQUIRED`.replace('ANLAS_SPEND', 'ANLAS'),
  confirmation_id: id, reason: '请确认', error: code === 'MODEL' ? '调用模型一次，可能收费' : '生成一张图片，可能收费',
}, { status: 409 });

const success = () => Response.json({ ok: true, result: { item: { id: 'drawn' }, slots: [] } });
const common = { sessionId: 'demo', messageId: 3, slotId: 'draft' };
const generate = () => useImageGenStore().generateForMessage(common);
const bodies = () => vi.mocked(client.authorizedFetch).mock.calls.slice(1).map(([url, init]) =>
  [String(url).split('/image-gen/')[1], JSON.parse(String(init?.body))]);

describe('生图的模型与图片分步确认', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.spyOn(image, 'getImageGenConfig').mockResolvedValue(imageGenFixture());
    vi.spyOn(client, 'authorizedFetch').mockImplementation(async () => success());
    vi.spyOn(feedback, 'askConfirm').mockResolvedValue(true);
    vi.spyOn(feedback, 'showToast').mockReturnValue(0);
  });
  afterEach(() => vi.restoreAllMocks());

  it.each(['rewrite', 'generate'] as const)('%s 分别确认两笔费用，每次仅提交一次编号和决定', async op => {
    vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep('MODEL', 'model-1'))
      .mockResolvedValueOnce(confirmStep('IMAGE', 'image-1'));
    const result = op === 'rewrite'
      ? await useImageGenStore().rewriteSlot({ ...common, originalPrompt: 'sky', instruction: 'rain' })
      : await generate();
    expect(result).toEqual([]);
    expect(bodies()).toEqual([
      [op, { confirmation_id: 'model-1', confirmed_spend: true }],
      ['generate', { confirmation_id: 'image-1', confirmed_spend: true }],
    ]);
    expect(feedback.askConfirm).toHaveBeenNthCalledWith(1, expect.objectContaining({
      title: expect.stringContaining('模型'), message: expect.stringContaining('调用模型一次'),
    }));
    expect(feedback.askConfirm).toHaveBeenNthCalledWith(2, expect.objectContaining({
      title: expect.stringContaining('生图'), message: expect.stringContaining('生成一张'),
    }));
  });

  it.each(['MODEL', 'IMAGE'] as const)('取消 %s 仅释放该请求，不重发、不同步结果', async stop => {
    const post = vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep('MODEL', 'm'));
    if (stop === 'IMAGE') {
      vi.mocked(feedback.askConfirm).mockResolvedValueOnce(true);
      post.mockResolvedValueOnce(confirmStep('ANLAS', 'a'));
    }
    vi.mocked(feedback.askConfirm).mockResolvedValueOnce(false);
    post.mockResolvedValueOnce(Response.json({ ok: true }));
    await expect(useImageGenStore().rewriteSlot({ ...common, originalPrompt: 'sky', instruction: 'rain' })).resolves.toBeNull();
    const first = ['rewrite', { confirmation_id: 'm', confirmed_spend: stop !== 'MODEL' }];
    expect(bodies()).toEqual(stop === 'MODEL' ? [first] : [
      first, ['generate', { confirmation_id: 'a', confirmed_spend: false }],
    ]);
    expect(feedback.showToast).not.toHaveBeenCalled();
  });

  it.each(['inpaint', 'test'] as const)('%s 图片确认回到首次端点', async op => {
    vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep('IMAGE', 'one'));
    const result = op === 'inpaint'
      ? await useImageGenStore().runInpaint({ ...common, sourceImageId: 'd', maskBase64: 'mask', prompt: 'rain' })
      : await decide('direct', () => image.generateImageDirect({ prompt: 'sky' }));
    expect(result).toBeTruthy();
    expect(bodies()).toEqual([[op, { confirmation_id: 'one', confirmed_spend: true }]]);
  });

  it('三个仅需模型确认的入口保持各自响应格式', async () => {
    const dna = { id: 'a', name: '林', character_id: 'x', aliases: [], outfits: [] };
    const style = { style: { id: 'b', name: '水彩' }, extracted_meta: false };
    const workflow = { workflow_json: '{}', proposal: { bindings: {}, diff: [], used_llm: true } };
    vi.mocked(client.authorizedFetch)
      .mockResolvedValueOnce(confirmStep('MODEL', 'a')).mockResolvedValueOnce(Response.json({ ok: true, dna }))
      .mockResolvedValueOnce(confirmStep('MODEL', 'b')).mockResolvedValueOnce(Response.json({ ok: true, ...style }))
      .mockResolvedValueOnce(confirmStep('MODEL', 'c')).mockResolvedValueOnce(Response.json({ ok: true, ...workflow }));
    expect(await decide('dna', () => image.extractCharacterDna('x'))).toEqual(dna);
    expect(await decide('style', () => image.absorbImageStyle({ prompt_text: 'sky' }))).toMatchObject(style);
    expect(await decide('comfy', () => image.analyzeComfyWorkflow({ use_llm: true }))).toMatchObject(workflow);
    expect(bodies().filter((_, i) => i % 2 === 0)).toEqual([
      ['extract-dna', { confirmation_id: 'a', confirmed_spend: true }],
      ['absorb-style', { confirmation_id: 'b', confirmed_spend: true }],
      ['comfy/analyze', { confirmation_id: 'c', confirmed_spend: true }],
    ]);
  });

  it.each([
    ['MODEL', 'MODEL', 'b'], ['MODEL', 'IMAGE', 'a'], ['IMAGE', 'MODEL', 'b'], ['ANLAS', 'IMAGE', 'b'],
  ] as const)('收到异常第二步 %s→%s、编号 %s 时停止', async (one, two, id) => {
    vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep(one, 'a')).mockResolvedValueOnce(confirmStep(two, id));
    await expect(generate()).resolves.toBeNull();
    expect(feedback.askConfirm).toHaveBeenCalledTimes(1);
    expect(client.authorizedFetch).toHaveBeenCalledTimes(2);
  });

  it('同一编号释放仅一次，取消的异常回执也不能继续确认', async () => {
    vi.mocked(feedback.askConfirm).mockResolvedValueOnce(false);
    vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep('MODEL', 'm')).mockResolvedValueOnce(confirmStep('IMAGE', 'a'));
    await expect(generate()).resolves.toBeNull();
    expect(feedback.askConfirm).toHaveBeenCalledTimes(1);
    expect(bodies()).toEqual([['generate', { confirmation_id: 'm', confirmed_spend: false }]]);
  });

  it('关闭 Anlas 估算仍需通用费用确认，不按服务地址判断收费', async () => {
    const draft = imageGenFixture();
    draft.display.confirm_anlas_spend = false;
    const w = mount(ImageGenGeekTab, { props: { draft } });
    try {
      expect(w.text()).toContain('关闭估算仍需确认');
      vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep('IMAGE', 'local'));
      vi.mocked(feedback.askConfirm).mockResolvedValueOnce(false);
      expect(await decide('direct', () => image.generateImageDirect({ prompt: 'sky' }))).toBeNull();
      expect(bodies()).toEqual([['test', { confirmation_id: 'local', confirmed_spend: false }]]);
    } finally {
      w.unmount();
    }
  });

  it('提炼取消、切角色、关闭面板时不会向旧模型提交同意', async () => {
    const store = useAppStore();
    store.currentCharacterId = 'a';
    for (const state of ['cancel', 'changed', 'closed']) {
      const draft = imageGenFixture();
      const w = mount(ImageGenStyleTab, { props: { draft } });
      const button = w.findAll('button').find(el => el.text().includes('提炼 DNA'));
      if (!button) throw new Error('未找到角色提炼入口');
      vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep('MODEL', state));
      vi.mocked(feedback.askConfirm).mockImplementationOnce(async () => {
        if (state === 'closed') w.unmount();
        if (state === 'changed') store.currentCharacterId = 'b';
        return state !== 'cancel';
      });
      await button.trigger('click');
      await flushPromises();
      if (state !== 'closed') w.unmount();
      expect(bodies().at(-1)).toEqual(['extract-dna', { confirmation_id: state, confirmed_spend: false }]);
      expect(draft.character_dna).toEqual([]);
      expect(w.emitted('dirty')).toBeUndefined();
    }
  });

  it.each(['session', 'role', 'revision', 'settings'] as const)('用户确认前切换 %s 应仅释放请求，避免迟到扣费', async change => {
    const scope = { characterId: 'a', sessionId: 'demo', revision: 1 };
    const sync = vi.fn();
    registerImageSlotsSyncHandler(sync, () => ({ ...scope }));
    const store = useImageGenStore();
    vi.spyOn(image, 'updateImageGenConfig').mockImplementation(async config => config);
    try {
      vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep('IMAGE', 'late'));
      vi.mocked(feedback.askConfirm).mockImplementationOnce(async () => {
        if (change === 'session') scope.sessionId = 'different';
        if (change === 'role') scope.characterId = 'b';
        if (change === 'revision') scope.revision += 2;
        if (change === 'settings') await store.saveConfig(imageGenFixture());
        return true;
      });
      const direct = change === 'session' || change === 'settings';
      const result = await store.generateFromSlash({ sessionId: 'demo', targetMessageId: direct ? undefined : 3, prompt: 'river' });
      expect(result).toBe(false);
      expect(bodies()).toEqual([[direct ? 'test' : 'generate', { confirmation_id: 'late', confirmed_spend: false }]]);
      expect(sync).not.toHaveBeenCalled();
    } finally {
      registerImageSlotsSyncHandler(() => {});
    }
  });

  it('首个回执只受理或缺图时也必须先核对记录，不重发、不当作成功', async () => {
    const post = vi.mocked(client.authorizedFetch);
    for (const response of [
      Response.json({ pending: true }, { status: 202 }), Response.json({ result: {} }),
      Response.json({ ok: false, result: { item: { id: 'old' } } }), new Response(null, { status: 204 }),
    ]) {
      post.mockResolvedValueOnce(response);
      await expect(decide('direct', () => image.generateImageDirect({ prompt: 'cloud' }))).rejects.toThrow('记录与额度');
    }
    expect(post).toHaveBeenCalledTimes(4);
    expect(feedback.askConfirm).not.toHaveBeenCalled();
  });

  it.each(['rewrite', 'inpaint', 'generate'] as const)('%s 同一编号贯穿准备与取消，取消先于网络回执生效', async op => {
    const store = useImageGenStore();
    const send = vi.mocked(client.authorizedFetch);
    send.mockResolvedValueOnce(confirmStep('IMAGE', 'pending'));
    let releaseDecision = (_: boolean) => {};
    let releaseCancel = (_: Response) => {};
    vi.mocked(feedback.askConfirm).mockImplementationOnce(() => new Promise(resolve => { releaseDecision = resolve; }));
    send.mockImplementationOnce(() => new Promise(resolve => { releaseCancel = resolve; }));
    const request = op === 'rewrite'
      ? store.rewriteSlot({ ...common, originalPrompt: 'sky', instruction: 'rain' })
      : op === 'inpaint'
        ? store.runInpaint({ ...common, sourceImageId: 'd', maskBase64: 'mask', prompt: 'rain' })
        : generate();
    await flushPromises();
    const [id] = Object.keys(store.activeJobs);
    expect(id).toBeTruthy();
    const cancel = store.cancelJob(id);
    const second = store.cancelJob(id);
    releaseDecision(true);
    await flushPromises();
    releaseCancel(Response.json({ ok: true, cancelled: true }));
    const result = await request;
    await Promise.all([cancel, second]);
    expect(JSON.parse(String(send.mock.calls[0]?.[1]?.body))).toMatchObject({ job_id: id });
    expect(send.mock.calls[1]?.[0]).toContain('/cancel/' + id);
    expect(send).toHaveBeenCalledTimes(3);
    expect(JSON.parse(String(send.mock.calls[2]?.[1]?.body))).toEqual({ confirmation_id: 'pending', confirmed_spend: false });
    expect(result).toBeNull();
    expect(store.activeJobs).toEqual({});
  });

  it.each(['refused', 'network', 'missing', 'partial'] as const)('取消 %s 要保留未结束的任务并提示可能收费', async outcome => {
    const store = useImageGenStore();
    const send = vi.mocked(client.authorizedFetch);
    let resolveFirst = (_: Response) => {};
    send.mockImplementationOnce(() => new Promise(resolve => { resolveFirst = resolve; }));
    if (outcome === 'network') send.mockRejectedValueOnce(new Error('不可用'));
    else send.mockResolvedValueOnce(Response.json(outcome === 'partial' ? { ok: false, cancelled: true }
      : outcome === 'missing' ? { cancelled: true } : { ok: true, cancelled: false }));
    const result = generate();
    await flushPromises();
    const [id] = Object.keys(store.activeJobs);
    await expect(store.cancelJob(id)).resolves.toBeUndefined();
    expect(store.activeJobs[id]).toBeDefined();
    expect(feedback.showToast).toHaveBeenCalledWith(expect.stringMatching(/未确认取消.*可能.*费/), 'error');
    resolveFirst(confirmStep('IMAGE', 'late'));
    expect(await result).toBeNull();
    expect(feedback.askConfirm).not.toHaveBeenCalled();
    expect(JSON.parse(String(send.mock.calls[2]?.[1]?.body))).toEqual({ confirmation_id: 'late', confirmed_spend: false });
    expect(store.activeJobs).toEqual({});
  });

  it.each(['content', 'swipe', 'delete'] as const)('%s 改变时不按原图批准', async change => {
    let message: { content: string; swipe_index: number } | undefined = { content: '雨', swipe_index: 0 };
    const seen: (number | undefined)[] = [];
    registerImageSlotsSyncHandler(() => {}, (id?: number) => {
      seen.push(id);
      return { characterId: 'a', sessionId: 'demo', revision: 1, message };
    });
    try {
      vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep('IMAGE', 'late'));
      vi.mocked(feedback.askConfirm).mockImplementationOnce(async () => {
        if (message && change === 'content') message.content = '晴';
        if (message && change === 'swipe') message.swipe_index = 2;
        if (change === 'delete') message = undefined;
        return true;
      });
      expect(await generate()).toBeNull();
      expect(seen).toContain(3);
      expect(bodies()).toEqual([['generate', { confirmation_id: 'late', confirmed_spend: false }]]);
    } finally {
      registerImageSlotsSyncHandler(() => {});
    }
  });

  it('删去当前画风或修改默认服装时不会保留失效的选择', async () => {
    const draft = imageGenFixture();
    draft.style_presets = ['墨', '彩'].map(id => ({
      id, name: id, description: '', prefix: '', suffix: '', negative: '', aspect_override: '',
    }));
    draft.active_style_id = '墨';
    draft.character_dna = [{
      id: 'person', name: '人', character_id: 'person', aliases: [], permanent_tags: '',
      outfits: [{ name: '雨衣', tags: '' }], active_outfit: '雨衣',
    }];
    const w = mount(ImageGenStyleTab, { props: { draft } });
    try {
      await w.get('.kd-ig-style-list .kd-ig-del').trigger('click');
      expect(draft.active_style_id).toBe('彩');
      await w.get('.kd-ig-outfit-name').setValue('斗篷');
      expect(draft.character_dna[0].active_outfit).toBe('斗篷');
      await w.get('.kd-ig-outfit-row .kd-ig-del').trigger('click');
      expect(draft.character_dna[0].active_outfit).toBe('');
    } finally {
      w.unmount();
    }
  });

  it('不匹配的确认、空编号、服务拒绝和结果不完整均停止', async () => {
    vi.mocked(client.authorizedFetch).mockResolvedValueOnce(confirmStep('IMAGE', 'm'))
      .mockResolvedValueOnce(confirmStep('MODEL', '   '))
      .mockResolvedValueOnce(confirmStep('MODEL', 'a')).mockResolvedValueOnce(Response.json({ ok: false, dna: {} }))
      .mockResolvedValueOnce(confirmStep('MODEL', 'b')).mockResolvedValueOnce(Response.json({ ok: true, dna: {} }));
    for (let i = 0; i < 4; i++) {
      await expect(decide('dna', () => image.extractCharacterDna('x'))).rejects.toThrow();
    }
    expect(client.authorizedFetch).toHaveBeenCalledTimes(6);
    expect(feedback.askConfirm).toHaveBeenCalledTimes(2);
  });
});
